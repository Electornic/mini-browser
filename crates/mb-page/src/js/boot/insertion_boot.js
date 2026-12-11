
(function () {
    var g = globalThis;
    function take(name) { var f = g[name]; delete g[name]; return f; }
    var scriptsUnder = take('__mb_insertion_scripts');
    var prepareHook = take('__mb_insertion_prepare');
    var runInline = take('__mb_insertion_run_inline');
    var linkPrepare = take('__mb_insertion_link_prepare');
    var linkSheetUrl = take('__mb_insertion_link_sheet');
    var sheetOwners = take('__mb_insertion_sheet_owners');
    var cssomLength = take('__mb_cssom_length');
    var cssomRule = take('__mb_cssom_rule');
    var cssomInsert = take('__mb_cssom_insert');
    var cssomDelete = take('__mb_cssom_delete');
    var cssomOneRule = take('__mb_cssom_one_rule');
    var styleHasSheet = take('__mb_insertion_style_sheet');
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
    wrap(elementProto, 'replaceChildren', all);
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
    wrap(shadowRootProto, 'replaceChildren', all);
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
    // `link.sheet`: one object per (link, loaded URL); `style.sheet`: one
    // per `<style>` (url null).
    var sheets = new MapCtor();
    // `new CSSStyleSheet()` (compat round 7 4h): github's lazy custom-
    // element loader checks each selector it waits on with
    // `new CSSStyleSheet().insertRule(sel + '{}')` and drops the selector
    // (its elements never load) when that throws — it threw "Illegal
    // constructor". A constructed sheet is a detached rule list:
    // `insertRule` / `deleteRule` / `cssRules`, applied nowhere.
    function CSSStyleSheet(options) {
        if (new.target === undefined) {
            throw new TypeError("Failed to construct 'CSSStyleSheet': Please use the 'new' operator.");
        }
        return makeConstructedSheet(options, new.target.prototype);
    }
    var sheetProto = CSSStyleSheet.prototype;
    // The class is also the global (stage 3 off-table 2/6): Lit's `<style>`
    // fallback tests `x instanceof CSSStyleSheet`. Still no `replace` /
    // `replaceSync` / `adoptedStyleSheets` (nothing would apply an adopted
    // sheet), so Lit's feature check keeps choosing that fallback.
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
    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function nonConstructable(name, parentProto) {
        var ctor = function () { throw new TypeError('Illegal constructor'); };
        defineProperty(ctor, 'name', { value: name, configurable: true });
        if (parentProto) ctor.prototype = create(parentProto, {
            constructor: { value: ctor, writable: true, configurable: true },
        });
        defineProperty(g, name, { value: ctor, writable: true, configurable: true, enumerable: false });
        return ctor.prototype;
    }

    // A live list object (StyleSheetList, CSSRuleList): `length` / `item`
    // / iteration on `proto`, index access through a proxy — each read
    // asks the host again.
    var isIndex = /^(0|[1-9][0-9]*)$/;
    var reTest = RegExp.prototype.test;
    var ProxyCtor = Proxy;
    var reflectGet = Reflect.get, reflectHas = Reflect.has;
    var listSlots = new WeakMap();
    var weakGet = WeakMap.prototype.get, weakSet = WeakMap.prototype.set;
    function slotOf(list) {
        var slot = apply(weakGet, listSlots, [list]);
        if (!slot) throw new TypeError('Illegal invocation');
        return slot;
    }
    function listProtoFor(proto) {
        defineProperty(proto, 'length', {
            get: function () { return slotOf(this).length(); },
            configurable: true, enumerable: true,
        });
        defineProperty(proto, 'item', {
            value: function (i) {
                var slot = slotOf(this);
                i = i >>> 0;
                return i < slot.length() ? slot.item(i) : null;
            },
            writable: true, configurable: true, enumerable: true,
        });
        defineProperty(proto, Symbol.iterator, {
            value: function () {
                var slot = slotOf(this), i = 0;
                return {
                    next: function () {
                        return i < slot.length()
                            ? { value: slot.item(i++), done: false }
                            : { value: undefined, done: true };
                    },
                };
            },
            writable: true, configurable: true, enumerable: false,
        });
    }
    function liveList(proto, length, item) {
        var slot = { length: length, item: item };
        var proxy = new ProxyCtor(create(proto), {
            get: function (target, key, receiver) {
                if (typeof key === 'string' && apply(reTest, isIndex, [key])) {
                    var i = +key;
                    return i < length() ? item(i) : undefined;
                }
                return reflectGet(target, key, receiver);
            },
            has: function (target, key) {
                if (typeof key === 'string' && apply(reTest, isIndex, [key])) return +key < length();
                return reflectHas(target, key);
            },
        });
        apply(weakSet, listSlots, [proxy, slot]);
        return proxy;
    }

    // CSSOM rules (2f): `CSSRule`, `CSSStyleRule` (google's late-css check
    // asks `instanceof CSSStyleRule` + `selectorText`), `CSSRuleList`.
    // A rule object carries its source text as `cssText` — not
    // re-serialized — and is made on each read.
    var ruleProto = nonConstructable('CSSRule', null);
    var styleRuleProto = nonConstructable('CSSStyleRule', ruleProto);
    var ruleListProto = nonConstructable('CSSRuleList', null);
    listProtoFor(ruleListProto);
    var ruleTypes = new MapCtor([['import', 3], ['charset', 2], ['media', 4], ['font-face', 5],
        ['page', 6], ['keyframes', 7], ['namespace', 10], ['supports', 12]]);
    var atKeyword = /^@(?:-[a-z]+-)?([a-z-]+)/i;
    var strSlice = String.prototype.slice, strIndexOf = String.prototype.indexOf,
        strTrim = String.prototype.trim, reExec = RegExp.prototype.exec;
    function makeRule(sheet, text) {
        var at = apply(reExec, atKeyword, [text]);
        var rule = create(at ? ruleProto : styleRuleProto);
        var ro = function (name, value) {
            defineProperty(rule, name, { value: value, enumerable: true, configurable: true });
        };
        ro('cssText', text);
        ro('parentStyleSheet', sheet);
        ro('parentRule', null);
        if (at) {
            var type = apply(mapGet, ruleTypes, [apply(toLower, at[1], [])]);
            ro('type', type === undefined ? 0 : type);
        } else {
            ro('type', 1);
            var brace = apply(strIndexOf, text, ['{']);
            ro('selectorText', apply(strTrim, apply(strSlice, text, [0, brace < 0 ? text.length : brace]), []));
        }
        return rule;
    }
    // A sheet's owner and URL, for the prototype's `insertRule` /
    // `deleteRule`.
    var sheetInfo = new WeakMap();
    // `owner` is the `<link>` (url: its loaded sheet) or the `<style>`
    // (url null — an inline sheet is always same-origin).
    function makeSheet(owner, url) {
        var sheet = create(sheetProto);
        var ro = function (name, value) {
            defineProperty(sheet, name, { value: value, enumerable: true, configurable: true });
        };
        ro('href', url);
        ro('ownerNode', owner);
        ro('type', 'text/css');
        var title = getAttr(owner._nodeId, 'title');
        ro('title', title == null || title === '' ? null : title);
        ro('parentStyleSheet', null);
        ro('ownerRule', null);
        defineProperty(sheet, 'media', {
            get: function () {
                var text = getAttr(owner._nodeId, 'media');
                text = text == null ? '' : text;
                return { mediaText: text, length: text ? 1 : 0, toString: function () { return text; } };
            },
            enumerable: true, configurable: true,
        });
        // Approximation: a link sheet's flag is the link's `disabled`
        // attribute. A `<style>` sheet's is a flag of its own that the
        // cascade doesn't follow (2f).
        var ownFlag = false;
        defineProperty(sheet, 'disabled', url == null ? {
            get: function () { return ownFlag; },
            set: function (v) { ownFlag = !!v; },
            enumerable: true, configurable: true,
        } : {
            get: function () { return getAttr(owner._nodeId, 'disabled') != null; },
            set: function (v) {
                if (v) setAttr(owner._nodeId, 'disabled', '');
                else removeAttr(owner._nodeId, 'disabled');
            },
            enumerable: true, configurable: true,
        });
        // A `<style>` sheet: its live rule list (`cssom.rs`). A link
        // sheet: same origin, an empty list (its rules aren't exposed);
        // cross-origin, SecurityError (CSSOM — no CORS mode here).
        var id = owner._nodeId;
        var list = url == null
            ? liveList(ruleListProto,
                function () { return cssomLength(id); },
                function (i) {
                    var text = cssomRule(id, i);
                    return text == null ? null : makeRule(sheet, text);
                })
            : freeze({ length: 0, item: function () { return null; } });
        var rules = function () {
            if (url != null && originOf(url) !== originOf(g.location.href)) throw securityError();
            return list;
        };
        apply(weakSet, sheetInfo, [sheet, { id: id, url: url }]);
        defineProperty(sheet, 'cssRules', { get: rules, enumerable: true, configurable: true });
        defineProperty(sheet, 'rules', { get: rules, enumerable: true, configurable: true });
        return sheet;
    }
    // A constructed sheet (4h): its own rule list, owned by no node.
    function makeConstructedSheet(options, proto) {
        var sheet = create(proto);
        var ro = function (name, value) {
            defineProperty(sheet, name, { value: value, enumerable: true, configurable: true });
        };
        var opts = options == null ? {} : options;
        var mediaText = opts.media === undefined ? '' : StringCtor(opts.media);
        ro('href', null);
        ro('ownerNode', null);
        ro('type', 'text/css');
        ro('title', null);
        ro('parentStyleSheet', null);
        ro('ownerRule', null);
        var media = { mediaText: mediaText, length: mediaText ? 1 : 0, toString: function () { return mediaText; } };
        defineProperty(sheet, 'media', { get: function () { return media; }, enumerable: true, configurable: true });
        var ownFlag = !!opts.disabled;
        defineProperty(sheet, 'disabled', {
            get: function () { return ownFlag; },
            set: function (v) { ownFlag = !!v; },
            enumerable: true, configurable: true,
        });
        var texts = [];
        var list = liveList(ruleListProto,
            function () { return texts.length; },
            function (i) { return makeRule(sheet, texts[i]); });
        apply(weakSet, sheetInfo, [sheet, { id: null, url: null, rules: texts }]);
        var rules = function () { return list; };
        defineProperty(sheet, 'cssRules', { get: rules, enumerable: true, configurable: true });
        defineProperty(sheet, 'rules', { get: rules, enumerable: true, configurable: true });
        return sheet;
    }
    var splice = Array.prototype.splice;
    // `insertRule` / `deleteRule` (2f). A `<style>` sheet's edits are the
    // sheet the cascade sees (`cssom.rs` — CSS-in-JS "speedy" inserts:
    // styled-components, emotion). A link sheet stays read-only: same
    // origin, accepted and dropped; cross-origin, SecurityError.
    function infoOf(sheet) {
        var info = apply(weakGet, sheetInfo, [sheet]);
        if (!info) throw new TypeError('Illegal invocation');
        return info;
    }
    function editFailed(code) {
        if (code === -1) return domError('IndexSizeError', 'index out of range');
        if (code === -2) return domError('SyntaxError', 'failed to parse the rule');
        return domError('QuotaExceededError', 'too many rules in the sheet');
    }
    defineProperty(sheetProto, 'insertRule', {
        value: function (rule, index) {
            var info = infoOf(this);
            if (arguments.length < 1) throw new TypeError('insertRule: 1 argument required');
            index = index === undefined ? 0 : index >>> 0;
            if (info.rules) {
                // Constructed (4h): the same one-rule check as `<style>`.
                var text = cssomOneRule(StringCtor(rule));
                if (text == null) throw editFailed(-2);
                if (index > info.rules.length) throw editFailed(-1);
                if (info.rules.length >= 100000) throw editFailed(-3);
                apply(splice, info.rules, [index, 0, text]);
                return index;
            }
            if (info.url != null) {
                if (originOf(info.url) !== originOf(g.location.href)) throw securityError();
                return index;
            }
            var at = cssomInsert(info.id, StringCtor(rule), index);
            if (at < 0) throw editFailed(at);
            return at;
        },
        writable: true, configurable: true, enumerable: true,
    });
    defineProperty(sheetProto, 'deleteRule', {
        value: function (index) {
            var info = infoOf(this);
            if (arguments.length < 1) throw new TypeError('deleteRule: 1 argument required');
            if (info.rules) {
                index = index >>> 0;
                if (index >= info.rules.length) throw editFailed(-1);
                apply(splice, info.rules, [index, 1]);
                return;
            }
            if (info.url != null) {
                if (originOf(info.url) !== originOf(g.location.href)) throw securityError();
                return;
            }
            var code = cssomDelete(info.id, index >>> 0);
            if (code < 0) throw editFailed(code);
        },
        writable: true, configurable: true, enumerable: true,
    });
    function linkSheetOf(link) {
        var url = linkSheetUrl(link._nodeId);
        if (url == null) return null;
        var cached = apply(mapGet, sheets, [link._nodeId]);
        if (cached && cached.url === url) return cached.sheet;
        var sheet = makeSheet(link, url);
        apply(mapSet, sheets, [link._nodeId, { url: url, sheet: sheet }]);
        return sheet;
    }
    function styleSheetOf(style) {
        var cached = apply(mapGet, sheets, [style._nodeId]);
        if (cached) return cached.sheet;
        var sheet = makeSheet(style, null);
        apply(mapSet, sheets, [style._nodeId, { url: null, sheet: sheet }]);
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
        // More reflected strings (compat round 7 4h — apple's locale
        // switcher reads `link.hreflang.split(…)`).
        reflect(linkProto, 'hreflang', 'hreflang');
        reflect(linkProto, 'integrity', 'integrity');
        reflect(linkProto, 'referrerPolicy', 'referrerpolicy');
        reflect(linkProto, 'charset', 'charset');
        reflect(linkProto, 'rev', 'rev');
        reflect(linkProto, 'imageSrcset', 'imagesrcset');
        reflect(linkProto, 'imageSizes', 'imagesizes');
        // `crossOrigin` is nullable: null without the attribute.
        defineProperty(linkProto, 'crossOrigin', {
            get: function () {
                var v = getAttr(this._nodeId, 'crossorigin');
                if (v == null) return null;
                return apply(toLower, StringCtor(v), []) === 'use-credentials' ? 'use-credentials' : 'anonymous';
            },
            set: function (v) {
                if (v == null) this.removeAttribute('crossorigin');
                else this.setAttribute('crossorigin', StringCtor(v));
            },
            configurable: true, enumerable: true,
        });
        defineProperty(linkProto, 'disabled', {
            get: function () { return getAttr(this._nodeId, 'disabled') != null; },
            set: function (v) {
                if (v) this.setAttribute('disabled', '');
                else this.removeAttribute('disabled');
            },
            configurable: true, enumerable: true,
        });
        defineProperty(linkProto, 'sheet', {
            get: function () { return linkSheetOf(this); },
            configurable: true, enumerable: true,
        });
    }
    // `style.sheet` (2f): a connected `<style>`'s sheet, else null.
    var styleProto = g.HTMLStyleElement && g.HTMLStyleElement.prototype;
    if (styleProto) {
        defineProperty(styleProto, 'sheet', {
            get: function () { return styleHasSheet(this._nodeId) ? styleSheetOf(this) : null; },
            configurable: true, enumerable: true,
        });
    }

    // `document.styleSheets` (compat round 7 2f — google's xjs base script
    // reads `.length` before and after adding a `<style>`): a live
    // StyleSheetList in tree order, `<style>` and `<link rel=stylesheet>`
    // sheets of the document tree (`insertion.rs` `style_sheet_owners`).
    // Each read of the list asks the host again, so it is live.
    var makeElement = g.__mb_make_element;
    var tagName = g.__mb_elem_tag_name;
    function sheetAt(owners, i) {
        var owner = makeElement(owners[i]);
        return apply(toLower, tagName(owners[i]), []) === 'link'
            ? linkSheetOf(owner)
            : styleSheetOf(owner);
    }
    var listProto = nonConstructable('StyleSheetList', null);
    listProtoFor(listProto);
    var styleSheets = liveList(listProto,
        function () { return sheetOwners().length; },
        function (i) { return sheetAt(sheetOwners(), i); });
    defineProperty(g.document, 'styleSheets', {
        get: function () { return styleSheets; },
        configurable: true, enumerable: true,
    });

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
