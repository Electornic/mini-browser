// Small page-level APIs live consoles asked for (compat round 7 3h):
// global `reportError` (github), `document.fonts` (daum — `cannot read
// property 'ready' of undefined`), `window.getSelection` /
// `document.getSelection` (daum's drag-search). Each is the minimum that
// tells the truth: fonts are whatever the engine already has (nothing
// to wait for), and there is no document text selection to report.
(function () {
    var g = globalThis;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var StringCtor = String;
    var TypeErrorCtor = TypeError;
    var ErrorCtor = Error;
    var PromiseCtor = Promise;
    var SetCtor = Set;
    var report = g.__mb_report_error;
    var doc = g.document;

    function domError(name, message) {
        var err = new ErrorCtor(message);
        err.name = name;
        return err;
    }
    function install(obj, name, value) {
        defineProperty(obj, name, { value: value, writable: true, configurable: true });
    }

    // ---- reportError(e) ------------------------------------------------
    // HTML "report an exception": an `error` event at `window`; when no
    // listener cancels it, the console line an uncaught one gets.
    if (typeof g.reportError !== 'function') {
        install(g, 'reportError', function reportError(e) {
            if (arguments.length < 1) {
                throw new TypeErrorCtor("Failed to execute 'reportError' on 'Window': 1 argument required, but only 0 present.");
            }
            var message = '';
            try {
                message = e !== null && typeof e === 'object' && e.message !== undefined
                    ? StringCtor(e.message) : StringCtor(e);
            } catch (x) {}
            var notCancelled = true;
            try {
                var event = new g.ErrorEvent('error', {
                    cancelable: true, message: message, error: e,
                    filename: '', lineno: 0, colno: 0,
                });
                notCancelled = g.dispatchEvent(event);
            } catch (x) {}
            if (notCancelled) report('reportError', e);
        });
    }

    // ---- document.fonts (FontFaceSet) ----------------------------------
    // The fonts of the document as it came are in before its scripts run.
    // One that a script adds comes later (`state/fonts.rs`), which nothing
    // here tells: `ready` is settled, `status` is `loaded`, `check()` is
    // true, `load()` finds no new faces.
    function FontFaceSet() { throw new TypeErrorCtor('Illegal constructor'); }
    var ffsProto = FontFaceSet.prototype;
    var fonts = create(ffsProto);
    var faces = new SetCtor();
    var ready = PromiseCtor.resolve(fonts);
    defineProperty(ffsProto, 'ready', { get: function () { return ready; }, configurable: true, enumerable: true });
    defineProperty(ffsProto, 'status', { get: function () { return 'loaded'; }, configurable: true, enumerable: true });
    defineProperty(ffsProto, 'size', { get: function () { return faces.size; }, configurable: true, enumerable: true });
    install(ffsProto, 'check', function check() { return true; });
    install(ffsProto, 'load', function load() { return PromiseCtor.resolve([]); });
    install(ffsProto, 'add', function add(face) { faces.add(face); return this; });
    install(ffsProto, 'delete', function (face) { return faces.delete(face); });
    install(ffsProto, 'has', function has(face) { return faces.has(face); });
    install(ffsProto, 'clear', function clear() { faces.clear(); });
    install(ffsProto, 'forEach', function forEach(fn, thisArg) {
        var self = this;
        faces.forEach(function (face) { fn.call(thisArg, face, face, self); });
    });
    install(ffsProto, 'values', function values() { return faces.values(); });
    install(ffsProto, 'keys', function keys() { return faces.values(); });
    install(ffsProto, 'entries', function entries() { return faces.entries(); });
    install(ffsProto, Symbol.iterator, function () { return faces.values(); });
    // An event target that never fires (`loading` / `loadingdone` /
    // `loadingerror` aren't told).
    install(ffsProto, 'addEventListener', function addEventListener() {});
    install(ffsProto, 'removeEventListener', function removeEventListener() {});
    install(ffsProto, 'dispatchEvent', function dispatchEvent() { return true; });
    ['onloading', 'onloadingdone', 'onloadingerror'].forEach(function (name) {
        defineProperty(fonts, name, { value: null, writable: true, enumerable: true });
    });
    if (typeof g.FontFaceSet !== 'function') install(g, 'FontFaceSet', FontFaceSet);
    if (doc && doc.fonts === undefined) {
        defineProperty(doc, 'fonts', { get: function () { return fonts; }, configurable: true, enumerable: true });
    }

    // ---- getSelection() (Selection) ------------------------------------
    // The engine has no document text selection (text fields keep their
    // own), so the selection is empty: no ranges, '' as text. `addRange`
    // keeps the range a script gives it, the way Chrome holds at most one.
    function Selection() { throw new TypeErrorCtor('Illegal constructor'); }
    var selProto = Selection.prototype;
    var selection = create(selProto);
    var range = null;
    function getter(name, fn) {
        defineProperty(selProto, name, { get: fn, configurable: true, enumerable: true });
    }
    getter('rangeCount', function () { return range === null ? 0 : 1; });
    getter('type', function () { return range === null ? 'None' : (range.collapsed ? 'Caret' : 'Range'); });
    getter('isCollapsed', function () { return range === null || range.collapsed !== false; });
    getter('anchorNode', function () { return range === null ? null : (range.startContainer || null); });
    getter('anchorOffset', function () { return range === null ? 0 : (range.startOffset || 0); });
    getter('focusNode', function () { return range === null ? null : (range.endContainer || null); });
    getter('focusOffset', function () { return range === null ? 0 : (range.endOffset || 0); });
    getter('direction', function () { return 'none'; });
    install(selProto, 'getRangeAt', function getRangeAt(index) {
        if (range === null || +index !== 0) {
            throw domError('IndexSizeError', "Failed to execute 'getRangeAt' on 'Selection': " + index + ' is not a valid index.');
        }
        return range;
    });
    install(selProto, 'addRange', function addRange(r) { if (range === null && r) range = r; });
    install(selProto, 'removeRange', function removeRange(r) { if (r === range) range = null; });
    install(selProto, 'removeAllRanges', function removeAllRanges() { range = null; });
    install(selProto, 'empty', function empty() { range = null; });
    install(selProto, 'collapse', function collapse() { range = null; });
    install(selProto, 'setPosition', function setPosition() { range = null; });
    install(selProto, 'collapseToStart', function collapseToStart() {});
    install(selProto, 'collapseToEnd', function collapseToEnd() {});
    install(selProto, 'extend', function extend() {});
    install(selProto, 'selectAllChildren', function selectAllChildren() {});
    install(selProto, 'setBaseAndExtent', function setBaseAndExtent() {});
    install(selProto, 'deleteFromDocument', function deleteFromDocument() {});
    install(selProto, 'modify', function modify() {});
    install(selProto, 'containsNode', function containsNode() { return false; });
    install(selProto, 'toString', function toString() {
        if (range === null) return '';
        try { return StringCtor(range); } catch (x) { return ''; }
    });
    if (typeof g.Selection !== 'function') install(g, 'Selection', Selection);
    function getSelection() { return selection; }
    if (typeof g.getSelection !== 'function') install(g, 'getSelection', getSelection);
    if (doc && typeof doc.getSelection !== 'function') install(doc, 'getSelection', getSelection);
})();
