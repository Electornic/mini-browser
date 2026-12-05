
(function () {
    var isOpen = globalThis.__mb_popover_is_open;
    var setOpen = globalThis.__mb_popover_set_open;
    delete globalThis.__mb_popover_is_open;
    delete globalThis.__mb_popover_set_open;
    var isConnectedId = globalThis.__mb_popover_connected;
    delete globalThis.__mb_popover_connected;
    var getAttr = globalThis.__mb_elem_get_attribute;
    var setAttr = globalThis.__mb_elem_set_attribute;
    var removeAttr = globalThis.__mb_elem_remove_attribute;
    var makeElement = globalThis.__mb_make_element;
    var setTimeoutFn = globalThis.setTimeout;
    var EventCtor = globalThis.Event;
    var ErrorCtor = Error;
    var StringCtor = String;
    var defineProperty = Object.defineProperty;
    var getOwnDesc = Object.getOwnPropertyDescriptor;
    var apply = Function.prototype.call.bind(Function.prototype.apply);
    var elemProto = globalThis.HTMLElement.prototype;
    var dialogProto = globalThis.HTMLDialogElement.prototype;
    var dispatch = elemProto.dispatchEvent;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function connected(el) { return isConnectedId(el._nodeId); }
    function fire(el, type, init, extra) {
        var event = new EventCtor(type, init);
        for (var k in extra) defineProperty(event, k, { value: extra[k], enumerable: true });
        return apply(dispatch, el, [event]);
    }
    function later(fn) { setTimeoutFn(fn, 0); }

    // ---- popover -----------------------------------------------------------
    defineProperty(elemProto, 'popover', {
        get: function () {
            var v = getAttr(this._nodeId, 'popover');
            if (v == null) return null;
            v = StringCtor(v).toLowerCase();
            return v === '' || v === 'auto' ? 'auto' : (v === 'hint' ? 'hint' : 'manual');
        },
        set: function (v) {
            if (v == null) removeAttr(this._nodeId, 'popover');
            else setAttr(this._nodeId, 'popover', StringCtor(v));
        },
        configurable: true, enumerable: true,
    });
    function checkPopover(el, method) {
        if (getAttr(el._nodeId, 'popover') == null) {
            throw domError('NotSupportedError', method + ': the element is not a popover');
        }
    }
    function showPopover(el) {
        if (isOpen(el._nodeId)) return;
        if (!connected(el)) {
            throw domError('InvalidStateError', 'showPopover: the element is not connected');
        }
        var go = fire(el, 'beforetoggle', { cancelable: true },
                      { oldState: 'closed', newState: 'open' });
        if (!go || getAttr(el._nodeId, 'popover') == null || isOpen(el._nodeId)) return;
        setOpen(el._nodeId, true);
        later(function () { fire(el, 'toggle', {}, { oldState: 'closed', newState: 'open' }); });
    }
    function hidePopover(el) {
        if (!isOpen(el._nodeId)) return;
        fire(el, 'beforetoggle', {}, { oldState: 'open', newState: 'closed' });
        if (!isOpen(el._nodeId)) return;
        setOpen(el._nodeId, false);
        later(function () { fire(el, 'toggle', {}, { oldState: 'open', newState: 'closed' }); });
    }
    elemProto.showPopover = function () {
        checkPopover(this, 'showPopover');
        showPopover(this);
    };
    elemProto.hidePopover = function () {
        checkPopover(this, 'hidePopover');
        hidePopover(this);
    };
    elemProto.togglePopover = function (force) {
        checkPopover(this, 'togglePopover');
        var open = isOpen(this._nodeId);
        if (typeof force === 'object' && force !== null) force = force.force;
        var want = force === undefined ? !open : !!force;
        if (want && !open) showPopover(this);
        else if (!want && open) hidePopover(this);
        return isOpen(this._nodeId);
    };
    // The declarative button (`popovertarget` + `popovertargetaction`).
    globalThis.__mb_popover_invoke = function (id, action) {
        var el = makeElement(id);
        if (!el || getAttr(id, 'popover') == null) return;
        var open = isOpen(id);
        try {
            if (action === 'show') { if (!open) showPopover(el); }
            else if (action === 'hide') { if (open) hidePopover(el); }
            else if (open) hidePopover(el);
            else showPopover(el);
        } catch (e) { /* the default action never throws to the page */ }
    };

    // ---- dialog ------------------------------------------------------------
    var modal = new Map();
    var returnValues = new Map();
    var mapGet = Map.prototype.get, mapSet = Map.prototype.set, mapDelete = Map.prototype.delete;
    function isModal(id) { return apply(mapGet, modal, [id]) === true; }
    function hasOpen(id) { return getAttr(id, 'open') != null; }
    dialogProto.show = function () {
        var id = this._nodeId;
        if (hasOpen(id)) {
            if (isModal(id)) {
                throw domError('InvalidStateError', 'show: the dialog is already open as a modal');
            }
            return;
        }
        apply(mapDelete, modal, [id]);
        setAttr(id, 'open', '');
    };
    dialogProto.showModal = function () {
        var id = this._nodeId;
        if (hasOpen(id)) {
            if (isModal(id)) return;
            throw domError('InvalidStateError', 'showModal: the dialog is already open');
        }
        if (!connected(this)) {
            throw domError('InvalidStateError', 'showModal: the dialog is not connected');
        }
        if (isOpen(id)) {
            throw domError('InvalidStateError', 'showModal: the dialog is an open popover');
        }
        apply(mapSet, modal, [id, true]);
        setAttr(id, 'open', '');
    };
    dialogProto.close = function (value) {
        var id = this._nodeId;
        if (!hasOpen(id)) return;
        removeAttr(id, 'open');
        apply(mapDelete, modal, [id]);
        if (value !== undefined) apply(mapSet, returnValues, [id, StringCtor(value)]);
        var el = this;
        later(function () { fire(el, 'close', {}, {}); });
    };
    defineProperty(dialogProto, 'returnValue', {
        get: function () {
            var v = apply(mapGet, returnValues, [this._nodeId]);
            return v === undefined ? '' : v;
        },
        set: function (v) { apply(mapSet, returnValues, [this._nodeId, StringCtor(v)]); },
        configurable: true, enumerable: true,
    });
})();
