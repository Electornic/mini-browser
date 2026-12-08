// Geometry interfaces (compat round 7 3h): `DOMMatrixReadOnly` /
// `DOMMatrix` and `DOMPointReadOnly` / `DOMPoint`. apple's Apple TV
// gallery reads `new DOMMatrix(getComputedStyle(el).transform)` and died
// without it. Pure JS — a 4×4 matrix kept as 16 numbers in `m11, m12, …,
// m44` order (column-major for column vectors, as the spec writes it), a
// 2D flag, and the methods pages use. The string constructor reads what a
// computed `transform` gives (`none`, `matrix()`, `matrix3d()`) plus the
// plain px/angle functions; anything else is a `SyntaxError`, like Chrome.
(function () {
    var g = globalThis;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var NumberCtor = Number;
    var StringCtor = String;
    var TypeErrorCtor = TypeError;
    var ErrorCtor = Error;
    var isArray = Array.isArray;
    var mathCos = Math.cos, mathSin = Math.sin, mathPI = Math.PI;

    function domError(name, message) {
        var err = new ErrorCtor(message);
        err.name = name;
        return err;
    }
    var IDENTITY = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    var NAMES = ['m11', 'm12', 'm13', 'm14', 'm21', 'm22', 'm23', 'm24',
                 'm31', 'm32', 'm33', 'm34', 'm41', 'm42', 'm43', 'm44'];
    // a–f alias the 2D entries.
    var ALIASES = { a: 0, b: 1, c: 4, d: 5, e: 12, f: 13 };
    // Entries that must stay 0 / 1 for the matrix to be 2D.
    var THREE_D = { 2: 0, 3: 0, 6: 0, 7: 0, 8: 0, 9: 0, 10: 1, 11: 0, 14: 0, 15: 1 };

    function copy(m) {
        var out = new Array(16);
        for (var i = 0; i < 16; i++) out[i] = m[i];
        return out;
    }
    function from2d(a, b, c, d, e, f) {
        return [a, b, 0, 0, c, d, 0, 0, 0, 0, 1, 0, e, f, 0, 1];
    }
    // A·B (column vectors): R[c][r] = Σk A[k][r] · B[c][k].
    function mul(A, B) {
        var R = new Array(16);
        for (var c = 0; c < 4; c++) {
            for (var r = 0; r < 4; r++) {
                var s = 0;
                for (var k = 0; k < 4; k++) s += A[k * 4 + r] * B[c * 4 + k];
                R[c * 4 + r] = s;
            }
        }
        return R;
    }
    function translation(x, y, z) { return [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1]; }
    function scaling(x, y, z) { return [x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1]; }
    function rotationZ(deg) {
        var t = deg * mathPI / 180, c = mathCos(t), s = mathSin(t);
        return [c, s, 0, 0, -s, c, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    }
    function rotationX(deg) {
        var t = deg * mathPI / 180, c = mathCos(t), s = mathSin(t);
        return [1, 0, 0, 0, 0, c, s, 0, 0, -s, c, 0, 0, 0, 0, 1];
    }
    function rotationY(deg) {
        var t = deg * mathPI / 180, c = mathCos(t), s = mathSin(t);
        return [c, 0, -s, 0, 0, 1, 0, 0, s, 0, c, 0, 0, 0, 0, 1];
    }
    function skew(xDeg, yDeg) {
        var m = copy(IDENTITY);
        m[4] = Math.tan(xDeg * mathPI / 180);
        m[1] = Math.tan(yDeg * mathPI / 180);
        return m;
    }
    function invert(m) {
        var inv = new Array(16);
        inv[0] = m[5]*m[10]*m[15] - m[5]*m[11]*m[14] - m[9]*m[6]*m[15] + m[9]*m[7]*m[14] + m[13]*m[6]*m[11] - m[13]*m[7]*m[10];
        inv[4] = -m[4]*m[10]*m[15] + m[4]*m[11]*m[14] + m[8]*m[6]*m[15] - m[8]*m[7]*m[14] - m[12]*m[6]*m[11] + m[12]*m[7]*m[10];
        inv[8] = m[4]*m[9]*m[15] - m[4]*m[11]*m[13] - m[8]*m[5]*m[15] + m[8]*m[7]*m[13] + m[12]*m[5]*m[11] - m[12]*m[7]*m[9];
        inv[12] = -m[4]*m[9]*m[14] + m[4]*m[10]*m[13] + m[8]*m[5]*m[14] - m[8]*m[6]*m[13] - m[12]*m[5]*m[10] + m[12]*m[6]*m[9];
        inv[1] = -m[1]*m[10]*m[15] + m[1]*m[11]*m[14] + m[9]*m[2]*m[15] - m[9]*m[3]*m[14] - m[13]*m[2]*m[11] + m[13]*m[3]*m[10];
        inv[5] = m[0]*m[10]*m[15] - m[0]*m[11]*m[14] - m[8]*m[2]*m[15] + m[8]*m[3]*m[14] + m[12]*m[2]*m[11] - m[12]*m[3]*m[10];
        inv[9] = -m[0]*m[9]*m[15] + m[0]*m[11]*m[13] + m[8]*m[1]*m[15] - m[8]*m[3]*m[13] - m[12]*m[1]*m[11] + m[12]*m[3]*m[9];
        inv[13] = m[0]*m[9]*m[14] - m[0]*m[10]*m[13] - m[8]*m[1]*m[14] + m[8]*m[2]*m[13] + m[12]*m[1]*m[10] - m[12]*m[2]*m[9];
        inv[2] = m[1]*m[6]*m[15] - m[1]*m[7]*m[14] - m[5]*m[2]*m[15] + m[5]*m[3]*m[14] + m[13]*m[2]*m[7] - m[13]*m[3]*m[6];
        inv[6] = -m[0]*m[6]*m[15] + m[0]*m[7]*m[14] + m[4]*m[2]*m[15] - m[4]*m[3]*m[14] - m[12]*m[2]*m[7] + m[12]*m[3]*m[6];
        inv[10] = m[0]*m[5]*m[15] - m[0]*m[7]*m[13] - m[4]*m[1]*m[15] + m[4]*m[3]*m[13] + m[12]*m[1]*m[7] - m[12]*m[3]*m[5];
        inv[14] = -m[0]*m[5]*m[14] + m[0]*m[6]*m[13] + m[4]*m[1]*m[14] - m[4]*m[2]*m[13] - m[12]*m[1]*m[6] + m[12]*m[2]*m[5];
        inv[3] = -m[1]*m[6]*m[11] + m[1]*m[7]*m[10] + m[5]*m[2]*m[11] - m[5]*m[3]*m[10] - m[9]*m[2]*m[7] + m[9]*m[3]*m[6];
        inv[7] = m[0]*m[6]*m[11] - m[0]*m[7]*m[10] - m[4]*m[2]*m[11] + m[4]*m[3]*m[10] + m[8]*m[2]*m[7] - m[8]*m[3]*m[6];
        inv[11] = -m[0]*m[5]*m[11] + m[0]*m[7]*m[9] + m[4]*m[1]*m[11] - m[4]*m[3]*m[9] - m[8]*m[1]*m[7] + m[8]*m[3]*m[5];
        inv[15] = m[0]*m[5]*m[10] - m[0]*m[6]*m[9] - m[4]*m[1]*m[10] + m[4]*m[2]*m[9] + m[8]*m[1]*m[6] - m[8]*m[2]*m[5];
        var det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
        if (det === 0 || det !== det) return null;
        for (var i = 0; i < 16; i++) inv[i] /= det;
        return inv;
    }

    // ---- the string constructor ---------------------------------------
    function syntax(text) {
        return domError('SyntaxError', "Failed to construct 'DOMMatrix': Failed to parse '" + text + "'.");
    }
    function lengthPx(token, text) {
        var m = /^(-?[\d.]+(?:e[+-]?\d+)?)(px)?$/i.exec(token);
        if (!m || (!m[2] && NumberCtor(m[1]) !== 0)) throw syntax(text);
        return NumberCtor(m[1]);
    }
    function angleDeg(token, text) {
        var m = /^(-?[\d.]+(?:e[+-]?\d+)?)(deg|rad|grad|turn)?$/i.exec(token);
        if (!m || (!m[2] && NumberCtor(m[1]) !== 0)) throw syntax(text);
        var n = NumberCtor(m[1]), unit = (m[2] || 'deg').toLowerCase();
        if (unit === 'rad') return n * 180 / mathPI;
        if (unit === 'grad') return n * 0.9;
        if (unit === 'turn') return n * 360;
        return n;
    }
    function num(token, text) {
        var n = NumberCtor(token);
        if (token === '' || n !== n) throw syntax(text);
        return n;
    }
    // Returns { m, is2D }.
    function parseTransformList(text) {
        var s = StringCtor(text).trim();
        if (s === '' || s.toLowerCase() === 'none') return { m: copy(IDENTITY), is2D: true };
        var re = /\s*([a-zA-Z0-9]+)\(([^)]*)\)\s*/g, at = 0, found, m = copy(IDENTITY), is2D = true;
        while ((found = re.exec(s)) !== null) {
            if (found.index !== at) throw syntax(text);
            at = re.lastIndex;
            var name = found[1].toLowerCase();
            var args = found[2].split(/\s*,\s*|\s+/).filter(function (a) { return a !== ''; });
            var n;
            switch (name) {
            case 'matrix':
                if (args.length !== 6) throw syntax(text);
                n = from2d(num(args[0], text), num(args[1], text), num(args[2], text),
                           num(args[3], text), num(args[4], text), num(args[5], text));
                break;
            case 'matrix3d':
                if (args.length !== 16) throw syntax(text);
                n = args.map(function (a) { return num(a, text); });
                is2D = false;
                break;
            case 'translate':
                n = translation(lengthPx(args[0], text), args.length > 1 ? lengthPx(args[1], text) : 0, 0);
                break;
            case 'translatex': n = translation(lengthPx(args[0], text), 0, 0); break;
            case 'translatey': n = translation(0, lengthPx(args[0], text), 0); break;
            case 'translatez': n = translation(0, 0, lengthPx(args[0], text)); is2D = false; break;
            case 'translate3d':
                if (args.length !== 3) throw syntax(text);
                n = translation(lengthPx(args[0], text), lengthPx(args[1], text), lengthPx(args[2], text));
                is2D = false;
                break;
            case 'scale':
                n = scaling(num(args[0], text), args.length > 1 ? num(args[1], text) : num(args[0], text), 1);
                break;
            case 'scalex': n = scaling(num(args[0], text), 1, 1); break;
            case 'scaley': n = scaling(1, num(args[0], text), 1); break;
            case 'scale3d':
                if (args.length !== 3) throw syntax(text);
                n = scaling(num(args[0], text), num(args[1], text), num(args[2], text));
                is2D = false;
                break;
            case 'rotate': case 'rotatez': n = rotationZ(angleDeg(args[0], text)); break;
            case 'rotatex': n = rotationX(angleDeg(args[0], text)); is2D = false; break;
            case 'rotatey': n = rotationY(angleDeg(args[0], text)); is2D = false; break;
            case 'skew':
                n = skew(angleDeg(args[0], text), args.length > 1 ? angleDeg(args[1], text) : 0);
                break;
            case 'skewx': n = skew(angleDeg(args[0], text), 0); break;
            case 'skewy': n = skew(0, angleDeg(args[0], text)); break;
            default: throw syntax(text);
            }
            if (args.length === 0) throw syntax(text);
            m = mul(m, n);
        }
        if (at !== s.length) throw syntax(text);
        return { m: m, is2D: is2D };
    }

    // ---- DOMMatrixReadOnly / DOMMatrix --------------------------------
    function init(self, value) {
        var state;
        if (value === undefined) {
            state = { m: copy(IDENTITY), is2D: true };
        } else if (typeof value === 'string') {
            state = parseTransformList(value);
        } else if (isArray(value) || (value && typeof value.length === 'number' && typeof value !== 'function')) {
            var len = value.length, k;
            if (len === 6) {
                state = { m: from2d(+value[0], +value[1], +value[2], +value[3], +value[4], +value[5]), is2D: true };
            } else if (len === 16) {
                k = new Array(16);
                for (var i = 0; i < 16; i++) k[i] = +value[i];
                state = { m: k, is2D: false };
            } else {
                throw new TypeErrorCtor("Failed to construct 'DOMMatrix': The sequence must contain 6 elements for a 2D matrix or 16 elements for a 3D matrix.");
            }
        } else {
            throw new TypeErrorCtor("Failed to construct 'DOMMatrix': The provided value is not a string or a sequence.");
        }
        defineProperty(self, '_m', { value: state.m, writable: true });
        defineProperty(self, '_2d', { value: state.is2D, writable: true });
    }
    function fromState(ctor, m, is2D) {
        var out = create(ctor.prototype);
        defineProperty(out, '_m', { value: m, writable: true });
        defineProperty(out, '_2d', { value: is2D, writable: true });
        return out;
    }
    // A DOMMatrixInit dictionary (or another matrix) as state.
    function fromInit(other) {
        if (other === undefined || other === null) return { m: copy(IDENTITY), is2D: true };
        if (other._m) return { m: copy(other._m), is2D: other._2d };
        var m = copy(IDENTITY), keys = ['a', 'b', 'c', 'd', 'e', 'f'];
        for (var i = 0; i < keys.length; i++) {
            if (other[keys[i]] !== undefined) m[ALIASES[keys[i]]] = +other[keys[i]];
        }
        var is2D = true;
        for (var j = 0; j < 16; j++) {
            if (other[NAMES[j]] !== undefined) {
                m[j] = +other[NAMES[j]];
                if (j in THREE_D && m[j] !== THREE_D[j]) is2D = false;
            }
        }
        if (other.is2D === false) is2D = false;
        return { m: m, is2D: is2D };
    }

    function DOMMatrixReadOnly(value) {
        if (!(this instanceof DOMMatrixReadOnly)) {
            throw new TypeErrorCtor("Failed to construct 'DOMMatrixReadOnly': Please use the 'new' operator.");
        }
        init(this, value);
    }
    function DOMMatrix(value) {
        if (!(this instanceof DOMMatrix)) {
            throw new TypeErrorCtor("Failed to construct 'DOMMatrix': Please use the 'new' operator.");
        }
        init(this, value);
    }
    var roProto = DOMMatrixReadOnly.prototype;
    DOMMatrix.prototype = create(roProto);
    DOMMatrix.prototype.constructor = DOMMatrix;
    var mProto = DOMMatrix.prototype;

    function entryAccessor(index, writable) {
        var desc = {
            get: function () { return this._m[index]; },
            configurable: true, enumerable: true,
        };
        if (writable) {
            desc.set = function (v) {
                this._m[index] = +v;
                if (index in THREE_D && this._m[index] !== THREE_D[index]) this._2d = false;
            };
        }
        return desc;
    }
    for (var i = 0; i < 16; i++) {
        defineProperty(roProto, NAMES[i], entryAccessor(i, false));
        defineProperty(mProto, NAMES[i], entryAccessor(i, true));
    }
    for (var alias in ALIASES) {
        defineProperty(roProto, alias, entryAccessor(ALIASES[alias], false));
        defineProperty(mProto, alias, entryAccessor(ALIASES[alias], true));
    }
    defineProperty(roProto, 'is2D', {
        get: function () { return this._2d; }, configurable: true, enumerable: true,
    });
    defineProperty(roProto, 'isIdentity', {
        get: function () {
            for (var i = 0; i < 16; i++) if (this._m[i] !== IDENTITY[i]) return false;
            return true;
        },
        configurable: true, enumerable: true,
    });

    // The methods: the read-only ones return a new DOMMatrix; the
    // `…Self` ones (DOMMatrix only) change the receiver and return it.
    function product(self, other, otherIs2D) {
        return { m: mul(self._m, other), is2D: self._2d && otherIs2D };
    }
    var ops = {
        multiply: function (self, other) {
            var o = fromInit(other);
            return product(self, o.m, o.is2D);
        },
        preMultiply: function (self, other) {
            var o = fromInit(other);
            return { m: mul(o.m, self._m), is2D: self._2d && o.is2D };
        },
        translate: function (self, tx, ty, tz) {
            tz = tz === undefined ? 0 : +tz;
            return product(self, translation(+(tx || 0), +(ty || 0), tz), tz === 0);
        },
        scale: function (self, sx, sy, sz, ox, oy, oz) {
            sx = sx === undefined ? 1 : +sx;
            sy = sy === undefined ? sx : +sy;
            sz = sz === undefined ? 1 : +sz;
            ox = +(ox || 0); oy = +(oy || 0); oz = +(oz || 0);
            var m = mul(mul(translation(ox, oy, oz), scaling(sx, sy, sz)), translation(-ox, -oy, -oz));
            return product(self, m, sz === 1 && oz === 0);
        },
        scale3d: function (self, s, ox, oy, oz) {
            return ops.scale(self, s, s, s, ox, oy, oz);
        },
        rotate: function (self, rx, ry, rz) {
            rx = rx === undefined ? 0 : +rx;
            if (ry === undefined && rz === undefined) { rz = rx; rx = 0; ry = 0; }
            ry = +(ry || 0); rz = +(rz || 0);
            var m = mul(mul(rotationZ(rz), rotationY(ry)), rotationX(rx));
            return product(self, m, rx === 0 && ry === 0);
        },
        skewX: function (self, deg) { return product(self, skew(+(deg || 0), 0), true); },
        skewY: function (self, deg) { return product(self, skew(0, +(deg || 0)), true); },
        flipX: function (self) { return product(self, scaling(-1, 1, 1), true); },
        flipY: function (self) { return product(self, scaling(1, -1, 1), true); },
        inverse: function (self) {
            var inv = invert(self._m);
            if (inv === null) {
                var nan = new Array(16);
                for (var i = 0; i < 16; i++) nan[i] = NaN;
                return { m: nan, is2D: false };
            }
            return { m: inv, is2D: self._2d };
        },
    };
    function defineMethod(proto, name, fn) {
        defineProperty(proto, name, { value: fn, writable: true, configurable: true });
    }
    Object.keys(ops).forEach(function (name) {
        if (name === 'preMultiply') {
            defineMethod(mProto, 'preMultiplySelf', function (other) {
                var r = ops.preMultiply(this, other);
                this._m = r.m; this._2d = r.is2D;
                return this;
            });
            return;
        }
        var op = ops[name];
        defineMethod(roProto, name, function () {
            var args = [this];
            for (var i = 0; i < arguments.length; i++) args.push(arguments[i]);
            var r = op.apply(null, args);
            return fromState(DOMMatrix, r.m, r.is2D);
        });
        if (name === 'flipX' || name === 'flipY') return;
        defineMethod(mProto, name + 'Self', function () {
            var args = [this];
            for (var i = 0; i < arguments.length; i++) args.push(arguments[i]);
            var r = op.apply(null, args);
            this._m = r.m; this._2d = r.is2D;
            return this;
        });
    });
    // The spec name is `invertSelf`, not `inverseSelf`.
    defineMethod(mProto, 'invertSelf', mProto.inverseSelf);
    delete mProto.inverseSelf;
    defineMethod(mProto, 'setMatrixValue', function (text) {
        var r = parseTransformList(text);
        this._m = r.m; this._2d = r.is2D;
        return this;
    });
    defineMethod(roProto, 'transformPoint', function (point) {
        var p = point || {};
        var x = p.x === undefined ? 0 : +p.x, y = p.y === undefined ? 0 : +p.y;
        var z = p.z === undefined ? 0 : +p.z, w = p.w === undefined ? 1 : +p.w;
        var m = this._m;
        return new DOMPoint(
            m[0] * x + m[4] * y + m[8] * z + m[12] * w,
            m[1] * x + m[5] * y + m[9] * z + m[13] * w,
            m[2] * x + m[6] * y + m[10] * z + m[14] * w,
            m[3] * x + m[7] * y + m[11] * z + m[15] * w);
    });
    defineMethod(roProto, 'toFloat64Array', function () { return new Float64Array(this._m); });
    defineMethod(roProto, 'toFloat32Array', function () { return new Float32Array(this._m); });
    defineMethod(roProto, 'toJSON', function () {
        var out = {}, k;
        for (k in ALIASES) out[k] = this._m[ALIASES[k]];
        for (var i = 0; i < 16; i++) out[NAMES[i]] = this._m[i];
        out.is2D = this._2d;
        out.isIdentity = this.isIdentity;
        return out;
    });
    defineMethod(roProto, 'toString', function () {
        var m = this._m;
        if (this._2d) {
            return 'matrix(' + [m[0], m[1], m[4], m[5], m[12], m[13]].join(', ') + ')';
        }
        return 'matrix3d(' + m.join(', ') + ')';
    });
    function statics(ctor) {
        ctor.fromMatrix = function (other) {
            var r = fromInit(other);
            return fromState(ctor, r.m, r.is2D);
        };
        ctor.fromFloat32Array = ctor.fromFloat64Array = function (array) {
            return new ctor(array);
        };
    }
    statics(DOMMatrixReadOnly);
    statics(DOMMatrix);

    // ---- DOMPointReadOnly / DOMPoint ----------------------------------
    function DOMPointReadOnly(x, y, z, w) {
        defineProperty(this, '_p', {
            value: [x === undefined ? 0 : +x, y === undefined ? 0 : +y,
                    z === undefined ? 0 : +z, w === undefined ? 1 : +w],
            writable: true,
        });
    }
    function DOMPoint(x, y, z, w) { DOMPointReadOnly.call(this, x, y, z, w); }
    DOMPoint.prototype = create(DOMPointReadOnly.prototype);
    DOMPoint.prototype.constructor = DOMPoint;
    ['x', 'y', 'z', 'w'].forEach(function (key, index) {
        defineProperty(DOMPointReadOnly.prototype, key, {
            get: function () { return this._p[index]; }, configurable: true, enumerable: true,
        });
        defineProperty(DOMPoint.prototype, key, {
            get: function () { return this._p[index]; },
            set: function (v) { this._p[index] = +v; },
            configurable: true, enumerable: true,
        });
    });
    defineMethod(DOMPointReadOnly.prototype, 'matrixTransform', function (matrix) {
        return DOMMatrixReadOnly.fromMatrix(matrix).transformPoint(this);
    });
    defineMethod(DOMPointReadOnly.prototype, 'toJSON', function () {
        return { x: this._p[0], y: this._p[1], z: this._p[2], w: this._p[3] };
    });
    DOMPointReadOnly.fromPoint = function (p) {
        p = p || {};
        return new DOMPointReadOnly(p.x, p.y, p.z, p.w);
    };
    DOMPoint.fromPoint = function (p) {
        p = p || {};
        return new DOMPoint(p.x, p.y, p.z, p.w);
    };

    function install(name, value) {
        if (typeof g[name] === 'function') return;
        defineProperty(g, name, { value: value, writable: true, configurable: true });
    }
    install('DOMMatrixReadOnly', DOMMatrixReadOnly);
    install('DOMMatrix', DOMMatrix);
    // Chrome keeps the old WebKit name as an alias.
    install('WebKitCSSMatrix', DOMMatrix);
    install('DOMPointReadOnly', DOMPointReadOnly);
    install('DOMPoint', DOMPoint);
})();
