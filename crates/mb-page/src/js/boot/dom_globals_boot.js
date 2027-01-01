
(function () {
    // ---- Inheritance helper ------------------------------------------
    //
    // Define `Child` as a no-op constructor whose prototype chains to
    // `parentProto`. `name` is set on the constructor so `Element.name
    // === 'Element'` for the type-introspection patterns polyfills lean
    // on. We guard with `typeof` so repeated invocations (e.g. across
    // unit tests that share a process) don't clobber a constructor a
    // host program may already have installed.
    function defineCtor(name, parentProto) {
        if (typeof globalThis[name] === 'function') {
            return globalThis[name];
        }
        var ctor = function () {};
        if (parentProto) {
            ctor.prototype = Object.create(parentProto);
        }
        ctor.prototype.constructor = ctor;
        try {
            Object.defineProperty(ctor, 'name', { value: name, configurable: true });
        } catch (_) { /* engine refusing rename is fine */ }
        globalThis[name] = ctor;
        return ctor;
    }

    // ---- DOM constructor ladder --------------------------------------
    //
    //  EventTarget
    //    ├── Node
    //    │     ├── Element ── HTMLElement ── HTML*Element (many)
    //    │     ├── CharacterData ── Text / Comment
    //    │     ├── Document ── HTMLDocument
    //    │     └── DocumentFragment ── ShadowRoot
    //    └── Window  (window === globalThis)

    var EventTarget = defineCtor('EventTarget', null);
    // EventTarget's three canonical methods — placeholders until `event.rs`
    // replaces them with the real registry / dispatcher (compat round 4 2a)
    // and copies them onto element wrappers, `document` and `window`.
    EventTarget.prototype.addEventListener = function () {};
    EventTarget.prototype.removeEventListener = function () {};
    EventTarget.prototype.dispatchEvent = function () { return true; };

    var Node = defineCtor('Node', EventTarget.prototype);
    // Node.* type-code constants. Polyfills routinely branch on
    // `node.nodeType === Node.ELEMENT_NODE`; without these, the branch
    // compares against `undefined` and silently does nothing.
    Node.ELEMENT_NODE                = 1;
    Node.ATTRIBUTE_NODE              = 2;
    Node.TEXT_NODE                   = 3;
    Node.CDATA_SECTION_NODE          = 4;
    Node.PROCESSING_INSTRUCTION_NODE = 7;
    Node.COMMENT_NODE                = 8;
    Node.DOCUMENT_NODE               = 9;
    Node.DOCUMENT_TYPE_NODE          = 10;
    Node.DOCUMENT_FRAGMENT_NODE      = 11;
    // DocumentPosition flags from compareDocumentPosition. Not used by
    // many bundles but cheap to include and a few popular libs check
    // (`Node.DOCUMENT_POSITION_CONTAINED_BY`).
    Node.DOCUMENT_POSITION_DISCONNECTED            = 0x01;
    Node.DOCUMENT_POSITION_PRECEDING               = 0x02;
    Node.DOCUMENT_POSITION_FOLLOWING               = 0x04;
    Node.DOCUMENT_POSITION_CONTAINS                = 0x08;
    Node.DOCUMENT_POSITION_CONTAINED_BY            = 0x10;
    Node.DOCUMENT_POSITION_IMPLEMENTATION_SPECIFIC = 0x20;

    var CharacterData = defineCtor('CharacterData', Node.prototype);
    var Text = defineCtor('Text', CharacterData.prototype);
    /* var Comment = */ defineCtor('Comment', CharacterData.prototype);
    // The two other CharacterData kinds (10차 고침 묶음 — youtube's Shady DOM
    // polyfill reads `window[name].prototype` for all four and stops at
    // the first missing one, s10-3). An HTML document never holds either
    // node, so nothing is ever an instance — the names only have to be
    // there with the right chain.
    /* var CDATASection = */ defineCtor('CDATASection', Text.prototype);
    /* var ProcessingInstruction = */ defineCtor('ProcessingInstruction', CharacterData.prototype);
    // DocumentType (`<!DOCTYPE html>` node). Polyfills sweep its
    // prototype together with Element + CharacterData when patching
    // `.remove()` and friends, so it has to exist on the chain even
    // though we don't expose a real doctype to script today.
    /* var DocumentType = */ defineCtor('DocumentType', Node.prototype);

    var Element = defineCtor('Element', Node.prototype);
    var HTMLElement = defineCtor('HTMLElement', Element.prototype);

    // HTML* concrete element constructors. Many polyfills and feature-
    // detection libraries `instanceof` against these. Each one is a
    // chain-only ctor on top of `HTMLElement` — we never `new` them
    // ourselves, but having them be `typeof === 'function'` with the
    // right inheritance is what unblocks the bundles.
    var htmlElementTypes = [
        'HTMLAnchorElement', 'HTMLAreaElement',
        'HTMLBaseElement', 'HTMLBodyElement', 'HTMLBRElement',
        'HTMLButtonElement', 'HTMLCanvasElement', 'HTMLDataElement',
        'HTMLDataListElement', 'HTMLDetailsElement', 'HTMLDialogElement',
        'HTMLDivElement', 'HTMLDListElement', 'HTMLEmbedElement',
        'HTMLFieldSetElement', 'HTMLFormElement', 'HTMLHeadElement',
        'HTMLHeadingElement', 'HTMLHRElement', 'HTMLHtmlElement',
        'HTMLIFrameElement', 'HTMLImageElement', 'HTMLInputElement',
        'HTMLLabelElement', 'HTMLLegendElement', 'HTMLLIElement',
        'HTMLLinkElement', 'HTMLMapElement', 'HTMLMetaElement',
        'HTMLMeterElement', 'HTMLModElement', 'HTMLObjectElement',
        'HTMLOListElement', 'HTMLOptGroupElement', 'HTMLOptionElement',
        'HTMLOutputElement', 'HTMLParagraphElement', 'HTMLParamElement',
        'HTMLPictureElement', 'HTMLPreElement', 'HTMLProgressElement',
        'HTMLQuoteElement', 'HTMLScriptElement', 'HTMLSelectElement',
        'HTMLSlotElement', 'HTMLSourceElement', 'HTMLSpanElement',
        'HTMLStyleElement', 'HTMLTableCaptionElement', 'HTMLTableCellElement',
        'HTMLTableColElement', 'HTMLTableElement', 'HTMLTableRowElement',
        'HTMLTableSectionElement', 'HTMLTemplateElement', 'HTMLTextAreaElement',
        'HTMLTimeElement', 'HTMLTitleElement', 'HTMLTrackElement',
        'HTMLUListElement', 'HTMLUnknownElement',
    ];
    for (var i = 0; i < htmlElementTypes.length; i++) {
        defineCtor(htmlElementTypes[i], HTMLElement.prototype);
    }
    // `<audio>` and `<video>` share `HTMLMediaElement` (compat round 7 4h
    // — its stub members are in `html_api_boot.js`).
    var HTMLMediaElement = defineCtor('HTMLMediaElement', HTMLElement.prototype);
    defineCtor('HTMLAudioElement', HTMLMediaElement.prototype);
    defineCtor('HTMLVideoElement', HTMLMediaElement.prototype);

    // `SVGElement` (compat round 6 1c — off-table 1/2: velog's
    // framer-motion asks `e instanceof SVGElement`). Every element here is
    // in the HTML namespace (`namespaceURI`), so it has no instances yet.
    defineCtor('SVGElement', Element.prototype);

    var Document = defineCtor('Document', Node.prototype);
    // Pages still ship under the legacy `HTMLDocument` name. Same
    // prototype contents; the second constructor exists so
    // `instanceof HTMLDocument` works against the same object.
    /* var HTMLDocument = */ defineCtor('HTMLDocument', Document.prototype);
    void Document;
    var DocumentFragment = defineCtor('DocumentFragment', Node.prototype);
    // Minimal shadow roots (compat round 6, pulled forward from step 4 —
    // `dom_bootstrap.js`).
    defineCtor('ShadowRoot', DocumentFragment.prototype);

    // Window — `window === globalThis`, and (10차 유튜브 고침) the global
    // object inherits `Window.prototype` → `EventTarget.prototype` →
    // `Object.prototype`, as in a browser: youtube's Shady DOM polyfill
    // puts its saved `addEventListener` on `EventTarget.prototype` and
    // reads it back through `window` (s10-4). The global keeps its own
    // `addEventListener` & co. (event_boot.js), so nothing it had moves.
    var WindowCtor = defineCtor('Window', EventTarget.prototype);
    if (Object.getPrototypeOf(globalThis) !== WindowCtor.prototype) {
        Object.setPrototypeOf(globalThis, WindowCtor.prototype);
    }

    // ---- Event ladder ------------------------------------------------
    //
    // Used to live in event.rs; moved here so all constructor globals
    // are in one place. The dispatcher (`__mb_dispatch_chain`) still
    // builds plain-object events — these are anchors for polyfill
    // prototype-chain walks (`r.prototype = window.Event.prototype`).

    if (typeof globalThis.Event !== 'function') {
        globalThis.Event = function Event(type, init) {
            this.type = type || '';
            this.bubbles = !!(init && init.bubbles);
            this.cancelable = !!(init && init.cancelable);
            this.composed = !!(init && init.composed);
            this.defaultPrevented = false;
            this.target = null;
            this.currentTarget = null;
            this.timeStamp = globalThis.__mb_elapsed();
            this.eventPhase = 0;
        };
        globalThis.Event.prototype.constructor = globalThis.Event;
        globalThis.Event.prototype.preventDefault = function () {
            if (this.cancelable) { this.defaultPrevented = true; }
        };
        globalThis.Event.prototype.stopPropagation = function () {};
        globalThis.Event.prototype.stopImmediatePropagation = function () {};
        globalThis.Event.NONE             = 0;
        globalThis.Event.CAPTURING_PHASE  = 1;
        globalThis.Event.AT_TARGET        = 2;
        globalThis.Event.BUBBLING_PHASE   = 3;
    }
    if (typeof globalThis.CustomEvent !== 'function') {
        globalThis.CustomEvent = function CustomEvent(type, init) {
            globalThis.Event.call(this, type, init);
            this.detail = (init && init.detail !== undefined) ? init.detail : null;
        };
        globalThis.CustomEvent.prototype = Object.create(globalThis.Event.prototype);
        globalThis.CustomEvent.prototype.constructor = globalThis.CustomEvent;
    }
    // MouseEvent, KeyboardEvent, etc. — all chain to Event. Same chain-
    // anchor role as the HTML* constructors above.
    var eventTypes = [
        'UIEvent', 'MouseEvent', 'KeyboardEvent', 'WheelEvent',
        'FocusEvent', 'InputEvent', 'PointerEvent', 'TouchEvent',
        'DragEvent', 'CompositionEvent', 'ClipboardEvent',
        'ProgressEvent', 'StorageEvent', 'PopStateEvent',
        'HashChangeEvent', 'MessageEvent', 'ErrorEvent',
        'BeforeUnloadEvent', 'PageTransitionEvent',
        // youtube reads `AnimationEvent` (s10-4); the CSS-animation
        // events are never fired (no animations run), only constructible.
        'AnimationEvent', 'TransitionEvent',
    ];
    // Real constructors (compat round 4 2a — `new MouseEvent('click',
    // {bubbles: true})` has to make a dispatchable event): Event's own
    // fields, then the init dictionary's other members as plain fields.
    var EventCtor = globalThis.Event;
    var applyFn = Reflect.apply;
    function defineEventCtor(name) {
        if (typeof globalThis[name] === 'function') return;
        var ctor = function (type, init) {
            applyFn(EventCtor, this, [type, init]);
            if (init !== null && typeof init === 'object') {
                for (var k in init) {
                    if (!(k in this)) this[k] = init[k];
                }
            }
        };
        ctor.prototype = Object.create(EventCtor.prototype);
        ctor.prototype.constructor = ctor;
        try {
            Object.defineProperty(ctor, 'name', { value: name, configurable: true });
        } catch (_) { /* engine refusing rename is fine */ }
        globalThis[name] = ctor;
    }
    for (var j = 0; j < eventTypes.length; j++) {
        defineEventCtor(eventTypes[j]);
    }

    // `MutationObserver` is real since compat round 6 2a — `mutation.rs`
    // (registered after the DOM bootstrap; it replaced the stub that
    // stood here).
})();
