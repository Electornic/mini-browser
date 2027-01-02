
(function () {
    // Request bodies (round 7 2c): the extractor fetch shares (`fetch_boot.js`).
    var bodySlot = globalThis.__mb_body_slot;
    var report = globalThis.__mb_report_error;
    var parseJson = JSON.parse;
    // (As they were before the page's scripts: one may put its own in place.)
    var apply = Reflect.apply, parser = new DOMParser();
    var parseFromString = DOMParser.prototype.parseFromString;
    var toLowerCase = String.prototype.toLowerCase, trim = String.prototype.trim;
    var indexOf = String.prototype.indexOf, substring = String.prototype.substring;
    var exec = RegExp.prototype.exec, XML_TYPE = /^$|^(text|application)\/xml$|^[^/]+\/[^/]+\+xml$/;
    var TYPES = { '': 1, text: 1, json: 1, arraybuffer: 1, blob: 1, document: 1 };
    function invalidState(message) {
        var err = new Error('InvalidStateError: ' + message);
        err.name = 'InvalidStateError';
        return err;
    }
    // What came as a document, if its type is one's (no type is XML's).
    function asDocument(text, type) {
        var end = apply(indexOf, type, [';']);
        if (end >= 0) type = apply(substring, type, [0, end]);
        type = apply(toLowerCase, apply(trim, type, []), []);
        if (type === 'text/html') return apply(parseFromString, parser, [text, type]);
        if (apply(exec, XML_TYPE, [type]) === null) return null;
        var made = apply(parseFromString, parser, [text, 'text/xml']);
        return made.documentElement ? made : null;
    }
    var UNSENT = 0;
    var OPENED = 1;
    var HEADERS_RECEIVED = 2;
    var LOADING = 3;
    var DONE = 4;

    function XMLHttpRequest() {
        var self = {
            readyState: UNSENT,
            status: 0,
            statusText: '',
            responseURL: '',
            UNSENT: UNSENT,
            OPENED: OPENED,
            HEADERS_RECEIVED: HEADERS_RECEIVED,
            LOADING: LOADING,
            DONE: DONE,
        };
        var requestMethod = '';
        var requestUrl = null;
        // `open(method, url, false)` asks for a synchronous request; the
        // default is asynchronous (round 7 4c — `requests.rs`).
        var requestSync = false;
        // The asynchronous request out now: `abort()` drops its answer.
        var sending = null;
        var requestHeaders = [];
        var responseHeaders = [];
        var listeners = Object.create(null);
        // `withCredentials` (10차 루리웹): jQuery decides it can send to
        // another domain by `"withCredentials" in xhr`, else its ajax
        // fails "No Transport". The flag is kept and checked as XHR says
        // (settable only before `send()`), but it changes nothing on the
        // wire: the engine sends no cookies or HTTP auth with any request
        // (docs/compat-survey10.md).
        var credentials = false;
        Object.defineProperty(self, 'withCredentials', {
            get: function () { return credentials; },
            set: function (v) {
                if ((self.readyState !== UNSENT && self.readyState !== OPENED) || sending) {
                    throw invalidState(
                        "Failed to set 'withCredentials' on 'XMLHttpRequest': "
                        + 'the value may only be set if the object\'s state is UNSENT or OPENED.'
                    );
                }
                credentials = !!v;
            },
            configurable: true, enumerable: true,
        });

        // What came: its text, its bytes (one char per byte) when they are
        // not the text's, and what `response` made of it for `responseType`.
        var responseType = '', text = '', bytes = null, made;
        function came(itsText, itsBytes) {
            text = itsText;
            bytes = itsBytes;
            made = undefined;
        }
        function typed() {
            if (self.readyState !== DONE || self.status === 0) return null;
            if (made !== undefined) return made;
            if (responseType === 'json') {
                try { made = parseJson(text); } catch (e) { made = null; }
            } else if (responseType === 'arraybuffer') {
                made = bodySlot.bytes(text, bytes).buffer;
            } else if (responseType === 'blob') {
                made = bodySlot.blob(bodySlot.bytes(text, bytes), headerOf('content-type') || '');
            } else {
                made = asDocument(text, headerOf('content-type') || '');
            }
            return made;
        }
        function accessor(name, get, set) {
            Object.defineProperty(self, name, { get: get, set: set, configurable: true, enumerable: true });
        }
        accessor('responseType', function () { return responseType; }, function (v) {
            v = String(v);
            if (TYPES[v] !== 1) return;
            if (self.readyState === LOADING || self.readyState === DONE) {
                throw invalidState("Failed to set 'responseType' on 'XMLHttpRequest': "
                    + 'The response type cannot be set if the object\'s state is LOADING or DONE.');
            }
            responseType = v;
        });
        accessor('responseText', function () {
            if (responseType !== '' && responseType !== 'text') {
                throw invalidState("Failed to read the 'responseText' property from 'XMLHttpRequest': "
                    + "The value is only accessible if the object's 'responseType' is '' or 'text' (was '"
                    + responseType + "').");
            }
            return text;
        });
        accessor('response', function () {
            return responseType === '' || responseType === 'text' ? text : typed();
        });

        function fireEvent(type) {
            var event = { type: type, target: self, currentTarget: self };
            // Property-style first (matches browser order), then the
            // addEventListener registrations.
            var prop = 'on' + type;
            if (typeof self[prop] === 'function') {
                try { apply(self[prop], self, [event]); } catch (e) { report('XMLHttpRequest ' + type, e); }
            }
            var arr = listeners[type];
            if (!arr) return;
            var snapshot = arr.slice();
            for (var i = 0; i < snapshot.length; i++) {
                try { apply(snapshot[i], self, [event]); } catch (e) { report('XMLHttpRequest ' + type, e); }
            }
        }

        function setStateAndFire(s) {
            self.readyState = s;
            fireEvent('readystatechange');
        }

        self.open = function (method, url, async) {
            if (sending) sending.dropped = true;
            sending = null;
            requestMethod = String(method).toUpperCase();
            requestUrl = String(url);
            requestSync = arguments.length > 2 && !async;
            // open() resets request-side fields per spec — repeat
            // calls on the same instance are legal, with later open()
            // winning.
            requestHeaders = [];
            came('', null);
            self.readyState = OPENED;
        };

        self.setRequestHeader = function (name, value) {
            if (self.readyState !== OPENED) {
                throw new TypeError(
                    'XMLHttpRequest.setRequestHeader: state must be OPENED'
                );
            }
            requestHeaders.push(String(name));
            requestHeaders.push(String(value));
        };

        self.send = function (body) {
            if (self.readyState !== OPENED) {
                throw new TypeError('XMLHttpRequest.send: state must be OPENED');
            }
            if (requestUrl == null) {
                throw new TypeError('XMLHttpRequest.send: open() not called');
            }
            var bodyStr = '', binary = false;
            if (body != null) {
                var e = bodySlot.extract(body);
                bodyStr = e[0]; binary = e[1];
                // The body's own type unless the page set one (XHR send()).
                var has = false;
                for (var i = 0; i < requestHeaders.length; i += 2) {
                    if (requestHeaders[i].toLowerCase() === 'content-type') has = true;
                }
                if (e[2] !== null && !has) {
                    requestHeaders.push('Content-Type');
                    requestHeaders.push(e[2]);
                }
            }
            // Hook throws on URL parse failure; let it propagate so the
            // caller sees the same TypeError shape boa surfaced. A
            // network-error response comes back as the (false,0,...)
            // sentinel below.
            if (requestSync) {
                finish(globalThis.__mb_xhr_send_sync(
                    requestMethod, requestUrl, requestHeaders, bodyStr, binary
                ));
                return;
            }
            if (sending) throw new TypeError('XMLHttpRequest.send: already sent');
            var request = { dropped: false };
            globalThis.__mb_net_request('xhr', requestUrl, requestMethod, requestHeaders,
                bodyStr, binary, function (t) {
                    if (request.dropped) return;
                    sending = null;
                    finish(t);
                });
            sending = request;
        };

        function finish(t) {
            var ok = t[0];
            var status = t[1];
            var statusText = t[2];
            var responseURL = t[3];
            var responseText = t[4];
            var headers = t[5] || [];
            // Sentinel: status=0 AND empty final URL ⇒ network error
            // before any headers were received.
            if (status === 0 && responseURL === '') {
                self.status = 0;
                self.statusText = '';
                came('', null);
                self.responseURL = '';
                responseHeaders = [];
                setStateAndFire(DONE);
                fireEvent('error');
                return;
            }
            self.status = status;
            self.statusText = statusText;
            came(responseText, t[6] === undefined ? null : t[6]);
            self.responseURL = responseURL;
            responseHeaders = headers;
            setStateAndFire(HEADERS_RECEIVED);
            setStateAndFire(LOADING);
            setStateAndFire(DONE);
            fireEvent('load');
        }

        // An asynchronous request still out (round 7 4c): its answer is
        // dropped, `readystatechange` (DONE) and `abort` fire, and the
        // object is UNSENT again (XHR "abort()").
        self.abort = function () {
            if (!sending) return;
            sending.dropped = true;
            sending = null;
            setStateAndFire(DONE);
            fireEvent('abort');
            self.readyState = UNSENT;
        };

        function headerOf(name) {
            var needle = apply(toLowerCase, name, []);
            for (var i = 0; i < responseHeaders.length; i += 2) {
                if (apply(toLowerCase, responseHeaders[i], []) === needle) {
                    return responseHeaders[i + 1];
                }
            }
            return null;
        }
        self.getResponseHeader = function (name) { return headerOf(String(name)); };

        self.getAllResponseHeaders = function () {
            var buf = '';
            for (var i = 0; i < responseHeaders.length; i += 2) {
                buf += responseHeaders[i] + ': ' + responseHeaders[i + 1] + '\r\n';
            }
            return buf;
        };

        self.addEventListener = function (type, fn) {
            if (typeof fn !== 'function') return;
            var arr = listeners[type] || (listeners[type] = []);
            if (arr.indexOf(fn) === -1) arr.push(fn);
        };
        self.removeEventListener = function (type, fn) {
            if (typeof fn !== 'function') return;
            var arr = listeners[type];
            if (!arr) return;
            var idx = arr.indexOf(fn);
            if (idx >= 0) arr.splice(idx, 1);
        };

        return self;
    }

    XMLHttpRequest.UNSENT = UNSENT;
    XMLHttpRequest.OPENED = OPENED;
    XMLHttpRequest.HEADERS_RECEIVED = HEADERS_RECEIVED;
    XMLHttpRequest.LOADING = LOADING;
    XMLHttpRequest.DONE = DONE;
    globalThis.XMLHttpRequest = XMLHttpRequest;
})();
