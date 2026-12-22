(function () {
    // DOM members on the prototype that owns them (10차 유튜브 고침,
    // docs/compat-survey10.md): the engine installs them on
    // `HTMLElement.prototype` (one wrapper prototype for every element),
    // so `Element.prototype.matches` and `Node.prototype.removeChild` were
    // `undefined` — youtube's Shady DOM polyfill saves those originals and
    // `.call`s them, and patches `Node.prototype` for its own nodes (s10-5:
    // `na.call` ×10, `m.call`). This runs last, after every module and
    // wrapper (script insertion, custom element reactions, `*AttributeNS`)
    // is on `HTMLElement.prototype`, and only moves each property — the
    // same function or accessor — one step up the chain, so an element
    // still finds the very member it found before. HTML-only members
    // (`style`, `dataset`, `offset*`, `click`/`focus`, `on*`, form
    // reflections) stay, and so do `nodeType`/`nodeName`/`nodeValue`/
    // `textContent`/`parentElement` (other node kinds give their own
    // value; a shared getter on Node would answer for them wrongly).
    var getOwnDesc = Object.getOwnPropertyDescriptor;
    var defineProperty = Object.defineProperty;
    var hasOwn = Object.prototype.hasOwnProperty;
    var apply = Reflect.apply;
    // The element wrapper prototype (custom elements swapped the
    // `HTMLElement` constructor but kept this prototype).
    var htmlProto = globalThis.HTMLElement.prototype;
    var elementProto = globalThis.Element.prototype;
    var nodeProto = globalThis.Node.prototype;
    function move(names, to) {
        for (var i = 0; i < names.length; i++) {
            var name = names[i];
            if (!apply(hasOwn, htmlProto, [name])) continue;
            var desc = getOwnDesc(htmlProto, name);
            // A member `to` already has (Node's own `cloneNode`) stays as
            // it is there; the element's copy is the same function.
            if (!apply(hasOwn, to, [name])) defineProperty(to, name, desc);
            delete htmlProto[name];
        }
    }
    move([
        'appendChild', 'removeChild', 'insertBefore', 'replaceChild', 'cloneNode',
    ], nodeProto);
    move([
        'getAttribute', 'setAttribute', 'hasAttribute', 'removeAttribute', 'toggleAttribute',
        'setAttributeNS', 'getAttributeNS', 'hasAttributeNS', 'removeAttributeNS',
        'matches', 'closest', 'querySelector', 'querySelectorAll',
        'getBoundingClientRect', 'attachShadow', 'shadowRoot', 'assignedSlot',
        'id', 'className', 'classList', 'tagName', 'localName', 'namespaceURI',
        'children', 'previousElementSibling', 'nextElementSibling', 'innerHTML',
        'clientWidth', 'clientHeight', 'scrollLeft', 'scrollTop', 'scrollWidth', 'scrollHeight',
        'scrollTo', 'scroll', 'scrollBy', 'scrollIntoView', 'scrollIntoViewIfNeeded',
    ], elementProto);
    // The vendor-prefixed name polyfills try after `matches` (Shady DOM:
    // `matches || matchesSelector || … || webkitMatchesSelector`).
    if (!apply(hasOwn, elementProto, ['webkitMatchesSelector']) && apply(hasOwn, elementProto, ['matches'])) {
        defineProperty(elementProto, 'webkitMatchesSelector', getOwnDesc(elementProto, 'matches'));
    }
})();
