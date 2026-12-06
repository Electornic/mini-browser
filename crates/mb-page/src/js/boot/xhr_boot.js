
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
        var requestHeaders = [];
        var responseHeaders = [];
        var listeners = Object.create(null);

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

        self.open = function (method, url) {
            requestMethod = String(method).toUpperCase();
            requestUrl = String(url);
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
            var t = globalThis.__mb_xhr_send_sync(
                requestMethod, requestUrl, requestHeaders, bodyStr, binary
            );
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
        };

        // No-op: send() is synchronous, so by the time JS could call
        // abort the request has already returned. Real browsers fire
        // an `abort` event here — keeping the call shape compatible
        // without paying for the never-hit branch.
        self.abort = function () {};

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
