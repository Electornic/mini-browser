
(function () {
    // Bound once (compat round 3 K3/K4): a page can't swap the source.
    var randomBytes = globalThis.__mb_random_bytes;
    delete globalThis.__mb_random_bytes;
    var isView = ArrayBuffer.isView;
    var Uint8ArrayCtor = Uint8Array;
    var ErrorCtor = Error, TypeErrorCtor = TypeError;
    var integerArrays = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array,
                         Int32Array, Uint32Array];
    if (typeof BigInt64Array === 'function') integerArrays.push(BigInt64Array, BigUint64Array);
    var hex = '0123456789abcdef';

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function osBytes(n) {
        var bytes = randomBytes(n);
        if (bytes == null || bytes.length !== n) {
            throw domError('OperationError', 'the operating system random source failed');
        }
        return bytes;
    }

    function getRandomValues(array) {
        var ok = false;
        if (isView(array)) {
            for (var i = 0; i < integerArrays.length; i++) {
                if (array instanceof integerArrays[i]) { ok = true; break; }
            }
        }
        if (!ok) {
            throw domError('TypeMismatchError',
                "Failed to execute 'getRandomValues' on 'Crypto': The provided ArrayBufferView is not an integer array type.");
        }
        if (array.byteLength > 65536) {
            throw domError('QuotaExceededError',
                "Failed to execute 'getRandomValues' on 'Crypto': The ArrayBufferView's byte length (" +
                array.byteLength + ") exceeds the number of bytes of entropy available via this API (65536).");
        }
        var src = osBytes(array.byteLength);
        var bytes = new Uint8ArrayCtor(array.buffer, array.byteOffset, array.byteLength);
        for (var b = 0; b < bytes.length; b++) bytes[b] = src[b];
        return array;
    }

    function randomUUID() {
        var b = osBytes(16);
        b[6] = (b[6] & 0x0f) | 0x40;  // version 4
        b[8] = (b[8] & 0x3f) | 0x80;  // variant 10
        var out = '';
        for (var j = 0; j < 16; j++) {
            if (j === 4 || j === 6 || j === 8 || j === 10) out += '-';
            out += hex.charAt(b[j] >> 4) + hex.charAt(b[j] & 15);
        }
        return out;
    }

    function Crypto() { throw new TypeErrorCtor('Illegal constructor'); }
    var crypto = Object.create(Crypto.prototype);
    Crypto.prototype.getRandomValues = getRandomValues;
    Crypto.prototype.randomUUID = randomUUID;
    if (typeof globalThis.crypto === 'undefined') {
        globalThis.Crypto = Crypto;
        Object.defineProperty(globalThis, 'crypto', {
            value: crypto, configurable: true, enumerable: true, writable: false,
        });
    }
})();
