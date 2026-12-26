
(function () {
    var doc = {};

    doc.getElementById = function (id) {
        var nid = globalThis.__mb_doc_get_element_by_id(String(id));
        return nid == null ? null : globalThis.__mb_make_element(nid);
    };

    doc.querySelector = function (selector) {
        var nid = globalThis.__mb_doc_query_selector(String(selector));
        return nid == null ? null : globalThis.__mb_make_element(nid);
    };

    doc.querySelectorAll = function (selector) {
        var ids = globalThis.__mb_doc_query_selector_all(String(selector));
        var out = [];
        for (var i = 0; i < ids.length; i++) out.push(globalThis.__mb_make_element(ids[i]));
        return out;
    };

    doc.getElementsByClassName = function (className) {
        var ids = globalThis.__mb_doc_get_elements_by_class_name(String(className));
        var out = [];
        for (var i = 0; i < ids.length; i++) out.push(globalThis.__mb_make_element(ids[i]));
        return out;
    };

    doc.createElement = function (tag) {
        var nid = globalThis.__mb_doc_create_element(String(tag));
        return globalThis.__mb_make_element(nid);
    };

    // createElementNS — frameworks call this for SVG (`http://www.w3.org/
    // 2000/svg`). We don't render SVG, but the call must not throw or the
    // whole render aborts; the namespace is dropped and a plain element is
    // created so the DOM tree still builds.
    doc.createElementNS = function (_ns, tag) {
        var nid = globalThis.__mb_doc_create_element(String(tag));
        return globalThis.__mb_make_element(nid);
    };

    doc.createTextNode = function (text) {
        var nid = globalThis.__mb_doc_create_text_node(String(text));
        return globalThis.__mb_make_text(nid);
    };

    doc.createComment = function (data) {
        var nid = globalThis.__mb_doc_create_comment(String(data));
        return globalThis.__mb_make_comment(nid);
    };

    // Compat round 6 1c (D7): no navigation source is remembered, so
    // always "no referrer"; the engine always lays out in standards mode.
    Object.defineProperty(doc, 'referrer', { value: '', enumerable: true, configurable: true });
    Object.defineProperty(doc, 'compatMode', { value: 'CSS1Compat', enumerable: true, configurable: true });
    // Page visibility (10차 고침 묶음 — youtube, twitch, instagram and threads
    // all read it, s10-3): hidden behind another tab of a window
    // (docs/tabs.md, `state/behind.rs`), else always shown. Never
    // prerendering.
    var hidden = false;
    globalThis.__mb_set_hidden = function (value) { hidden = value; };
    Object.defineProperty(doc, 'visibilityState', {
        get: function () { return hidden ? 'hidden' : 'visible'; },
        enumerable: true, configurable: true,
    });
    Object.defineProperty(doc, 'hidden', {
        get: function () { return hidden; },
        enumerable: true, configurable: true,
    });
    // `document.URL` / `documentURI` (compat round 7 3h — daum's ad script
    // reads `top.document.URL` once `top` exists): the page's address.
    ['URL', 'documentURI'].forEach(function (name) {
        Object.defineProperty(doc, name, {
            get: function () { return globalThis.location.href; },
            enumerable: true, configurable: true,
        });
    });

    // `document.domain` (compat round 7 4h — github's cookie helper throws
    // "Unable to get document domain" when it is missing): the host name,
    // '' for a page without one (`file:`, `about:blank`). The legacy setter
    // only narrows to the same host or a dot-suffix of it — what pages set
    // it to — and changes nothing else here (one origin per runtime, no
    // frames to relax against); anything else is a SecurityError.
    var domainOverride = null;
    Object.defineProperty(doc, 'domain', {
        get: function () {
            if (domainOverride !== null) return domainOverride;
            var host = globalThis.location.hostname;
            return host == null ? '' : String(host);
        },
        set: function (v) {
            var host = String(globalThis.location.hostname || '');
            var want = String(v).toLowerCase();
            var ok = host !== '' && want !== '' && (want === host
                || (host.length > want.length + 1
                    && host.slice(host.length - want.length - 1) === '.' + want
                    && want.indexOf('.') !== -1));
            if (!ok) {
                var err = new Error("Failed to set the 'domain' property on 'Document': '" + v + "' is not a suffix of '" + host + "'.");
                err.name = 'SecurityError';
                throw err;
            }
            domainOverride = want;
        },
        enumerable: true, configurable: true,
    });

    doc.createDocumentFragment = function () {
        return globalThis.__mb_make_fragment();
    };

    // One document per runtime, so importing is copying (compat round 6
    // 1b — a `<template>`'s content is the usual source).
    doc.importNode = function (node, deep) {
        if (node === null || typeof node !== 'object' || typeof node._nodeId !== 'number') {
            throw new TypeError("Failed to execute 'importNode' on 'Document': parameter 1 is not of type 'Node'.");
        }
        return node.cloneNode(!!deep);
    };

    Object.defineProperty(doc, 'body', {
        get: function () {
            var nid = globalThis.__mb_doc_body();
            return nid == null ? null : globalThis.__mb_make_element(nid);
        },
        configurable: true, enumerable: true,
    });

    Object.defineProperty(doc, 'documentElement', {
        get: function () {
            var nid = globalThis.__mb_doc_document_element();
            return nid == null ? null : globalThis.__mb_make_element(nid);
        },
        configurable: true, enumerable: true,
    });

    Object.defineProperty(doc, 'head', {
        get: function () {
            var nid = globalThis.__mb_doc_head();
            return nid == null ? null : globalThis.__mb_make_element(nid);
        },
        configurable: true, enumerable: true,
    });

    // addEventListener / removeEventListener / dispatchEvent are installed
    // by event.rs (one definition for every target, the 'document' key).

    // readyState: a string backed by a global the host's lifecycle drives
    // ('loading' at parse time -> 'interactive' after scripts ->
    // 'complete' after load). Defaults to 'loading' for a fresh runtime.
    if (typeof globalThis.__mb_ready_state !== 'string') {
        globalThis.__mb_ready_state = 'loading';
    }
    Object.defineProperty(doc, 'readyState', {
        get: function () { return globalThis.__mb_ready_state; },
        configurable: true, enumerable: true,
    });

    // `document.activeElement` / `shadowRoot.activeElement` (compat round
    // 7 2e): the page focus the host keeps, retargeted to the tree asked
    // about — the document falls back to the body; a shadow root to null
    // when focus is outside it.
    var activeHook = globalThis.__mb_active_element;
    delete globalThis.__mb_active_element;
    var makeElement = globalThis.__mb_make_element;
    function activeIn(scope) {
        var nid = activeHook(scope);
        return nid == null ? null : makeElement(nid);
    }
    Object.defineProperty(doc, 'activeElement', {
        get: function () { return activeIn(-1); },
        configurable: true, enumerable: true,
    });
    Object.defineProperty(globalThis.ShadowRoot.prototype, 'activeElement', {
        get: function () { return activeIn(this._nodeId); },
        configurable: true, enumerable: true,
    });

    globalThis.document = doc;
})();
