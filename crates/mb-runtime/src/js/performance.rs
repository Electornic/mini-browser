// Compat round 5 step 2a — `performance` (docs/compat-round5.md "2단계"):
// google's timer callbacks call `window.performance.mark`. Times are on
// the engine clock (`__mb_clock_now` — the agent's virtual clock when it
// runs one), relative to the runtime's start, in whole milliseconds.
//
// The entry buffer is capped (round 5 robustness rule): past 10,000
// marks + measures the oldest go, with one console line per document.

use rquickjs::{Ctx, Result};

/// Must run after the timers (`__mb_clock_now`) are installed.
pub(super) fn register_performance(ctx: &Ctx<'_>) -> Result<()> {
    ctx.eval::<(), _>(PERFORMANCE_BOOT)
}

const PERFORMANCE_BOOT: &str = r#"
(function () {
    var MAX_ENTRIES = 10000;
    var now = globalThis.__mb_clock_now;
    var apply = Reflect.apply;
    var defineProperty = Object.defineProperty;
    var StringCtor = String;
    var NumberCtor = Number;
    var ErrorCtor = Error;
    var TypeErrorCtor = TypeError;
    var isFinite = globalThis.isFinite;
    var push = Array.prototype.push;
    var splice = Array.prototype.splice;
    var sort = Array.prototype.sort;
    var warn = console.warn;
    var origin = now();

    function domError(name, message) {
        var err = new ErrorCtor(name + ': ' + message);
        err.name = name;
        return err;
    }
    function elapsed() { return now() - origin; }

    // Insertion order; `head` skips the dropped oldest entries so the cap
    // costs no shifting per push (compacted once half is dead).
    var entries = [], head = 0, warned = false;
    function record(entry) {
        apply(push, entries, [entry]);
        if (entries.length - head > MAX_ENTRIES) {
            head++;
            if (!warned) {
                warned = true;
                warn('performance: more than ' + MAX_ENTRIES + ' entries — dropping the oldest');
            }
            if (head > MAX_ENTRIES) {
                apply(splice, entries, [0, head]);
                head = 0;
            }
        }
        return entry;
    }
    function live(filter) {
        var out = [];
        for (var i = head; i < entries.length; i++) {
            if (filter(entries[i])) apply(push, out, [entries[i]]);
        }
        // Chronological by start time; stable, so ties keep insertion order.
        apply(sort, out, [function (a, b) { return a.startTime - b.startTime; }]);
        return out;
    }
    function clear(type, name) {
        var kept = [];
        for (var i = head; i < entries.length; i++) {
            var e = entries[i];
            if (e.entryType !== type || (name !== undefined && e.name !== name)) apply(push, kept, [e]);
        }
        entries = kept;
        head = 0;
    }

    function PerformanceEntry() { throw new TypeErrorCtor('Illegal constructor'); }
    var entryProto = PerformanceEntry.prototype;
    entryProto.toJSON = function () {
        return { name: this.name, entryType: this.entryType, startTime: this.startTime,
                 duration: this.duration, detail: this.detail };
    };
    function makeEntry(type, name, startTime, duration, detail) {
        var e = Object.create(entryProto);
        e.name = name; e.entryType = type; e.startTime = startTime;
        e.duration = duration; e.detail = detail === undefined ? null : detail;
        return e;
    }
    function time(value, what) {
        var n = NumberCtor(value);
        if (!isFinite(n) || n < 0) throw new TypeErrorCtor(what + ' must be a non-negative number');
        return n;
    }
    // The legacy `PerformanceTiming` names also name points (User Timing:
    // hani's Next app measures from `'navigationStart'`). There are no
    // real load timings, so every one of them is the time origin, 0
    // (an approximation — the spec gives the timing's offset).
    var TIMING_NAMES = ['navigationStart', 'unloadEventStart', 'unloadEventEnd', 'redirectStart',
        'redirectEnd', 'fetchStart', 'domainLookupStart', 'domainLookupEnd', 'connectStart',
        'connectEnd', 'secureConnectionStart', 'requestStart', 'responseStart', 'responseEnd',
        'domLoading', 'domInteractive', 'domContentLoadedEventStart', 'domContentLoadedEventEnd',
        'domComplete', 'loadEventStart', 'loadEventEnd'];
    var indexOf = Array.prototype.indexOf;
    // A mark name's latest start time, or a timestamp.
    function point(value) {
        if (typeof value === 'number') return time(value, 'timestamp');
        var name = StringCtor(value);
        for (var i = entries.length - 1; i >= head; i--) {
            if (entries[i].entryType === 'mark' && entries[i].name === name) return entries[i].startTime;
        }
        if (apply(indexOf, TIMING_NAMES, [name]) !== -1) return 0;
        throw domError('SyntaxError', "Failed to execute 'measure' on 'Performance': The mark '" + name + "' does not exist.");
    }

    var perf = {
        now: function () { return elapsed(); },
        mark: function (name, options) {
            if (arguments.length < 1) throw new TypeErrorCtor("Failed to execute 'mark' on 'Performance': 1 argument required.");
            var start = options && options.startTime !== undefined ? time(options.startTime, 'startTime') : elapsed();
            return record(makeEntry('mark', StringCtor(name), start, 0, options ? options.detail : undefined));
        },
        measure: function (name, startOrOptions, endMark) {
            if (arguments.length < 1) throw new TypeErrorCtor("Failed to execute 'measure' on 'Performance': 1 argument required.");
            var start = 0, end, detail;
            if (startOrOptions !== null && typeof startOrOptions === 'object') {
                var o = startOrOptions;
                end = o.end !== undefined ? point(o.end) : undefined;
                if (o.start !== undefined) start = point(o.start);
                if (o.duration !== undefined) {
                    var d = time(o.duration, 'duration');
                    if (o.start !== undefined) end = start + d; else start = (end === undefined ? elapsed() : end) - d;
                }
                detail = o.detail;
            } else if (startOrOptions !== undefined) {
                start = point(startOrOptions);
            }
            if (endMark !== undefined) end = point(endMark);
            if (end === undefined) end = elapsed();
            return record(makeEntry('measure', StringCtor(name), start, end - start, detail));
        },
        getEntries: function () { return live(function () { return true; }); },
        getEntriesByType: function (type) {
            type = StringCtor(type);
            return live(function (e) { return e.entryType === type; });
        },
        getEntriesByName: function (name, type) {
            name = StringCtor(name);
            var t = type === undefined ? undefined : StringCtor(type);
            return live(function (e) { return e.name === name && (t === undefined || e.entryType === t); });
        },
        clearMarks: function (name) { clear('mark', name === undefined ? undefined : StringCtor(name)); },
        clearMeasures: function (name) { clear('measure', name === undefined ? undefined : StringCtor(name)); },
        toJSON: function () { return { timeOrigin: origin }; },
    };
    defineProperty(perf, 'timeOrigin', { value: origin, enumerable: true });
    defineProperty(globalThis, 'performance', { value: perf, writable: true, configurable: true, enumerable: true });
})();
"#;
