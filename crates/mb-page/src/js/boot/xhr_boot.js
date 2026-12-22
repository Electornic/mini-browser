
(function () {
    // Request bodies (round 7 2c): the extractor fetch shares (`fetch_boot.js`).
    var bodySlot = globalThis.__mb_body_slot;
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
            responseText: '',
            response: '',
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
                    var err = new Error(
                        "InvalidStateError: Failed to set 'withCredentials' on 'XMLHttpRequest': "
                        + 'the value may only be set if the object\'s state is UNSENT or OPENED.'
                    );
                    err.name = 'InvalidStateError';
                    throw err;
                }
                credentials = !!v;
            },
            configurable: true, enumerable: true,
        });

        function fireEvent(type) {
            var event = { type: type, target: self, currentTarget: self };
            // Property-style first (matches browser order), then the
            // addEventListener registrations.
            var prop = 'on' + type;
            if (typeof self[prop] === 'function') {
                try { self[prop].call(self, event); } catch (e) { /* swallow */ }
            }
            var arr = listeners[type];
            if (!arr) return;
            var snapshot = arr.slice();
            for (var i = 0; i < snapshot.length; i++) {
                try { snapshot[i].call(self, event); } catch (e) { /* swallow */ }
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
                self.responseText = '';
                self.response = '';
                self.responseURL = '';
                responseHeaders = [];
                setStateAndFire(DONE);
                fireEvent('error');
                return;
            }
            self.status = status;
            self.statusText = statusText;
            self.responseText = responseText;
            self.response = responseText;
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

        self.getResponseHeader = function (name) {
            var needle = String(name).toLowerCase();
            for (var i = 0; i < responseHeaders.length; i += 2) {
                if (responseHeaders[i].toLowerCase() === needle) {
                    return responseHeaders[i + 1];
                }
            }
            return null;
        };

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
