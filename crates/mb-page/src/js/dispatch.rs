use super::*;

impl JsRuntime {
    /// Update `document.readyState`. The page lifecycle drives this
    /// through 'loading' -> 'interactive' -> 'complete' as a document
    /// finishes parsing, runs its scripts, and fully loads.
    pub fn set_ready_state(&mut self, state: &str) {
        let _ = self.execute(&format!("globalThis.__mb_ready_state = {state:?}"));
    }

    /// `document.hidden` of a document that starts out like that.
    pub fn start_hidden(&self, hidden: bool) {
        self.call_hook("__mb_set_hidden", (hidden,));
    }

    /// `document.hidden` changed: `visibilitychange`, and what its listeners
    /// left to do.
    pub fn set_hidden(&mut self, hidden: bool) {
        self.start_hidden(hidden);
        self.dispatch_global_event("document", "visibilitychange");
    }

    /// Fire a window- or document-level event (`DOMContentLoaded`,
    /// `load`, `popstate`, `hashchange`, ...). `which` is "window" or
    /// "document". Returns whether a listener called `preventDefault`.
    pub fn dispatch_global_event(&mut self, which: &str, event_type: &str) -> bool {
        crate::profile::time_block_detail(
            "js::dispatch_event",
            || format!("{which} {event_type}"),
            || self.dispatch_global_event_inner(which, event_type),
        )
    }

    fn dispatch_global_event_inner(&mut self, which: &str, event_type: &str) -> bool {
        let which = which.to_string();
        let event_type = event_type.to_string();
        let prevented = self.with_page(|ctx| {
            let dispatcher: Function<'_> = match ctx.globals().get("__mb_dispatch_global") {
                Ok(f) => f,
                Err(_) => return false,
            };
            dispatcher
                .call::<_, bool>((which, event_type))
                .unwrap_or(false)
        });
        self.drain_pending_jobs();
        prevented
    }

    /// Mark what is dispatched from here on as caused by a person's press,
    /// release or key (`true`) or not. Only those events count as the
    /// person's for the activation queue (compat round 5 1a(b)); the host
    /// turns it off before anything else runs scripts: a pointer that moves
    /// or rests (`state/pointer.rs`), timers, rAF, the queue's own drain.
    pub fn set_person_input(&mut self, person: bool) {
        self.person_input = person;
    }

    pub(crate) fn is_person_input(&self) -> bool {
        self.person_input
    }

    /// This document is in tab `id` of `windows`: `window.open` opens tabs,
    /// and so do its links and forms.
    pub(crate) fn set_window(&self, id: u32, windows: windows::Windows) {
        self.own_window.set(id, windows);
    }

    /// Another window's page told this one something: a `message` event. Not
    /// the person's doing.
    pub(crate) fn hear(&mut self, message: windows::Message) {
        let windows::Message {
            from, origin, data, ..
        } = message;
        // (A document with no address has none that others can go by.)
        let origin = match origin.is_empty() {
            true => "null".to_string(),
            false => origin,
        };
        crate::profile::time_block_detail(
            "js::dispatch_event",
            || "window message".to_string(),
            || {
                self.with_page(|ctx| {
                    if let Ok(fire) = ctx.globals().get::<_, Function<'_>>("__mb_window_message") {
                        let _ = crate::js::survey_hooks::keep_stop(
                            &ctx,
                            fire.call::<_, ()>((from, origin, data)),
                        );
                    }
                })
            },
        );
        self.drain_pending_jobs();
    }

    /// A line of the engine's in the page's console.
    pub(crate) fn warn(&self, text: String) {
        page_log!("[console.warn] {text}");
        console::push(&self.console, "warn", text);
    }

    /// A button or key went down on the page, whoever pressed it: for a
    /// while scripts may open a tab.
    pub fn note_press(&self) {
        self.own_window.press(self.clock.now_ms());
    }

    /// The names of the frames in this page's frames.
    pub(crate) fn set_inner_frames(&self, names: Vec<String>) {
        *self.own_window.inner_frames.borrow_mut() = names;
    }

    /// The button went up again.
    pub fn note_release(&self) {
        self.own_window.release(self.clock.now_ms());
    }

    /// How link or form `element` may open a tab for `target` now; `queued`
    /// says whose click it was.
    pub(crate) fn opening(&self, element: NodeId, target: &str, queued: Opening) -> Opening {
        let by = (queued.trusted, queued.behind);
        let now = self.clock.now_ms();
        let document = self.dom.borrow();
        self.own_window.opening(&document, element, target, by, now)
    }

    /// The last press has opened a tab: it opens no other.
    pub(crate) fn use_press(&self) {
        self.own_window.take_press(self.clock.now_ms());
    }

    /// As if a script had called `kind` (`alert`, `open` …) with `message`.
    pub(crate) fn record_dialog(&self, kind: &str, message: &str) {
        dialogs::record(&self.dialogs, kind.to_string(), message.to_string());
    }

    /// Run `f` (one call into JS for the frame's input) with the person
    /// scope on when the input is a person's — off again before any
    /// timer or microtask drain.
    fn in_input_scope<R>(&self, f: impl FnOnce() -> R) -> R {
        self.person_scope.set(self.person_input);
        let result = f();
        self.person_scope.set(false);
        result
    }

    /// A click's default action through `__mb_activate` (compat round 5
    /// 1a): `click` with pre-activation, then the target's action. `mouse`
    /// = the click's viewport point (a pointer click), `None` = keyboard
    /// activation (`detail` 0, no coordinates). Navigations and
    /// submissions land in the queue ([`Self::take_queued_actions`]).
    /// `command`: with the key that opens links in a tab behind.
    pub fn activate(&mut self, target: NodeId, mouse: Option<(f32, f32)>, command: bool) {
        let (is_mouse, x, y) = match mouse {
            Some((x, y)) => (true, x, y),
            None => (false, 0.0, 0.0),
        };
        let key = match command {
            true if cfg!(target_os = "macos") => "metaKey",
            true => "ctrlKey",
            false => "",
        };
        self.click_hook("__mb_activate", command, |ticket| {
            (target.raw(), is_mouse, x, y, key, ticket)
        });
    }

    /// The middle button was pressed and let go on `target`: `auxclick`,
    /// and a link opens in a tab behind.
    pub fn middle_click(&mut self, target: NodeId, (x, y): (f32, f32)) {
        self.click_hook("__mb_middle_click", true, |ticket| {
            (target.raw(), x, y, ticket)
        });
    }

    fn click_hook<A: for<'js> rquickjs::function::IntoArgs<'js>>(
        &mut self,
        hook: &str,
        command: bool,
        args: impl FnOnce(f64) -> A,
    ) {
        let ticket = windows::new_ticket();
        self.own_window.command.set(command);
        self.own_window.ticket.set(ticket);
        self.in_input_scope(|| self.call_hook(hook, args(ticket)));
        self.own_window.command.set(false);
        self.own_window.ticket.set(0.0);
        self.drain_pending_jobs();
    }

    /// Fire one pointer or mouse event at `target` (compat round 5 1b);
    /// returns whether it was NOT canceled. Inside the input scope — on for
    /// a person's press and release only (`state/pointer.rs`).
    pub fn pointer_event(
        &mut self,
        target: NodeId,
        event_type: &str,
        init: PointerEventInit,
    ) -> bool {
        let event_type = event_type.to_string();
        let related = init.related.map_or(-1, |id| i64::from(id.raw()));
        let not_canceled = self.in_input_scope(|| {
            self.with_page(|ctx| {
                let Ok(fire) = ctx.globals().get::<_, Function<'_>>("__mb_pointer_event") else {
                    return true;
                };
                let at = vec![
                    f64::from(init.client.0),
                    f64::from(init.client.1),
                    f64::from(init.page.0),
                    f64::from(init.page.1),
                ];
                fire.call::<_, bool>((
                    target.raw(),
                    event_type,
                    at,
                    init.buttons,
                    related,
                    init.detail,
                ))
                .unwrap_or(true)
            })
        });
        self.drain_pending_jobs();
        not_canceled
    }

    /// One input-method event at `target` (compat round 5 1e, D8):
    /// `keydown` (229, `isComposing` = `composing`), `compositionstart` /
    /// `compositionupdate` / `compositionend`, `beforeinput` / `input`
    /// with `data`. A person's input — inside the input scope.
    pub fn ime_event(&mut self, target: NodeId, event_type: &str, data: &str, composing: bool) {
        let (event_type, data) = (event_type.to_string(), data.to_string());
        self.in_input_scope(|| {
            self.with_page(|ctx| {
                if let Ok(fire) = ctx.globals().get::<_, Function<'_>>("__mb_ime_event") {
                    let _ = crate::js::survey_hooks::keep_stop(
                        &ctx,
                        fire.call::<_, bool>((target.raw(), event_type, data, composing)),
                    );
                }
            })
        });
        self.drain_pending_jobs();
    }

    /// Enter's implicit submission from `field` (a text field, checkbox or
    /// radio) — the form's default button is clicked (compat round 5 1a).
    pub fn implicit_submit(&mut self, field: NodeId) {
        self.click_hook("__mb_implicit_submit", false, |ticket| {
            (field.raw(), ticket)
        });
    }

    /// The navigations and submissions activation queued since the last
    /// call, in order.
    pub fn take_queued_actions(&self) -> Vec<QueuedAction> {
        std::mem::take(&mut *self.action_queue.borrow_mut())
    }

    /// Of those, the focus moves alone. The rest stay for
    /// [`Self::take_queued_actions`].
    pub(crate) fn take_queued_focus(&self) -> Vec<ActivationAction> {
        let moves = |item: &mut QueuedAction| {
            matches!(
                item.action,
                ActivationAction::Focus(_) | ActivationAction::Blur(_)
            )
        };
        let mut queue = self.action_queue.borrow_mut();
        let taken = queue.extract_if(.., moves);
        taken.map(|item| item.action).collect()
    }

    /// Fire the pending `<details>` `toggle` events. Returns whether any
    /// were pending.
    pub(super) fn fire_details_toggles(&self) -> bool {
        let pending = std::mem::take(&mut *self.details_toggles.borrow_mut());
        if pending.is_empty() {
            return false;
        }
        for (id, was_open) in pending {
            self.call_hook("__mb_details_toggled", (id, was_open));
        }
        true
    }

    /// Synthesise a DOM event at `target` and bubble it through the
    /// parent chain. Text-node targets retarget to the nearest Element
    /// ancestor (matches what real browsers do — almost every author
    /// click handler expects `event.target` to be an Element).
    pub fn dispatch_event(&mut self, target: NodeId, event_type: &str) -> bool {
        self.dispatch_event_inner(target, event_type, None, true)
    }

    /// Direct dispatch — fires every listener registered on `target`
    /// for `event_type`, but does not walk up the parent chain. Used
    /// for non-bubbling events (`focus` / `blur`).
    pub fn dispatch_event_at(&mut self, target: NodeId, event_type: &str) -> bool {
        self.dispatch_event_inner(target, event_type, None, false)
    }

    /// Bubbling dispatch with a `key` payload exposed on the Event
    /// object. Used by BrowserState for `keydown` / `keyup`.
    pub fn dispatch_keyboard_event(&mut self, target: NodeId, event_type: &str, key: &str) -> bool {
        self.dispatch_event_inner(target, event_type, Some(key), true)
    }

    fn dispatch_event_inner(
        &mut self,
        target: NodeId,
        event_type: &str,
        key: Option<&str>,
        bubbles: bool,
    ) -> bool {
        crate::profile::time_block_detail(
            "js::dispatch_event",
            || event_type.to_string(),
            || self.dispatch_event_untimed(target, event_type, key, bubbles),
        )
    }

    fn dispatch_event_untimed(
        &mut self,
        target: NodeId,
        event_type: &str,
        key: Option<&str>,
        bubbles: bool,
    ) -> bool {
        // Retarget Text → nearest Element ancestor (Text wrappers don't
        // expose addEventListener; click handlers expect event.target to
        // be the Element it lives on) — in the flat tree, as Chrome does:
        // slotted text targets its slot (compat round 6 4b).
        let event_target = {
            let dom = self.dom.borrow();
            let mut cur = Some(target);
            loop {
                match cur {
                    Some(id) => match dom.get(id) {
                        Some(node) => match &node.node_type {
                            NodeType::Element(_) => break Some(id),
                            NodeType::Text(_) | NodeType::Comment(_) => {
                                cur = dom.flat_parent(id).or(node.parent)
                            }
                            NodeType::DocumentFragment => break None,
                        },
                        None => break None,
                    },
                    None => break None,
                }
            }
        };
        let Some(event_target) = event_target else {
            return false;
        };
        // The JS dispatcher builds the path (`Document::event_path` —
        // through slots and shadow roots, on to document and window when
        // connected). Non-bubbling events get it too: capture listeners on
        // the ancestors see them (2a-cap).
        let target_raw = event_target.raw();
        let event_type_str = event_type.to_string();
        let key_str: Option<String> = key.map(|s| s.to_string());
        let is_keyboard = key.is_some();
        let prevented: bool = self.in_input_scope(|| {
            self.with_page(|ctx| {
                let dispatcher: Function<'_> = match ctx.globals().get("__mb_dispatch_chain") {
                    Ok(f) => f,
                    Err(_) => return false,
                };
                dispatcher
                    .call::<_, bool>((target_raw, event_type_str, key_str, is_keyboard, bubbles))
                    .unwrap_or(false)
            })
        });
        // Drain microtasks/timers handlers may have queued before the
        // caller observes the result.
        self.drain_pending_jobs();
        prevented
    }
}
