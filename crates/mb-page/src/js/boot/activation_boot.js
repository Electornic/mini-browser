
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var find = take('__mb_act_find');
    var isDisabled = take('__mb_act_disabled');
    var formOwner = take('__mb_act_form_owner');
    var defaultButton = take('__mb_act_default_button');
    var blockers = take('__mb_act_implicit_blockers');
    var labelControl = take('__mb_act_label_control');
    var radioGroup = take('__mb_act_radio_group');
    var popoverOf = take('__mb_act_popover');
    var hrefOf = take('__mb_act_href');
    var detailsOf = take('__mb_act_details_of');
    var invalidControls = take('__mb_act_invalid_controls');
    var isSubmitButton = take('__mb_act_is_submit_button');
    var queue = take('__mb_act_queue');
    var fire = take('__mb_fire_internal');
    var getAttr = g.__mb_elem_get_attribute;
    var setAttr = g.__mb_elem_set_attribute;
    var removeAttr = g.__mb_elem_remove_attribute;
    var popoverInvoke = g.__mb_popover_invoke;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var LINK = 1, SUBMIT = 2, CHECKBOX = 3, RADIO = 4, SUMMARY = 5, LABEL = 6, POPOVER = 7;
    var POPOVER_ACTIONS = ['toggle', 'show', 'hide'];
    // HTML's "click in progress" flag, per element.
    var inProgress = create(null);
    g.__mb_survey.onStop(function () { inProgress = create(null); });

    function has(id, name) { return getAttr(id, name) != null; }
    // Checkedness is IDL state in Chrome (no MutationObserver record);
    // this engine keeps it in the attribute — the `_state` writers.
    var setState = g.__mb_elem_set_attribute_state;
    var removeState = g.__mb_elem_remove_attribute_state;
    function setChecked(id, on) {
        if (on) setState(id, 'checked', ''); else removeState(id, 'checked');
    }
    function changed(id, trusted) {
        fire(id, 'input', {}, true, false, trusted);
        fire(id, 'change', {}, true, false, trusted);
    }

    // `ticket`: what the engine gave with a person's (or agent's) own click,
    // 0 for a script's. Never a page's to see: these functions can be
    // called by it.
    function activate(id, mouse, x, y, ticket, command) {
        var found = find(id);
        if (!found.length) return;
        var el = found[0];
        // A disabled form control gets no click at all (HTML `click()`;
        // Chrome doesn't dispatch a mouse click to one either).
        if (isDisabled(el) || inProgress[el]) return;
        inProgress[el] = true;
        try {
            run(el, found.length > 1 ? found[1] : -1, found.length > 1 ? found[2] : 0,
                found.length > 1 ? found[3] : 0, mouse, x, y, ticket, command);
        } finally {
            delete inProgress[el];
        }
    }

    function run(el, target, kind, extra, mouse, x, y, ticket, command) {
        var trusted = !!ticket;
        // Legacy pre-activation: the handler sees the new state.
        var wasChecked = false, previous = -1, i;
        if (kind === CHECKBOX) {
            wasChecked = has(target, 'checked');
            setChecked(target, !wasChecked);
        } else if (kind === RADIO) {
            wasChecked = has(target, 'checked');
            var group = radioGroup(target);
            for (i = 0; i < group.length; i++) {
                if (group[i] !== target && has(group[i], 'checked')) previous = group[i];
            }
            if (!wasChecked) {
                for (i = 0; i < group.length; i++) {
                    if (group[i] !== target) setChecked(group[i], false);
                }
                setChecked(target, true);
            }
        }
        var props = {
            detail: mouse ? 1 : 0, clientX: x, clientY: y, screenX: x, screenY: y,
            pageX: x, pageY: y, offsetX: 0, offsetY: 0, button: 0, buttons: 0,
            ctrlKey: false, shiftKey: false, altKey: false, metaKey: false,
            relatedTarget: null,
        };
        // (Routers leave a Cmd+click to the browser.)
        if (command) props[command] = true;
        var ok = fire(el, 'click', props, true, true, trusted);
        if (kind === CHECKBOX || kind === RADIO) {
            if (!ok) {
                if (kind === CHECKBOX) setChecked(target, wasChecked);
                else if (!wasChecked) {
                    setChecked(target, false);
                    if (previous >= 0) setChecked(previous, true);
                }
            } else if (kind === CHECKBOX || !wasChecked) {
                changed(target, trusted);
            }
            return;
        }
        if (!ok) return;
        if (kind === LINK) {
            var href = hrefOf(target);
            if (href != null) queue(LINK, target, String(href), -1, ticket);
        } else if (kind === SUBMIT) {
            queue(SUBMIT, extra, '', target, ticket);
        } else if (kind === POPOVER) {
            var p = popoverOf(target);
            if (p.length) popoverInvoke(p[0], POPOVER_ACTIONS[p[1]]);
        } else if (kind === SUMMARY) {
            var details = detailsOf(target);
            if (details >= 0) {
                if (has(details, 'open')) removeAttr(details, 'open');
                else setAttr(details, 'open', '');
            }
        } else if (kind === LABEL) {
            // Chrome clicks the labelled control a second time.
            var control = labelControl(target);
            if (control >= 0 && control !== el) activate(control, mouse, x, y, ticket, command);
        }
    }

    function hidden(name, value) {
        defineProperty(g, name, {
            value: value, writable: false, configurable: false, enumerable: false,
        });
    }

    // Rust: a person's or the agent's click (`mouse` true, page
    // coordinates of the viewport) or keyboard activation (`mouse` false).
    // `command`: the event's name for the key that opens links in a tab
    // behind, if it was down ('' otherwise).
    hidden('__mb_activate', function (id, mouse, x, y, command, ticket) {
        activate(id, mouse, mouse ? x : 0, mouse ? y : 0, ticket || 0, command);
    });

    // Rust: the middle button went up where it went down. A link opens in a
    // tab behind (`command` is on while this runs).
    hidden('__mb_middle_click', function (id, x, y, ticket) {
        var found = find(id);
        if (!found.length) return;
        var props = {
            detail: 1, clientX: x, clientY: y, screenX: x, screenY: y,
            pageX: x, pageY: y, offsetX: 0, offsetY: 0, button: 1, buttons: 0,
            ctrlKey: false, shiftKey: false, altKey: false, metaKey: false,
            relatedTarget: null,
        };
        if (!fire(found[0], 'auxclick', props, true, true, true)) return;
        var href = found[2] === LINK ? hrefOf(found[1]) : null;
        if (href != null) queue(LINK, found[1], String(href), -1, ticket || 0);
    });

    // Rust: Enter in a field that submits implicitly (text field,
    // checkbox, radio). The default button is clicked; a disabled one
    // blocks it; without one the form submits only if this is its only
    // blocking field (HTML).
    hidden('__mb_implicit_submit', function (field, ticket) {
        ticket = ticket || 0;
        var form = formOwner(field);
        if (form < 0) return;
        var button = defaultButton(form);
        if (button >= 0) {
            if (!isDisabled(button)) activate(button, false, 0, 0, ticket);
            return;
        }
        if (blockers(form) <= 1) queue(SUBMIT, form, '', -1, ticket);
    });

    // Rust: `toggle` for details whose `open` changed — flat pairs of
    // (node, was open).
    hidden('__mb_details_toggled', function (pairs) {
        for (var i = 0; i + 1 < pairs.length; i += 2) {
            var id = pairs[i];
            var oldState = pairs[i + 1] ? 'open' : 'closed';
            var newState = has(id, 'open') ? 'open' : 'closed';
            try {
                fire(id, 'toggle', { oldState: oldState, newState: newState }, false, false, true);
            } catch (e) { /* a stale node */ }
        }
    });

    // Rust (compat round 5 1b): one pointer / mouse event at `id` — the
    // shape Pointer Events and UI Events give a mouse. Returns whether it
    // was NOT canceled. `related` < 0: no related target.
    hidden('__mb_pointer_event', function (id, type, at, buttons, related, detail) {
        var cx = at[0], cy = at[1], px = at[2], py = at[3];
        var boundary = type === 'pointerenter' || type === 'pointerleave' ||
            type === 'mouseenter' || type === 'mouseleave';
        var pointer = type.charAt(0) === 'p';
        var press = type === 'pointerdown' || type === 'pointerup' ||
            type === 'mousedown' || type === 'mouseup';
        var props = {
            clientX: cx, clientY: cy, pageX: px, pageY: py, screenX: cx, screenY: cy,
            x: cx, y: cy, offsetX: 0, offsetY: 0, movementX: 0, movementY: 0,
            button: press ? 0 : (pointer ? -1 : 0), buttons: buttons, detail: detail,
            ctrlKey: false, shiftKey: false, altKey: false, metaKey: false,
            relatedTarget: related >= 0 ? g.__mb_make_element(related) : null,
        };
        if (pointer) {
            props.pointerId = 1; props.pointerType = 'mouse'; props.isPrimary = true;
            props.width = 1; props.height = 1; props.pressure = buttons ? 0.5 : 0;
            props.tiltX = 0; props.tiltY = 0;
        }
        return fire(id, type, props, !boundary, !boundary, true);
    });

    // Rust (compat round 5 1e, D8): an input-method event at `id` —
    // `keydown` (key "Process", keyCode 229), `composition*` (`data`),
    // `beforeinput` / `input` (`insertCompositionText`, `isComposing`).
    // `composing`: the composition was open (the keydown's `isComposing`).
    // Returns whether it was NOT canceled.
    hidden('__mb_ime_event', function (id, type, data, composing) {
        var props;
        if (type === 'keydown') {
            props = { key: 'Process', code: '', keyCode: 229, which: 229, charCode: 0,
                      isComposing: composing, repeat: false, location: 0,
                      ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
            return fire(id, type, props, true, true, true);
        }
        if (type === 'beforeinput' || type === 'input') {
            props = { data: data, inputType: 'insertCompositionText', isComposing: true,
                      dataTransfer: null };
            return fire(id, type, props, true, false, true);
        }
        props = { data: data, locale: '' };
        return fire(id, type, props, true, type === 'compositionstart', true);
    });

    g.HTMLElement.prototype.click = function () {
        activate(this._nodeId, false, 0, 0, 0);
    };
    // `focus()` / `blur()` (compat round 6 2d — daum's header focuses its
    // search box from a Svelte action; without the method the header's
    // boundary threw and dropped the whole header). Queued like a link's
    // navigation: the host moves page focus after the script returns
    // (`ActivationAction::Focus` — only an element Tab could reach).
    var FOCUS = 8, BLUR = 9;
    g.HTMLElement.prototype.focus = function () { queue(FOCUS, this._nodeId, '', -1, 0); };
    g.HTMLElement.prototype.blur = function () { queue(BLUR, this._nodeId, '', -1, 0); };

    // Forms (compat round 7 1a). google and daum cancel Enter in their
    // search field and call `form.submit()` from the keydown handler;
    // without it Enter did nothing. The submission is queued like a
    // submit button's and leaves through the same path (GET query
    // encoding, the policy gate) after the script returns.
    var SUBMIT_SILENT = 10;
    var formProto = g.HTMLFormElement.prototype;
    var makeElement = g.__mb_make_element;
    function domError(name, message) {
        var err = new Error(name + ': ' + message);
        err.name = name;
        return err;
    }
    // `submit()`: no `submit` event, no validation (HTML).
    formProto.submit = function () { queue(SUBMIT_SILENT, this._nodeId, '', -1, 0); };
    // `requestSubmit(submitter?)`: like clicking `submitter` (or the form
    // with none) — validation, then a cancelable `submit` event carrying
    // `submitter`, then the submission. Validation covers `required` only
    // (`activation.rs` `invalid_controls`); each invalid control gets an
    // `invalid` event and nothing is submitted.
    formProto.requestSubmit = function (submitter) {
        var form = this._nodeId;
        var by = -1;
        if (submitter !== undefined && submitter !== null) {
            by = submitter._nodeId;
            if (by === undefined || !isSubmitButton(by)) {
                throw new TypeError("Failed to execute 'requestSubmit' on 'HTMLFormElement': " +
                    'The specified element is not a submit button.');
            }
            if (formOwner(by) !== form) {
                throw domError('NotFoundError', "Failed to execute 'requestSubmit' on " +
                    "'HTMLFormElement': The specified element is not owned by this form element.");
            }
        }
        if (!checkForm(form, by)) return;
        // Fired by the browser, so trusted (Chrome: `isTrusted` true).
        var ok = fire(form, 'submit', { submitter: by >= 0 ? makeElement(by) : null },
            true, true, true);
        if (ok) queue(SUBMIT_SILENT, form, '', by, 0);
    };
    // `invalid` (cancelable, not bubbling) at each failing control.
    function checkForm(form, by) {
        var bad = invalidControls(form, by);
        for (var i = 0; i < bad.length; i++) fire(bad[i], 'invalid', {}, false, true, true);
        return bad.length === 0;
    }
    formProto.checkValidity = function () { return checkForm(this._nodeId, -1); };
    formProto.reportValidity = formProto.checkValidity;
    // `control.form`: the form owner (a `form=` id, else the nearest
    // ancestor form).
    var formGetter = {
        get: function () {
            var f = formOwner(this._nodeId);
            return f >= 0 ? makeElement(f) : null;
        },
        configurable: true, enumerable: true,
    };
    var controls = ['HTMLInputElement', 'HTMLButtonElement', 'HTMLSelectElement',
        'HTMLTextAreaElement', 'HTMLFieldSetElement', 'HTMLOutputElement', 'HTMLObjectElement'];
    for (var ci = 0; ci < controls.length; ci++) {
        defineProperty(g[controls[ci]].prototype, 'form', formGetter);
    }
})();
