use std::time::Instant;

use super::limits::MAX_DRAIN;
use super::*;

/// How often what a stopped script left half done is gone at.
const MAX_PUT_RIGHT: u32 = 3;

/// Jobs one microtask checkpoint may run (compat round 6 D11): a promise
/// or MutationObserver loop that never empties the queue stops here, and
/// the frame ends.
const MAX_JOBS_PER_CHECKPOINT: u32 = 100_000;

/// `slotchange` rounds one checkpoint may run (compat round 6 4b, D11's
/// kind of cap): listeners that keep reassigning slots stop here.
const MAX_SLOTCHANGE_ROUNDS: u32 = 100;

impl JsRuntime {
    pub fn execute(&mut self, source: &str) -> Result<String, String> {
        let result: Result<String, String> = self
            .eval_and_display(source, classic_script_options())
            .map_err(|caught| caught.with_stack_if_asked());
        // Promise/microtask drain mirrors boa's behaviour: the top-level
        // script completing should not leave a pending `Promise.resolve()
        // .then(...)` undelivered. Timers (4.8c) hook into the same drain.
        self.drain_pending_jobs();
        result
    }

    pub fn execute_with_url(
        &mut self,
        source: &str,
        url: &str,
    ) -> Result<String, Box<ScriptError>> {
        self.execute_script(source, url, None)
    }

    /// [`Self::execute_with_url`] for a document `<script>` element:
    /// `document.currentScript` is `script` while the script and the
    /// microtasks it queued run (HTML "clean up after running script"), and
    /// `null` again before any timer fires.
    pub fn execute_script(
        &mut self,
        source: &str,
        url: &str,
        script: Option<NodeId>,
    ) -> Result<String, Box<ScriptError>> {
        // When the caller knows the script's origin URL, hand it to rquickjs
        // as `EvalOptions::filename`. QuickJS uses this string both as the
        // source label on the compiled function and as the `Error.stack`
        // frame name, which is how errors get located (`error_location`).
        // The source is kept under the same label so a listener defined
        // here can still be pointed at after the top-level run.
        if url.is_empty() {
            return self.execute(source).map_err(|message| {
                Box::new(ScriptError {
                    message,
                    location: None,
                    near: None,
                    stack: None,
                })
            });
        }
        self.sources
            .borrow_mut()
            .insert(url.to_string(), Rc::from(source));
        let mut options = classic_script_options();
        options.filename = Some(url.to_string());
        self.current_script.set(script.map(NodeId::raw));
        survey::enter_script(url);
        let result = self.eval_and_display(source, options);
        if script.is_some() {
            self.drain_microtasks();
            self.current_script.set(None);
        }
        survey::leave_script();
        self.drain_pending_jobs();
        result.map_err(|caught| self.script_error(caught))
    }

    /// A host call into the page's callbacks (the timer and rAF runners, a
    /// microtask) that ended in an exception the runner's own JS couldn't
    /// catch — an uncatchable one, as `MB_JS_STOP_AT_CHECK` throws (10차
    /// 진단): the console's "Uncaught" line and stderr, located like a
    /// script's, instead of nothing.
    fn report_host_call_failure(&self, caught: CaughtMessage) {
        let err = self.script_error(caught);
        page_log!("script error: {err}");
        let script = err
            .location
            .as_ref()
            .map(|l| l.url.clone())
            .unwrap_or_default();
        self.report_uncaught(&script, &err);
    }

    /// The stops (`MB_JS_STOP_AT_CHECK`) that ended a host call whose
    /// errors nothing else reports ([`survey_hooks::keep_stop`]).
    fn report_kept_stops(&self) {
        for caught in survey_hooks::take_kept_stops() {
            self.report_host_call_failure(caught);
        }
    }

    /// A caught top-level exception, located against `sources`.
    fn script_error(&self, caught: CaughtMessage) -> Box<ScriptError> {
        let location = caught.stack.as_deref().and_then(error_location::locate);
        let sources = self.sources.borrow();
        let near = location
            .as_ref()
            .and_then(|l| error_location::near_for(&caught.message, sources.get(&l.url)?, l));
        Box::new(ScriptError {
            message: caught.message,
            location,
            near,
            stack: caught.stack,
        })
    }

    /// Run one module script (compat round 5 3d) and the microtasks it
    /// queued (timers and tasks are the caller's to drain — this runs from
    /// the task loop too). `document.currentScript` is `null` while it
    /// runs (HTML).
    /// External: `import` of its URL with the host's body (`load` /
    /// `error` are the caller's — [`Self::settle_script`]). Inline:
    /// compiled under its label with `import.meta.url` = the document URL.
    pub(crate) fn run_module(&mut self, script: ModuleScript) -> ModuleOutcome {
        let previous = self.current_script.replace(None);
        let document_url = self.location_url.borrow().clone();
        survey::enter_script(script.label());
        let outcome = self.with_page(|ctx| {
            let promise = match script {
                ModuleScript::External { body: None, .. } => return Err(None),
                ModuleScript::External {
                    url,
                    body: Some(body),
                } => {
                    self.modules.borrow_mut().prefetch(&url, body);
                    Module::import(&ctx, url)
                }
                ModuleScript::Inline { label, source } => {
                    self.sources
                        .borrow_mut()
                        .insert(label.clone(), Rc::from(source.as_str()));
                    let meta_url = if document_url.is_empty() {
                        "about:blank".to_string()
                    } else {
                        document_url.clone()
                    };
                    modules::compile(&ctx, &label, &meta_url, &source)
                        .and_then(|module| module.eval().map(|(_, promise)| promise))
                }
            };
            let promise = promise
                .catch(&ctx)
                .map_err(|caught| Some(format_caught_error(caught)))?;
            self.mutations.borrow_mut().begin_checkpoint();
            let mut jobs = 0;
            while ctx.execute_pending_job() {
                jobs += 1;
                if jobs >= MAX_JOBS_PER_CHECKPOINT {
                    self.note_job_cap();
                    break;
                }
            }
            match promise.state() {
                PromiseState::Pending => Ok(false),
                PromiseState::Resolved => Ok(true),
                PromiseState::Rejected => match promise.result::<Value>() {
                    Some(result) => match result.catch(&ctx) {
                        Ok(_) => Ok(true),
                        Err(caught) => Err(Some(format_caught_error(caught))),
                    },
                    None => Ok(false),
                },
            }
        });
        survey::leave_script();
        self.current_script.set(previous);
        match outcome {
            Ok(true) => ModuleOutcome::Completed,
            Ok(false) => ModuleOutcome::Pending,
            Err(None) => ModuleOutcome::FetchFailed,
            Err(Some(caught)) if caught.message.starts_with(modules::FETCH_FAILED) => {
                page_log!("[module] {}", caught.message);
                ModuleOutcome::FetchFailed
            }
            Err(Some(caught)) => ModuleOutcome::Threw(self.script_error(caught)),
        }
    }

    /// Merge a `<script type=importmap>`'s text into the document's import
    /// map (compat round 5 3d).
    pub(crate) fn register_import_map(&self, text: &str) {
        let document_url = self.location_url.borrow().clone();
        self.with_page(|ctx| {
            modules::register_import_map(&ctx, &self.modules, text, &document_url);
        });
    }

    /// Fire `load` (`ok`) or `error` at a script element, then drain.
    pub(crate) fn settle_script(&mut self, node: NodeId, ok: bool) {
        self.with_page(|ctx| {
            if let Ok(settled) = ctx.globals().get::<_, Function<'_>>("__mb_script_settled") {
                let _ = crate::js::survey_hooks::keep_stop(
                    &ctx,
                    settled.call::<_, ()>((node.raw(), ok)),
                );
            }
        });
        self.drain_pending_jobs();
    }

    /// Until when to wait for what is out, where the host waits at all.
    pub(super) fn waits_until(&self) -> Option<Instant> {
        let waits = self.wait_for_downloads.get();
        waits.then(|| self.patience.until()).flatten()
    }

    /// Every call into the page's scripts: what one that was stopped left
    /// half done is put right before anything else runs.
    pub(super) fn with_page<R>(&self, call: impl FnOnce(rquickjs::Ctx<'_>) -> R) -> R {
        let result = self.context.with(call);
        self.after_a_stop();
        result
    }

    /// Put right what a stopped script left as it was (`limits.rs`): none of
    /// its `finally` blocks ran, nor the engine's own around it.
    fn after_a_stop(&self) {
        // (That can come to the page's own code: a promise asks what it is
        // given for its `then`. So it may be stopped too, and goes on with
        // the rest, but not forever.)
        for _ in 0..MAX_PUT_RIGHT {
            if !self.script_limit.take_stopped() {
                return;
            }
            survey::no_script_runs();
            self.context.with(|ctx| {
                if let Ok(hook) = ctx.globals().get::<_, Function<'_>>("__mb_after_stop") {
                    let _ = hook.call::<_, ()>(()).catch(&ctx);
                }
            });
        }
        self.script_limit.take_stopped();
        survey::no_script_runs();
    }

    /// Hand finished `fetch()` / async XHR requests back to the page
    /// (compat round 7 4c — `requests.rs`): every one in flight, waiting,
    /// unless the shell said not to wait. Returns whether any settled.
    fn run_network_tasks(&mut self) -> bool {
        if !self.requests.borrow().has_inflight() {
            return false;
        }
        let until = self.waits_until();
        let finished = self.requests.borrow_mut().take_finished(until);
        if until.is_some() {
            self.patience.waited();
        }
        if finished.is_empty() {
            return false;
        }
        for (id, answer) in finished {
            let (response, error) = requests::settle_args(answer);
            self.with_page(|ctx| {
                if let Ok(settle) = ctx.globals().get::<_, Function<'_>>("__mb_net_settle") {
                    let _ = crate::js::survey_hooks::keep_stop(
                        &ctx,
                        settle.call::<_, ()>((id, response, error)),
                    );
                }
            });
            self.drain_microtasks();
        }
        true
    }

    /// Run the external dynamic scripts fetched since the last call, as
    /// tasks (compat round 5 3b): each runs at top level with
    /// `document.currentScript` = its element, its microtasks drain, then
    /// `load` (fetched — even if it threw) or `error` (the fetch failed)
    /// fires at it. Returns whether there were any. Called from the
    /// [`Self::drain_pending_jobs`] loop, never from inside a JS call.
    fn run_script_tasks(&mut self) -> bool {
        let mut tasks = self.dynamic_scripts.borrow_mut().take_tasks();
        if self.waits_until().is_none() {
            // The shell (compat round 7 4b): run the ones whose bodies are
            // here, and all that a module imports, in order, up to the first
            // still downloading; that one and the rest wait for a later frame.
            let modules = &self.modules;
            let is_in = |task: &mut insertion::ScriptTask| {
                if !task.body.arrived() || !task.module {
                    return task.body.arrived();
                }
                let source = task.body.text().unwrap_or_default();
                let mut modules = modules.borrow_mut();
                if task.external && task.body.text().is_some() {
                    modules.has_entry(&task.label, source);
                }
                modules.is_graph_in(&task.label, source)
            };
            if let Some(first) = tasks.iter_mut().position(|task| !is_in(task)) {
                let later = tasks.split_off(first);
                self.dynamic_scripts.borrow_mut().requeue_front(later);
            }
        }
        if tasks.is_empty() {
            return false;
        }
        for mut task in tasks {
            let body =
                std::mem::replace(&mut task.body, insertion::Body::Ready(None)).wait(&self.console);
            if task.module {
                // Module scripts (3d): `error` when the graph didn't load
                // (inline or external), else `load` for an external one.
                let label = task.label.clone();
                let script = if task.external {
                    ModuleScript::External {
                        url: task.label,
                        body,
                    }
                } else {
                    ModuleScript::Inline {
                        label: task.label,
                        source: body.unwrap_or_default(),
                    }
                };
                let ok = match self.run_module(script) {
                    ModuleOutcome::FetchFailed => false,
                    ModuleOutcome::Completed => {
                        survey::note_dynamic_completed();
                        true
                    }
                    ModuleOutcome::Pending => true,
                    ModuleOutcome::Threw(err) => {
                        page_log!("script error: {err}");
                        self.report_uncaught(&label, &err);
                        true
                    }
                };
                if !ok || task.external {
                    self.with_page(|ctx| {
                        if let Ok(settled) =
                            ctx.globals().get::<_, Function<'_>>("__mb_script_settled")
                        {
                            let _ = crate::js::survey_hooks::keep_stop(
                                &ctx,
                                settled.call::<_, ()>((task.node.raw(), ok)),
                            );
                        }
                    });
                }
                continue;
            }
            let fetched = body.is_some();
            if let Some(body) = body {
                self.sources
                    .borrow_mut()
                    .insert(task.label.clone(), Rc::from(body.as_str()));
                let mut options = classic_script_options();
                let label = crate::profile::enabled()
                    .then(|| crate::profile::url_without_query(&task.label));
                let script_label = task.label.clone();
                options.filename = Some(task.label);
                let previous = self.current_script.get();
                self.current_script.set(Some(task.node.raw()));
                survey::enter_script(&script_label);
                let result = crate::profile::time_block_detail(
                    "js::eval",
                    || label.unwrap_or_default(),
                    || self.eval_and_display(&body, options),
                );
                self.drain_microtasks();
                survey::leave_script();
                self.current_script.set(previous);
                match result {
                    Ok(_) => survey::note_dynamic_completed(),
                    Err(caught) => {
                        let err = self.script_error(caught);
                        page_log!("script error: {err}");
                        self.report_uncaught(&script_label, &err);
                    }
                }
            }
            self.with_page(|ctx| {
                if let Ok(settled) = ctx.globals().get::<_, Function<'_>>("__mb_script_settled") {
                    let _ = crate::js::survey_hooks::keep_stop(
                        &ctx,
                        settled.call::<_, ()>((task.node.raw(), fetched)),
                    );
                }
            });
        }
        true
    }

    /// `<img>` requests (`images.rs`): pick up new elements and `src`
    /// changes, take finished downloads (all of them, waiting, unless the
    /// shell said not to wait), then fire `load` / `error` as tasks.
    /// Returns whether any fired.
    fn run_image_tasks(&mut self) -> bool {
        self.refresh_images();
        self.images.borrow_mut().poll(self.waits_until());
        // The ones queued now (handlers may queue more: the next turn of
        // the loop takes those).
        let queued = self.images.borrow().queued_events();
        if queued == 0 {
            return false;
        }
        for _ in 0..queued {
            // Each handler may have changed another image's `src`: look
            // again before taking the next event.
            self.refresh_images();
            let Some(task) = self.images.borrow_mut().next_event() else {
                break;
            };
            self.with_page(|ctx| {
                let globals = ctx.globals();
                let _ = match task {
                    images::ImageTask::Settled {
                        node,
                        ok,
                        generation,
                    } => globals
                        .get::<_, Function<'_>>("__mb_image_settled")
                        .and_then(|f| f.call::<_, ()>((node, ok, generation))),
                    images::ImageTask::Superseded { node, generation } => globals
                        .get::<_, Function<'_>>("__mb_image_superseded")
                        .and_then(|f| f.call::<_, ()>((node, generation))),
                };
            });
            self.drain_microtasks();
        }
        true
    }

    fn refresh_images(&self) {
        let document = self.dom.borrow();
        let base = crate::net::Url::parse(&self.location_url.borrow()).ok();
        self.images
            .borrow_mut()
            .refresh(&document, base.as_ref(), &self.viewport.get());
    }

    // Evaluate `source` and render the completion value through
    // `__mb_display`, catching a JS exception as message + stack.
    fn eval_and_display(
        &self,
        source: &str,
        options: EvalOptions,
    ) -> Result<String, CaughtMessage> {
        self.with_page(|ctx| {
            let value: Value = ctx
                .eval_with_options::<Value, _>(source.as_bytes().to_vec(), options)
                .catch(&ctx)
                .map_err(format_caught_error)?;
            let formatter: Function = ctx
                .globals()
                .get("__mb_display")
                .map_err(|err| CaughtMessage::plain(err.to_string()))?;
            formatter
                .call::<_, String>((value,))
                .catch(&ctx)
                .map_err(format_caught_error)
        })
    }

    /// One microtask checkpoint: Promise jobs only (no timers) until the
    /// queue is empty — or until [`MAX_JOBS_PER_CHECKPOINT`] jobs ran
    /// (D11), which leaves the rest for the next frame (one console line)
    /// and sets `microtasks_left`. The MutationObserver delivery count
    /// starts again here.
    pub(super) fn drain_microtasks(&mut self) -> bool {
        self.mutations.borrow_mut().begin_checkpoint();
        self.microtasks_left.set(false);
        let mut progress = false;
        let mut jobs = 0;
        let mut slot_rounds = 0;
        // All of them together are a run, or a part of the script's they end.
        let ends_run = limits::begin_run_if_none();
        loop {
            match self.runtime.execute_pending_job() {
                Ok(true) => {
                    progress = true;
                    jobs += 1;
                    if jobs >= MAX_JOBS_PER_CHECKPOINT && self.runtime.is_job_pending() {
                        self.note_job_cap();
                        break;
                    }
                }
                // The queue is empty: `slotchange` for the slots whose
                // assigned nodes changed (DOM "signal a slot change" — the
                // mutation observer microtask), whose listeners may queue
                // more jobs.
                Ok(false) => {
                    if slot_rounds >= MAX_SLOTCHANGE_ROUNDS {
                        self.note_slotchange_cap();
                        break;
                    }
                    if !self.fire_slotchanges() {
                        break;
                    }
                    slot_rounds += 1;
                    progress = true;
                }
                Err(err) => {
                    page_log!("[jobs] error draining job queue: {err:?}");
                    // A job that ended in an exception nothing could catch
                    // (`MB_JS_STOP_AT_CHECK`): its "Uncaught" line says
                    // where.
                    let caught = self.with_page(|ctx| {
                        format_caught_error(CaughtError::from_error(
                            &ctx,
                            rquickjs::Error::Exception,
                        ))
                    });
                    if caught.stack.is_some() {
                        self.report_host_call_failure(caught);
                    }
                    // (The jobs after it have their turn in the next frame.)
                    self.microtasks_left.set(self.runtime.is_job_pending());
                    break;
                }
            }
        }
        if ends_run {
            limits::end_run();
        }
        progress
    }

    /// Fire `slotchange` at every slot whose assigned nodes differ from
    /// the last check (compat round 6 4b), in no particular order — the
    /// snapshot is a map. Returns whether any fired. A page without shadow
    /// roots, or one whose revision didn't move, costs one comparison.
    fn fire_slotchanges(&mut self) -> bool {
        let changed: Vec<u32> = {
            let document = self.dom.borrow();
            let revision = document.revision();
            let mut snapshot = self.slot_snapshot.borrow_mut();
            if snapshot.0 == revision {
                return false;
            }
            if !document.has_shadow_roots() && snapshot.1.is_empty() {
                snapshot.0 = revision;
                return false;
            }
            let now = document.slot_assignments();
            let mut changed: Vec<u32> = now
                .iter()
                .filter(|(slot, nodes)| snapshot.1.get(slot) != Some(nodes))
                .map(|(slot, _)| slot.raw())
                .collect();
            changed.extend(
                snapshot
                    .1
                    .keys()
                    .filter(|slot| !now.contains_key(slot) && document.get(**slot).is_some())
                    .map(|slot| slot.raw()),
            );
            changed.sort_unstable();
            *snapshot = (revision, now);
            changed
        };
        if changed.is_empty() {
            return false;
        }
        // (A call each: the one after one that was stopped has its own time.)
        for slot in changed {
            self.call_hook("__mb_fire_slotchange", (slot,));
        }
        true
    }

    /// `slotchange` kept changing slots past the round cap: one console
    /// line; the rest is seen at the next checkpoint.
    fn note_slotchange_cap(&self) {
        console::push(
            &self.console,
            "warn",
            format!(
                "[mb] slotchange: more than {MAX_SLOTCHANGE_ROUNDS} rounds in one checkpoint — \
                 the rest wait for the next one"
            ),
        );
    }

    /// The job cap was hit: one console line, the rest waits a frame.
    fn note_job_cap(&self) {
        self.microtasks_left.set(true);
        console::push(
            &self.console,
            "warn",
            format!(
                "[mb] more than {MAX_JOBS_PER_CHECKPOINT} microtasks in one checkpoint — \
                 the rest run in the next frame"
            ),
        );
    }

    pub fn drain_pending_jobs(&mut self) {
        crate::profile::time_block("js::drain_jobs", || self.drain_pending_jobs_inner());
    }

    fn drain_pending_jobs_inner(&mut self) {
        self.patience.begin();
        let started = Instant::now();
        let mut iterations = 0;
        loop {
            self.report_kept_stops();
            // (Counted or not: 1,024 turns of a slow timer are half an hour.)
            if iterations > 0 && started.elapsed() > MAX_DRAIN {
                page_log!("[jobs] gave up draining after {MAX_DRAIN:?}");
                break;
            }
            iterations += 1;
            // Microtasks first. At the job cap the rest waits for the
            // next frame (D11) — no timers or tasks after it either.
            let microtask_progress = self.drain_microtasks();
            if self.microtasks_left.get() {
                break;
            }
            // Then where a script's `history.back()` goes, now that the
            // promises of `popstate` have run.
            // Then finished `fetch()` / XHR requests (round 7 4c) — before
            // timers, so a response and its promise chain come ahead of
            // a timer, as when the request ran inside the call.
            if self.arrive_if_due() || self.run_network_tasks() {
                if iterations > 1024 {
                    page_log!("[jobs] gave up draining after {iterations} iterations");
                    break;
                }
                continue;
            }
            // Then any due timers.
            let timers_fired: u32 = match self.with_page(|ctx| {
                let runner: Function<'_> = match ctx.globals().get("__mb_run_timers") {
                    Ok(f) => f,
                    Err(_) => return Ok(0),
                };
                runner
                    .call::<_, u32>(())
                    .catch(&ctx)
                    .map_err(format_caught_error)
            }) {
                Ok(fired) => fired,
                Err(caught) => {
                    self.report_host_call_failure(caught);
                    0
                }
            };
            // `<details>` toggles are tasks too (round 5 1a), and so are
            // dynamic link sheets (3c) and external dynamic scripts (3b).
            let toggled = self.fire_details_toggles();
            let links_settled = self.run_link_tasks();
            let scripts_ran = self.run_script_tasks();
            let images_settled = self.run_image_tasks();
            if !microtask_progress
                && timers_fired == 0
                && !toggled
                && !links_settled
                && !scripts_ran
                && !images_settled
            {
                break;
            }
            // 1024 alternations is generous — nested 0-delay setTimeouts
            // resolve quickly in real workloads, and a runaway loop is a
            // script bug worth surfacing rather than hanging on.
            if iterations > 1024 {
                page_log!("[jobs] gave up draining after {iterations} iterations");
                break;
            }
        }
    }

    /// Fire every requestAnimationFrame callback that was registered up
    /// to now, snapshotting the queue first so a handler that
    /// re-schedules itself queues for the *next* frame (browser-spec
    /// behaviour). Each callback receives the current engine clock as a
    /// `DOMHighResTimeStamp` (millis). Microtasks queued by handlers
    /// drain after the snapshot completes.
    pub fn run_animation_frame_callbacks(&mut self) {
        let timestamp = self.clock.now_ms() as f64;
        let failed = self.with_page(|ctx| {
            let runner: Function<'_> = match ctx.globals().get("__mb_run_raf") {
                Ok(f) => f,
                Err(_) => return None,
            };
            runner
                .call::<_, ()>((timestamp,))
                .catch(&ctx)
                .map_err(format_caught_error)
                .err()
        });
        if let Some(caught) = failed {
            self.report_host_call_failure(caught);
        }
        self.drain_pending_jobs();
    }
}
