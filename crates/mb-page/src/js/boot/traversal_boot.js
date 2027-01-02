
(function () {
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var indexOf = Array.prototype.indexOf;
    var ErrorCtor = Error;
    var TypeErrorCtor = TypeError;
    var nodeParent = globalThis.__mb_node_parent;
    var nodeFirst = globalThis.__mb_node_first_child;
    var nodeLast = globalThis.__mb_node_last_child;
    var nodeNext = globalThis.__mb_node_next_sibling;
    var nodePrev = globalThis.__mb_node_prev_sibling;
    var docRoots = globalThis.__mb_doc_roots;
    var addIterator = globalThis.__mb_iterator_add;
    var iteratorPlace = globalThis.__mb_iterator_place;
    var moveIterator = globalThis.__mb_iterator_move;
    var makeNode = globalThis.__mb_make_node;
    delete globalThis.__mb_doc_roots;
    delete globalThis.__mb_iterator_add;
    delete globalThis.__mb_iterator_place;
    delete globalThis.__mb_iterator_move;
    var doc = globalThis.document;
    var stops = globalThis.__mb_stops;

    var NodeFilter = {
        FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3,
        SHOW_ALL: 0xFFFFFFFF, SHOW_ELEMENT: 0x1, SHOW_ATTRIBUTE: 0x2, SHOW_TEXT: 0x4,
        SHOW_CDATA_SECTION: 0x8, SHOW_ENTITY_REFERENCE: 0x10, SHOW_ENTITY: 0x20,
        SHOW_PROCESSING_INSTRUCTION: 0x40, SHOW_COMMENT: 0x80, SHOW_DOCUMENT: 0x100,
        SHOW_DOCUMENT_TYPE: 0x200, SHOW_DOCUMENT_FRAGMENT: 0x400, SHOW_NOTATION: 0x800,
    };
    if (typeof globalThis.NodeFilter === 'undefined') globalThis.NodeFilter = NodeFilter;
    var ACCEPT = 1, REJECT = 2, SKIP = 3;

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }

    // ---- tree navigation, with `document` above the top-level nodes ----
    function isNode(n) {
        return n === doc || (n !== null && typeof n === 'object' && typeof n._nodeId === 'number');
    }
    function nodeTypeOf(n) { return n === doc ? 9 : n.nodeType; }
    function parentOf(n) {
        if (n === doc) return null;
        var p = nodeParent(n._nodeId);
        if (p != null) return makeNode(p);
        return apply(indexOf, docRoots(), [n._nodeId]) >= 0 ? doc : null;
    }
    function firstChildOf(n) {
        if (n === doc) { var r = docRoots(); return r.length ? makeNode(r[0]) : null; }
        return makeNode(nodeFirst(n._nodeId));
    }
    function lastChildOf(n) {
        if (n === doc) { var r = docRoots(); return r.length ? makeNode(r[r.length - 1]) : null; }
        return makeNode(nodeLast(n._nodeId));
    }
    function siblingOf(n, forward) {
        if (n === doc) return null;
        var id = forward ? nodeNext(n._nodeId) : nodePrev(n._nodeId);
        if (id != null) return makeNode(id);
        if (nodeParent(n._nodeId) != null) return null;
        var roots = docRoots(), i = apply(indexOf, roots, [n._nodeId]);
        if (i < 0) return null;
        var j = forward ? i + 1 : i - 1;
        return j >= 0 && j < roots.length ? makeNode(roots[j]) : null;
    }

    // DOM "filter a node": the whatToShow mask, then the page's filter
    // (a function or an object with acceptNode). Re-entry throws.
    function filterNode(owner, node) {
        if (owner.__active) throw domError('InvalidStateError', 'the filter is already running');
        var bit = 1 << (nodeTypeOf(node) - 1);
        if (((owner.whatToShow >>> 0) & bit) === 0) return SKIP;
        var f = owner.filter;
        if (f === null || f === undefined) return ACCEPT;
        owner.__active = true;
        return stops.always(function () {
            var result = typeof f === 'function'
                ? apply(f, undefined, [node])
                : f.acceptNode(node);
            return +result;
        }, function () {
            owner.__active = false;
        });
    }

    function checkRoot(root, method) {
        if (!isNode(root)) {
            throw new TypeErrorCtor(method + ": parameter 1 is not of type 'Node'");
        }
    }
    function hide(obj, name, value) {
        defineProperty(obj, name, { value: value, writable: true, configurable: true, enumerable: false });
    }

    // ---- TreeWalker (DOM §6.2) -----------------------------------------
    function TreeWalker() { throw new TypeErrorCtor('Illegal constructor'); }
    var twProto = TreeWalker.prototype;

    function traverseChildren(w, first) {
        var node = first ? firstChildOf(w.currentNode) : lastChildOf(w.currentNode);
        while (node !== null) {
            var result = filterNode(w, node);
            if (result === ACCEPT) { w.currentNode = node; return node; }
            if (result === SKIP) {
                var child = first ? firstChildOf(node) : lastChildOf(node);
                if (child !== null) { node = child; continue; }
            }
            while (node !== null) {
                var sibling = siblingOf(node, first);
                if (sibling !== null) { node = sibling; break; }
                var parent = parentOf(node);
                if (parent === null || parent === w.root || parent === w.currentNode) return null;
                node = parent;
            }
        }
        return null;
    }
    function traverseSiblings(w, next) {
        var node = w.currentNode;
        if (node === w.root) return null;
        for (;;) {
            var sibling = siblingOf(node, next);
            while (sibling !== null) {
                node = sibling;
                var result = filterNode(w, node);
                if (result === ACCEPT) { w.currentNode = node; return node; }
                sibling = next ? firstChildOf(node) : lastChildOf(node);
                if (result === REJECT || sibling === null) sibling = siblingOf(node, next);
            }
            node = parentOf(node);
            if (node === null || node === w.root) return null;
            if (filterNode(w, node) === ACCEPT) return null;
        }
    }
    twProto.parentNode = function () {
        var node = this.currentNode;
        while (node !== null && node !== this.root) {
            node = parentOf(node);
            if (node !== null && filterNode(this, node) === ACCEPT) {
                this.currentNode = node;
                return node;
            }
        }
        return null;
    };
    twProto.firstChild = function () { return traverseChildren(this, true); };
    twProto.lastChild = function () { return traverseChildren(this, false); };
    twProto.nextSibling = function () { return traverseSiblings(this, true); };
    twProto.previousSibling = function () { return traverseSiblings(this, false); };
    twProto.previousNode = function () {
        var node = this.currentNode;
        while (node !== this.root) {
            var sibling = siblingOf(node, false);
            while (sibling !== null) {
                node = sibling;
                var result = filterNode(this, node);
                while (result !== REJECT) {
                    var last = lastChildOf(node);
                    if (last === null) break;
                    node = last;
                    result = filterNode(this, node);
                }
                if (result === ACCEPT) { this.currentNode = node; return node; }
                sibling = siblingOf(node, false);
            }
            if (node === this.root) return null;
            var parent = parentOf(node);
            if (parent === null) return null;
            node = parent;
            if (filterNode(this, node) === ACCEPT) { this.currentNode = node; return node; }
        }
        return null;
    };
    twProto.nextNode = function () {
        var node = this.currentNode;
        var result = ACCEPT;
        for (;;) {
            while (result !== REJECT) {
                var child = firstChildOf(node);
                if (child === null) break;
                node = child;
                result = filterNode(this, node);
                if (result === ACCEPT) { this.currentNode = node; return node; }
            }
            var sibling = null, temp = node;
            while (temp !== null) {
                if (temp === this.root) return null;
                sibling = siblingOf(temp, true);
                if (sibling !== null) { node = sibling; break; }
                temp = parentOf(temp);
            }
            if (temp === null) return null;
            result = filterNode(this, node);
            if (result === ACCEPT) { this.currentNode = node; return node; }
        }
    };

    doc.createTreeWalker = function (root, whatToShow, filter) {
        checkRoot(root, 'createTreeWalker');
        var w = Object.create(twProto);
        defineProperty(w, 'root', { value: root, enumerable: true, configurable: true });
        defineProperty(w, 'whatToShow', {
            value: whatToShow === undefined ? 0xFFFFFFFF : (whatToShow >>> 0),
            enumerable: true, configurable: true,
        });
        defineProperty(w, 'filter', {
            value: filter === undefined ? null : filter, enumerable: true, configurable: true,
        });
        hide(w, '__active', false);
        var current = root;
        defineProperty(w, 'currentNode', {
            get: function () { return current; },
            set: function (n) {
                checkRoot(n, 'currentNode');
                current = n;
            },
            enumerable: true, configurable: true,
        });
        return w;
    };

    // ---- NodeIterator (DOM §6.1) ---------------------------------------
    function NodeIterator() { throw new TypeErrorCtor('Illegal constructor'); }
    var niProto = NodeIterator.prototype;

    // Tree-order neighbours inside `root`.
    function following(node, root) {
        var child = firstChildOf(node);
        if (child !== null) return child;
        while (node !== null && node !== root) {
            var sib = siblingOf(node, true);
            if (sib !== null) return sib;
            node = parentOf(node);
        }
        return null;
    }
    function preceding(node, root) {
        if (node === root) return null;
        var sib = siblingOf(node, false);
        if (sib === null) return parentOf(node);
        var last = lastChildOf(sib);
        while (last !== null) { sib = last; last = lastChildOf(sib); }
        return sib;
    }
    // Where it is after what was taken out of the tree since (Rust keeps the
    // places of the last ones used, `mb-dom` `dom/iterators.rs`).
    function settle(it) {
        var place = iteratorPlace(it.__id);
        if (place === null || place === undefined) return;
        it.__reference = place[0] < 0 ? doc : makeNode(place[0]);
        it.__before = place[1] === 1;
    }
    function traverse(it, next) {
        settle(it);
        var node = it.__reference, before = it.__before;
        for (;;) {
            if (next) {
                if (!before) {
                    node = following(node, it.root);
                    if (node === null) return null;
                } else {
                    before = false;
                }
            } else {
                if (before) {
                    node = preceding(node, it.root);
                    if (node === null) return null;
                } else {
                    before = true;
                }
            }
            if (filterNode(it, node) === ACCEPT) break;
        }
        it.__reference = node;
        it.__before = before;
        moveIterator(it.__id, node === doc ? -1 : node._nodeId, before);
        return node;
    }
    niProto.nextNode = function () { return traverse(this, true); };
    niProto.previousNode = function () { return traverse(this, false); };
    niProto.detach = function () {};

    doc.createNodeIterator = function (root, whatToShow, filter) {
        checkRoot(root, 'createNodeIterator');
        var it = Object.create(niProto);
        defineProperty(it, 'root', { value: root, enumerable: true, configurable: true });
        defineProperty(it, 'whatToShow', {
            value: whatToShow === undefined ? 0xFFFFFFFF : (whatToShow >>> 0),
            enumerable: true, configurable: true,
        });
        defineProperty(it, 'filter', {
            value: filter === undefined ? null : filter, enumerable: true, configurable: true,
        });
        hide(it, '__active', false);
        hide(it, '__reference', root);
        hide(it, '__before', true);
        hide(it, '__id', addIterator(root === doc ? -1 : root._nodeId));
        defineProperty(it, 'referenceNode', {
            get: function () { settle(this); return this.__reference; }, enumerable: true, configurable: true,
        });
        defineProperty(it, 'pointerBeforeReferenceNode', {
            get: function () { settle(this); return this.__before; }, enumerable: true, configurable: true,
        });
        return it;
    };

    if (typeof globalThis.TreeWalker !== 'function') globalThis.TreeWalker = TreeWalker;
    if (typeof globalThis.NodeIterator !== 'function') globalThis.NodeIterator = NodeIterator;
})();
