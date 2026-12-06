
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var scriptsUnder = take('__mb_insertion_scripts');
    var prepareHook = take('__mb_insertion_prepare');
    var runInline = take('__mb_insertion_run_inline');
    var linkPrepare = take('__mb_insertion_link_prepare');
    var linkSheetUrl = take('__mb_insertion_link_sheet');
    var fireResource = take('__mb_fire_resource_event');
    var reportError = g.__mb_report_error;
    var getAttr = g.__mb_elem_get_attribute;
    var childIds = g.__mb_node_child_nodes;
    var setAttr = g.__mb_elem_set_attribute;
    var removeAttr = g.__mb_elem_remove_attribute;
    var NOT_STARTED = -1, RUN_INLINE = 1;
    var apply = Function.prototype.call.bind(Function.prototype.apply);
    var push = Array.prototype.push;
    var MapCtor = Map;
    var mapHas = Map.prototype.has, mapSet = Map.prototype.set, mapDelete = Map.prototype.delete;
    var sizeGet = Object.getOwnPropertyDescriptor(Map.prototype, 'size').get;
    var defineProperty = Object.defineProperty;
    var getOwnDescriptor = Object.getOwnPropertyDescriptor;
    var StringCtor = String;
    var toLower = String.prototype.toLowerCase;
    var mapGet = Map.prototype.get;
    var ErrorCtor = Error;
    var URLCtor = g.URL;
    var freeze = Object.freeze;
    var create = Object.create;

    // Scripts made by createElement[NS] and not started yet.
    var fresh = new MapCtor();
    // HTML's "force async" flag: set on a script made by a page script,
    // cleared once the page sets `async` itself.
    var forceAsync = new MapCtor();
    // Links made by createElement[NS] and not prepared yet (3c).
    var freshLinks = new MapCtor();
    function markIfScript(el, tag) {
        if (el && typeof el._nodeId === 'number') {
            var name = apply(toLower, StringCtor(tag), []);
            if (name === 'script') {
                apply(mapSet, fresh, [el._nodeId, true]);
                apply(mapSet, forceAsync, [el._nodeId, true]);
            } else if (name === 'link') {
                apply(mapSet, freshLinks, [el._nodeId, true]);
            }
        }
        return el;
    }
    function idle() {
        return apply(sizeGet, fresh, []) === 0 && apply(sizeGet, freshLinks, []) === 0;
    }
    var doc = g.document;
    var nativeCreate = doc.createElement;
    doc.createElement = function (tag) {
        return markIfScript(apply(nativeCreate, this, arguments), tag);
    };
    var nativeCreateNS = doc.createElementNS;
    if (typeof nativeCreateNS === 'function') {
        doc.createElementNS = function (ns, qualified) {
            var el = apply(nativeCreateNS, this, arguments);
            return ns === 'http://www.w3.org/1999/xhtml' ? markIfScript(el, qualified) : el;
        };
    }

    // Node ids the call may connect, taken before it runs (a fragment is
    // emptied by the insertion).
    function idsOf(nodes) {
        var out = [];
        for (var i = 0; i < nodes.length; i++) {
            var n = nodes[i];
            if (!n) continue;
            if (typeof n._nodeId === 'number' && n.nodeType === 11) {
                var kids = childIds(n._nodeId);
                for (var k = 0; k < kids.length; k++) apply(push, out, [kids[k]]);
            } else if (typeof n._nodeId === 'number') {
                apply(push, out, [n._nodeId]);
            }
        }
        return out;
    }
    function settle(ids) {
        if (!ids.length) return;
        var scripts = scriptsUnder(ids);
        for (var i = 0; i < scripts.length; i++) {
            var id = scripts[i];
            if (apply(mapHas, freshLinks, [id])) {
                if (linkPrepare(id) !== NOT_STARTED) apply(mapDelete, freshLinks, [id]);
                continue;
            }
            if (!apply(mapHas, fresh, [id])) continue;
            var code = prepareHook(id);
            if (code === NOT_STARTED) continue;
            apply(mapDelete, fresh, [id]);
            if (code === RUN_INLINE) {
                try { runInline(id); } catch (err) { reportError('script', err); }
            }
        }
    }
    // A fresh script whose own children / `src` a call changes.
    function freshSelf(node) {
        if (apply(sizeGet, fresh, []) === 0) return -1;
        return node && typeof node._nodeId === 'number' && apply(mapHas, fresh, [node._nodeId])
            ? node._nodeId : -1;
    }
    function wrap(proto, name, nodesOf) {
        var orig = proto && proto[name];
        if (typeof orig !== 'function') return;
        proto[name] = function () {
            if (idle()) return apply(orig, this, arguments);
            var ids = idsOf(nodesOf(arguments));
            var self = freshSelf(this);
            if (self !== -1) apply(push, ids, [self]);
            var result = apply(orig, this, arguments);
            settle(ids);
            return result;
        };
    }
    function first(a) { return [a[0]]; }
    function all(a) { var out = []; for (var i = 0; i < a.length; i++) apply(push, out, [a[i]]); return out; }
    function second(a) { return [a[1]]; }
    // A setter whose change may start the fresh script it is set on.
    function wrapSetter(proto, name) {
        var d = getOwnDescriptor(proto, name);
        if (!d || typeof d.set !== 'function') return;
        var origSet = d.set;
        defineProperty(proto, name, {
            get: d.get,
            set: function (v) {
                var self = freshSelf(this);
                apply(origSet, this, [v]);
                if (self !== -1) settle([self]);
            },
            configurable: true, enumerable: d.enumerable,
        });
    }

    var nodeProto = g.HTMLElement.prototype;
    var elementProto = g.Element.prototype;
    var charProto = g.CharacterData && g.CharacterData.prototype;
    wrap(nodeProto, 'appendChild', first);
    wrap(nodeProto, 'insertBefore', first);
    wrap(nodeProto, 'replaceChild', first);
    var childNode = ['before', 'after', 'replaceWith'];
    for (var c = 0; c < childNode.length; c++) {
        wrap(elementProto, childNode[c], all);
        wrap(charProto, childNode[c], all);
    }
    wrap(elementProto, 'append', all);
    wrap(elementProto, 'prepend', all);
    wrap(elementProto, 'insertAdjacentElement', second);
    wrapSetter(nodeProto, 'textContent');
    wrapSetter(nodeProto, 'innerHTML');
    // A shadow root copied its tree methods from the element prototype
    // before these wraps (`dom_bootstrap.js`): wrap its own (compat
    // round 6 4b — a script inserted into a connected host's shadow tree
    // runs).
    var shadowRootProto = g.ShadowRoot && g.ShadowRoot.prototype;
    wrap(shadowRootProto, 'appendChild', first);
    wrap(shadowRootProto, 'insertBefore', first);
    wrap(shadowRootProto, 'replaceChild', first);
    wrap(shadowRootProto, 'append', all);
    wrap(shadowRootProto, 'prepend', all);
    wrapSetter(nodeProto, 'src');
    var nativeSetAttribute = nodeProto.setAttribute;
    // A connected link's sheet follows its `href` / `rel` (3c).
    function relink(el) {
        if (el && typeof el._nodeId === 'number'
            && linkPrepare(el._nodeId) !== NOT_STARTED) apply(mapDelete, freshLinks, [el._nodeId]);
    }
    nodeProto.setAttribute = function (name) {
        var self = freshSelf(this);
        var result = apply(nativeSetAttribute, this, arguments);
        var lower = apply(toLower, StringCtor(name), []);
        if (self !== -1 && lower === 'src') settle([self]);
        if (lower === 'href' || lower === 'rel') relink(this);
        return result;
    };

    // HTMLScriptElement members (the `SCRIPT` row of `element.rs` protoFor).
    var scriptProto = g.HTMLScriptElement && g.HTMLScriptElement.prototype;
    if (scriptProto) {
        defineProperty(scriptProto, 'text', {
            get: function () { return this.textContent; },
            set: function (v) { this.textContent = v; },
            configurable: true, enumerable: true,
        });
        defineProperty(scriptProto, 'async', {
            get: function () {
                return getAttr(this._nodeId, 'async') != null
                    || apply(mapHas, forceAsync, [this._nodeId]);
            },
            set: function (v) {
                apply(mapDelete, forceAsync, [this._nodeId]);
                if (v) setAttr(this._nodeId, 'async', '');
                else removeAttr(this._nodeId, 'async');
            },
            configurable: true, enumerable: true,
        });
        defineProperty(scriptProto, 'defer', {
            get: function () { return getAttr(this._nodeId, 'defer') != null; },
            set: function (v) {
                if (v) setAttr(this._nodeId, 'defer', '');
                else removeAttr(this._nodeId, 'defer');
            },
            configurable: true, enumerable: true,
        });
    }

    // HTMLLinkElement members (the `LINK` row of `element.rs` protoFor).
    var linkProto = g.HTMLLinkElement && g.HTMLLinkElement.prototype;
    function reflect(proto, prop, attr) {
        defineProperty(proto, prop, {
            get: function () { var v = getAttr(this._nodeId, attr); return v == null ? '' : v; },
            set: function (v) { this.setAttribute(attr, StringCtor(v)); },
            configurable: true, enumerable: true,
        });
    }
    // `link.sheet`: one object per (link, loaded URL).
    var sheets = new MapCtor();
    function CSSStyleSheet() { throw new TypeError('Illegal constructor'); }
    var sheetProto = CSSStyleSheet.prototype;
    // The class is also the global (stage 3 off-table 2/6): Lit's `<style>`
    // fallback tests `x instanceof CSSStyleSheet`. Still not constructable,
    // and no `replace` / `replaceSync` / `adoptedStyleSheets`, so Lit's
    // feature check keeps choosing that fallback.
    defineProperty(g, 'CSSStyleSheet', {
        value: CSSStyleSheet, writable: true, configurable: true, enumerable: false,
    });
    function securityError() {
        var err = new ErrorCtor('SecurityError: cannot access rules of a cross-origin style sheet');
        err.name = 'SecurityError';
        return err;
    }
    function originOf(url) {
        try { return new URLCtor(url).origin; } catch (e) { return null; }
    }
    function makeSheet(link, url) {
        var sheet = create(sheetProto);
        var ro = function (name, value) {
            defineProperty(sheet, name, { value: value, enumerable: true, configurable: true });
        };
        ro('href', url);
        ro('ownerNode', link);
        ro('type', 'text/css');
        ro('title', null);
        ro('parentStyleSheet', null);
        defineProperty(sheet, 'media', {
            get: function () {
                var text = getAttr(link._nodeId, 'media');
                text = text == null ? '' : text;
                return { mediaText: text, length: text ? 1 : 0, toString: function () { return text; } };
            },
            enumerable: true, configurable: true,
        });
        // Approximation: the sheet's flag is the link's `disabled` attribute.
        defineProperty(sheet, 'disabled', {
            get: function () { return getAttr(link._nodeId, 'disabled') != null; },
            set: function (v) {
                if (v) link.setAttribute('disabled', '');
                else link.removeAttribute('disabled');
            },
            enumerable: true, configurable: true,
        });
        // Same origin: an empty rule list (rules aren't exposed);
        // cross-origin: SecurityError (CSSOM — no CORS mode here).
        var rules = function () {
            if (originOf(url) !== originOf(g.location.href)) throw securityError();
            return freeze({ length: 0, item: function () { return null; } });
        };
        defineProperty(sheet, 'cssRules', { get: rules, enumerable: true, configurable: true });
        defineProperty(sheet, 'rules', { get: rules, enumerable: true, configurable: true });
        return sheet;
    }
    if (linkProto) {
        defineProperty(linkProto, 'href', {
            get: function () {
                var raw = getAttr(this._nodeId, 'href');
                if (raw == null) return '';
                try { return new URLCtor(raw, g.location.href).href; } catch (e) { return raw; }
            },
            set: function (v) { this.setAttribute('href', StringCtor(v)); },
            configurable: true, enumerable: true,
        });
        reflect(linkProto, 'rel', 'rel');
        reflect(linkProto, 'media', 'media');
        reflect(linkProto, 'type', 'type');
        reflect(linkProto, 'as', 'as');
        defineProperty(linkProto, 'disabled', {
            get: function () { return getAttr(this._nodeId, 'disabled') != null; },
            set: function (v) {
                if (v) this.setAttribute('disabled', '');
                else this.removeAttribute('disabled');
            },
            configurable: true, enumerable: true,
        });
        defineProperty(linkProto, 'sheet', {
            get: function () {
                var url = linkSheetUrl(this._nodeId);
                if (url == null) return null;
                var cached = apply(mapGet, sheets, [this._nodeId]);
                if (cached && cached.url === url) return cached.sheet;
                var sheet = makeSheet(this, url);
                apply(mapSet, sheets, [this._nodeId, { url: url, sheet: sheet }]);
                return sheet;
            },
            configurable: true, enumerable: true,
        });
    }
    // A link's sheet task ended, or the document's links at parse end
    // (`JsRuntime::run_link_tasks` / `fire_document_link_events`).
    defineProperty(g, '__mb_link_settled', {
        value: function (id, ok) { fireResource(id, ok ? 'load' : 'error'); },
        enumerable: false,
    });

    // An external dynamic script's task ended (`JsRuntime::run_script_tasks`):
    // `load` when it was fetched (even if it threw), else `error`.
    defineProperty(g, '__mb_script_settled', {
        value: function (id, ok) { fireResource(id, ok ? 'load' : 'error'); },
        enumerable: false,
    });
})();
