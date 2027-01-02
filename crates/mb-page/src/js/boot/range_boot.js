// `Range` and `document.createRange()` (compat round 7 4h — github's
// React DOM measures a text node with `ownerDocument.createRange()` +
// `selectNodeContents` + `getClientRects` in a ResizeObserver callback; its
// code view and copy buttons build ranges with `setStart` / `setEnd` /
// `selectNode` and hand them to `getSelection().addRange`).
//
// The minimum that is honest: boundary points over the live tree, the
// setters and comparisons, `toString`, `commonAncestorContainer`, and
// geometry from the layout rects (`__mb_elem_box_metrics` /
// `__mb_elem_client_rects` — one frame late, like every other rect). A
// partly selected text node reports its whole box (no per-character
// geometry). Not done: `cloneContents` / `extractContents` /
// `deleteContents` / `insertNode` / `surroundContents` (no page asked yet),
// and a range does not follow tree mutations (a live range would move its
// boundaries when nodes are removed — offsets are clamped when read
// instead).
(function () {
    var g = globalThis;
    var doc = g.document;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var StringCtor = String;
    var TypeErrorCtor = TypeError;
    var ErrorCtor = Error;
    var WeakMapCtor = WeakMap;
    var apply = Function.prototype.call.bind(Function.prototype.apply);
    var push = Array.prototype.push;
    var wmGet = WeakMap.prototype.get, wmSet = WeakMap.prototype.set;
    var boxMetricsHook = g.__mb_elem_box_metrics;
    var clientRectsHook = g.__mb_elem_client_rects;
    function boxMetrics(id) { return boxMetricsHook ? boxMetricsHook(id) : null; }
    function clientRects(id) { return clientRectsHook ? clientRectsHook(id) : null; }

    function domError(name, message) {
        var err = new ErrorCtor(message);
        err.name = name;
        return err;
    }
    function install(obj, name, value) {
        defineProperty(obj, name, { value: value, writable: true, configurable: true });
    }
    function isNode(n) {
        return n !== null && typeof n === 'object' && (n === doc || typeof n.nodeType === 'number');
    }
    function isCharData(n) {
        var t = n.nodeType;
        return t === 3 || t === 4 || t === 7 || t === 8;
    }
    function kids(n) {
        if (n === doc) return n.documentElement ? [n.documentElement] : [];
        return n.childNodes || [];
    }
    function parentOf(n) {
        if (n === doc) return null;
        var p = n.parentNode;
        return p === undefined ? null : p;
    }
    function nodeLength(n) {
        if (n.nodeType === 10) return 0;
        if (isCharData(n)) {
            var d = n.data;
            return d == null ? 0 : StringCtor(d).length;
        }
        return kids(n).length;
    }
    function indexOf(n) {
        var p = parentOf(n);
        if (p === null) return 0;
        var list = kids(p);
        for (var i = 0; i < list.length; i++) if (list[i] === n) return i;
        return 0;
    }
    // A boundary point's sort key: the child index of every ancestor on
    // the way down, then the offset inside the container. A point before
    // a node is a prefix of every point inside it, so plain lexicographic
    // order (shorter prefix first) is tree order.
    function rootOf(n) {
        var p;
        while ((p = parentOf(n)) !== null) n = p;
        return n;
    }
    function keyOf(node, offset) {
        var key = [offset];
        var n = node, p;
        while ((p = parentOf(n)) !== null) {
            key.unshift(indexOf(n));
            n = p;
        }
        return key;
    }
    function compareKeys(a, b) {
        var len = a.length < b.length ? a.length : b.length;
        for (var i = 0; i < len; i++) {
            if (a[i] !== b[i]) return a[i] < b[i] ? -1 : 1;
        }
        return a.length === b.length ? 0 : (a.length < b.length ? -1 : 1);
    }
    function comparePoints(n1, o1, n2, o2) {
        if (n1 === n2) return o1 === o2 ? 0 : (o1 < o2 ? -1 : 1);
        return compareKeys(keyOf(n1, o1), keyOf(n2, o2));
    }

    var slots = new WeakMapCtor();
    function slotOf(range) {
        var s = apply(wmGet, slots, [range]);
        if (!s) throw new TypeErrorCtor('Illegal invocation');
        return s;
    }
    // Offsets clamp to the container's current length when read (the
    // range doesn't follow mutations — see the header).
    function clamp(node, offset) {
        var len = nodeLength(node);
        return offset > len ? len : offset;
    }
    function checkPoint(node, offset, what) {
        if (!isNode(node)) {
            throw new TypeErrorCtor("Failed to execute '" + what + "' on 'Range': parameter 1 is not of type 'Node'.");
        }
        if (node.nodeType === 10) {
            throw domError('InvalidNodeTypeError', "Failed to execute '" + what + "' on 'Range': The node provided is a doctype.");
        }
        offset = offset >>> 0;
        if (offset > nodeLength(node)) {
            throw domError('IndexSizeError', "Failed to execute '" + what + "' on 'Range': The offset " + offset + ' is larger than the node\'s length (' + nodeLength(node) + ').');
        }
        return offset;
    }
    function setStart(range, node, offset) {
        var s = slotOf(range);
        s.sc = node; s.so = offset;
        if (rootOf(node) !== rootOf(s.ec) || comparePoints(node, offset, s.ec, s.eo) > 0) {
            s.ec = node; s.eo = offset;
        }
    }
    function setEnd(range, node, offset) {
        var s = slotOf(range);
        s.ec = node; s.eo = offset;
        if (rootOf(node) !== rootOf(s.sc) || comparePoints(s.sc, s.so, node, offset) > 0) {
            s.sc = node; s.so = offset;
        }
    }
    function parentForSelect(node, what) {
        if (!isNode(node)) {
            throw new TypeErrorCtor("Failed to execute '" + what + "' on 'Range': parameter 1 is not of type 'Node'.");
        }
        var p = parentOf(node);
        if (p === null) {
            throw domError('InvalidNodeTypeError', "Failed to execute '" + what + "' on 'Range': the given Node has no parent.");
        }
        return p;
    }

    function Range() {
        if (new.target === undefined) {
            throw new TypeErrorCtor("Failed to construct 'Range': Please use the 'new' operator.");
        }
        var range = create(new.target.prototype);
        apply(wmSet, slots, [range, { sc: doc, so: 0, ec: doc, eo: 0 }]);
        return range;
    }
    var proto = Range.prototype;
    function getter(name, fn) {
        defineProperty(proto, name, { get: fn, configurable: true, enumerable: true });
    }
    getter('startContainer', function () { return slotOf(this).sc; });
    getter('startOffset', function () { var s = slotOf(this); return clamp(s.sc, s.so); });
    getter('endContainer', function () { return slotOf(this).ec; });
    getter('endOffset', function () { var s = slotOf(this); return clamp(s.ec, s.eo); });
    getter('collapsed', function () {
        var s = slotOf(this);
        return s.sc === s.ec && clamp(s.sc, s.so) === clamp(s.ec, s.eo);
    });
    getter('commonAncestorContainer', function () {
        var s = slotOf(this);
        var chain = [], n = s.sc;
        while (n !== null) { apply(push, chain, [n]); n = parentOf(n); }
        for (n = s.ec; n !== null; n = parentOf(n)) {
            for (var i = 0; i < chain.length; i++) if (chain[i] === n) return n;
        }
        return s.sc;
    });
    var constants = { START_TO_START: 0, START_TO_END: 1, END_TO_END: 2, END_TO_START: 3 };
    for (var c in constants) {
        defineProperty(Range, c, { value: constants[c], enumerable: true });
        defineProperty(proto, c, { value: constants[c], enumerable: true });
    }

    install(proto, 'setStart', function setStartM(node, offset) {
        setStart(this, node, checkPoint(node, offset, 'setStart'));
    });
    install(proto, 'setEnd', function setEndM(node, offset) {
        setEnd(this, node, checkPoint(node, offset, 'setEnd'));
    });
    install(proto, 'setStartBefore', function setStartBefore(node) {
        setStart(this, parentForSelect(node, 'setStartBefore'), indexOf(node));
    });
    install(proto, 'setStartAfter', function setStartAfter(node) {
        setStart(this, parentForSelect(node, 'setStartAfter'), indexOf(node) + 1);
    });
    install(proto, 'setEndBefore', function setEndBefore(node) {
        setEnd(this, parentForSelect(node, 'setEndBefore'), indexOf(node));
    });
    install(proto, 'setEndAfter', function setEndAfter(node) {
        setEnd(this, parentForSelect(node, 'setEndAfter'), indexOf(node) + 1);
    });
    install(proto, 'selectNode', function selectNode(node) {
        var p = parentForSelect(node, 'selectNode');
        var i = indexOf(node);
        var s = slotOf(this);
        s.sc = p; s.so = i; s.ec = p; s.eo = i + 1;
    });
    install(proto, 'selectNodeContents', function selectNodeContents(node) {
        if (!isNode(node)) {
            throw new TypeErrorCtor("Failed to execute 'selectNodeContents' on 'Range': parameter 1 is not of type 'Node'.");
        }
        if (node.nodeType === 10) {
            throw domError('InvalidNodeTypeError', "Failed to execute 'selectNodeContents' on 'Range': The node provided is a doctype.");
        }
        var s = slotOf(this);
        s.sc = node; s.so = 0; s.ec = node; s.eo = nodeLength(node);
    });
    install(proto, 'collapse', function collapse(toStart) {
        var s = slotOf(this);
        if (toStart) { s.ec = s.sc; s.eo = s.so; } else { s.sc = s.ec; s.so = s.eo; }
    });
    install(proto, 'cloneRange', function cloneRange() {
        var s = slotOf(this);
        var r = create(proto);
        apply(wmSet, slots, [r, { sc: s.sc, so: s.so, ec: s.ec, eo: s.eo }]);
        return r;
    });
    install(proto, 'detach', function detach() {});
    install(proto, 'compareBoundaryPoints', function compareBoundaryPoints(how, source) {
        var a = slotOf(this), b = slotOf(source);
        how = +how;
        if (how !== 0 && how !== 1 && how !== 2 && how !== 3) {
            throw domError('NotSupportedError', "Failed to execute 'compareBoundaryPoints' on 'Range': The comparison method provided must be one of 'START_TO_START', 'START_TO_END', 'END_TO_END', or 'END_TO_START'.");
        }
        if (rootOf(a.sc) !== rootOf(b.sc)) {
            throw domError('WrongDocumentError', "Failed to execute 'compareBoundaryPoints' on 'Range': The source range is in a different document.");
        }
        // START_TO_END compares this end with source start, etc.
        var thisStart = how === 0 || how === 3;
        var srcStart = how === 0 || how === 1;
        return comparePoints(
            thisStart ? a.sc : a.ec, thisStart ? a.so : a.eo,
            srcStart ? b.sc : b.ec, srcStart ? b.so : b.eo);
    });
    install(proto, 'comparePoint', function comparePoint(node, offset) {
        var s = slotOf(this);
        if (rootOf(node) !== rootOf(s.sc)) {
            throw domError('WrongDocumentError', "Failed to execute 'comparePoint' on 'Range': The node provided and the Range are not in the same tree.");
        }
        offset = checkPoint(node, offset, 'comparePoint');
        if (comparePoints(node, offset, s.sc, s.so) < 0) return -1;
        if (comparePoints(node, offset, s.ec, s.eo) > 0) return 1;
        return 0;
    });
    install(proto, 'isPointInRange', function isPointInRange(node, offset) {
        var s = slotOf(this);
        if (!isNode(node) || rootOf(node) !== rootOf(s.sc)) return false;
        offset = checkPoint(node, offset, 'isPointInRange');
        return comparePoints(node, offset, s.sc, s.so) >= 0
            && comparePoints(node, offset, s.ec, s.eo) <= 0;
    });
    install(proto, 'intersectsNode', function intersectsNode(node) {
        var s = slotOf(this);
        if (!isNode(node) || rootOf(node) !== rootOf(s.sc)) return false;
        var p = parentOf(node);
        if (p === null) return true;
        var i = indexOf(node);
        return comparePoints(p, i, s.ec, s.eo) < 0 && comparePoints(p, i + 1, s.sc, s.so) > 0;
    });

    // Walk the nodes under the common ancestor in tree order. `visit(node,
    // contained)` returns true to skip the node's subtree.
    //
    // Only the first and the last child on the way hold a boundary (its key,
    // from the common ancestor down); the ones between are all in the range.
    function walk(range, visit) {
        var s = slotOf(range);
        var top = range.commonAncestorContainer;
        if (isCharData(top)) { visit(top, false); return; }
        function go(n, depth, start, end) {
            var list = kids(n), last = list.length - 1;
            var first = start ? start[depth] : 0;
            var startsIn = start !== null && depth + 1 < start.length;
            var endsIn = end !== null && depth + 1 < end.length;
            if (end) {
                var until = endsIn ? end[depth] : end[depth] - 1;
                if (until < last) last = until;
            }
            for (var i = first; i <= last; i++) {
                var from = startsIn && i === first ? start : null;
                var to = endsIn && i === last ? end : null;
                if (!visit(list[i], !from && !to)) go(list[i], depth + 1, from, to);
            }
        }
        go(top, keyOf(top, 0).length - 1, keyOf(s.sc, s.so), keyOf(s.ec, s.eo));
    }

    install(proto, 'toString', function toString() {
        var s = slotOf(this);
        var so = clamp(s.sc, s.so), eo = clamp(s.ec, s.eo);
        if (s.sc === s.ec && s.sc.nodeType === 3) return StringCtor(s.sc.data).slice(so, eo);
        var out = '';
        walk(this, function (n) {
            if (n.nodeType !== 3) return false;
            var d = StringCtor(n.data);
            if (n === s.sc) out += d.slice(so);
            else if (n === s.ec) out += d.slice(0, eo);
            else out += d;
            return true;
        });
        return out;
    });

    function rect(x, y, w, h) {
        var r = { x: x, y: y, width: w, height: h, left: x, top: y, right: x + w, bottom: y + h };
        if (g.DOMRect && typeof g.DOMRect.fromRect === 'function') {
            try { return g.DOMRect.fromRect(r); } catch (e) {}
        }
        r.toJSON = function () { return { x: x, y: y, width: w, height: h, top: y, right: x + w, bottom: y + h, left: x }; };
        return r;
    }
    // A node's boxes, one per line when it was laid out across lines.
    function boxesOf(n, out) {
        if (typeof n._nodeId !== 'number') return;
        var m = boxMetrics(n._nodeId);
        if (!m) return;
        var lines = clientRects(n._nodeId);
        if (lines) {
            for (var i = 0; i + 3 < lines.length; i += 4) {
                apply(push, out, [rect(lines[i], lines[i + 1], lines[i + 2], lines[i + 3])]);
            }
        } else {
            apply(push, out, [rect(m[0], m[1], m[2], m[3])]);
        }
    }
    function rangeBoxes(range) {
        var s = slotOf(range);
        var out = [];
        if (range.collapsed) {
            // A caret in text: zero width at the start of the text's box
            // (Chrome: the caret's place; between elements, no box).
            var tmp = [];
            if (s.sc.nodeType === 3) boxesOf(s.sc, tmp);
            if (tmp.length) apply(push, out, [rect(tmp[0].left, tmp[0].top, 0, tmp[0].height)]);
            return out;
        }
        var top = range.commonAncestorContainer;
        if (isCharData(top)) { boxesOf(top, out); return out; }
        walk(range, function (n, contained) {
            if (contained && n.nodeType === 1) { boxesOf(n, out); return true; }
            if (n.nodeType === 3) { boxesOf(n, out); return true; }
            return false;
        });
        return out;
    }
    install(proto, 'getClientRects', function getClientRects() {
        var list = rangeBoxes(this);
        list.item = function (i) { var r = this[(+i) >>> 0]; return r === undefined ? null : r; };
        return list;
    });
    install(proto, 'getBoundingClientRect', function getBoundingClientRect() {
        var list = rangeBoxes(this);
        if (!list.length) return rect(0, 0, 0, 0);
        var l = Infinity, t = Infinity, r = -Infinity, b = -Infinity;
        for (var i = 0; i < list.length; i++) {
            var q = list[i];
            if (q.width === 0 && q.height === 0 && list.length > 1) continue;
            if (q.left < l) l = q.left;
            if (q.top < t) t = q.top;
            if (q.right > r) r = q.right;
            if (q.bottom > b) b = q.bottom;
        }
        if (l === Infinity) return rect(list[0].left, list[0].top, 0, 0);
        return rect(l, t, r - l, b - t);
    });
    // Parses in a `<template>` (scripts in it are inert — Chrome would run
    // them once the fragment is inserted).
    install(proto, 'createContextualFragment', function createContextualFragment(html) {
        var t = doc.createElement('template');
        t.innerHTML = StringCtor(html);
        var frag = doc.createDocumentFragment();
        var list = kids(t.content);
        while (list.length) frag.appendChild(list[0]);
        return frag;
    });

    install(g, 'Range', Range);
    if (doc && typeof doc.createRange !== 'function') {
        install(doc, 'createRange', function createRange() { return new Range(); });
    }
})();
