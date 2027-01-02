
(function () {
    var join = function (args) {
        var parts = [];
        for (var i = 0; i < args.length; i++) parts.push(shown(args[i]));
        return parts.join(' ');
    };
    // Some things can't be made a string (`Object.create(null)`), and a log
    // line never throws.
    var StringCtor = String, tagOf = Object.prototype.toString;
    function shown(value) {
        try { return StringCtor(value); } catch (e) {}
        try { return Reflect.apply(tagOf, value, []); } catch (e) { return '[object]'; }
    }
    // (`console_timers_boot.js` takes it.)
    globalThis.__mb_shown = shown;
    var sinks = {
        log: globalThis.__mb_console_log,
        warn: globalThis.__mb_console_warn,
        error: globalThis.__mb_console_error,
    };
    var reportNative = globalThis.__mb_report_error_native;
    var make = function (sink) {
        return function () { sink(join(arguments)); };
    };
    var log = make(sinks.log);
    // The rest of the console surface (round 5 2a — daum's ad SDKs call
    // `console.debug`): everything is a log line in the same format,
    // `debug` included; a failed `assert` is an error line, as in Chrome.
    // `group` prints its label (no indentation), `count` keeps its tally
    // per label. The `time*` family needs the engine clock and is added
    // after the timers (`register_console_timers`).
    var counts = new Map(), mapGet = Map.prototype.get, mapSet = Map.prototype.set;
    var apply = Reflect.apply, slice = Array.prototype.slice;
    function label(value) { return value === undefined ? 'default' : shown(value); }
    function group(name) {
        return function () { sinks.log(arguments.length ? join(arguments) : name); };
    }
    globalThis.console = {
        log: log,
        warn: make(sinks.warn),
        error: make(sinks.error),
        debug: log, info: log, trace: log, dir: log, dirxml: log, table: log,
        group: group('console.group'),
        groupCollapsed: group('console.groupCollapsed'),
        groupEnd: function () {},
        count: function (name) {
            var key = label(name), n = (apply(mapGet, counts, [key]) || 0) + 1;
            apply(mapSet, counts, [key, n]);
            sinks.log(key + ': ' + n);
        },
        countReset: function (name) { apply(mapSet, counts, [label(name), 0]); },
        assert: function (condition) {
            if (condition) return;
            var rest = apply(slice, arguments, [1]);
            sinks.error(rest.length ? 'Assertion failed: ' + join(rest) : 'Assertion failed');
        },
    };
    // Uncaught exceptions in listeners / timers: browsers keep going and
    // report them to the console, so do we (the agent sees them as
    // `console:` errors). Bound to the captured sink, so a page that
    // replaces `console` can't hide them. `err.stack` goes to Rust so the
    // line gets `at url:line:col` like a top-level script error. Every
    // read is guarded: `err` is whatever the page threw.
    Object.defineProperty(globalThis, '__mb_report_error', {
        value: function (where, err) {
            var message = 'exception', stack = '';
            message = shown(err);
            try { if (err && typeof err.stack === 'string') stack = err.stack; } catch (e) {}
            reportNative('' + where, message, stack);
        },
        enumerable: false,
    });
    delete globalThis.__mb_console_log;
    delete globalThis.__mb_console_warn;
    delete globalThis.__mb_console_error;
    delete globalThis.__mb_report_error_native;
    // Round 6 P2 (probe-only bookkeeping): a callback is registered with
    // `src()` — the script running then — and runs between `enter(src)`
    // and `leave()`, so its uncaught exception is attributed to that
    // script. Nothing the page can observe changes.
    var surveySrc = globalThis.__mb_survey_src;
    var surveyEnter = globalThis.__mb_survey_enter;
    var surveyLeave = globalThis.__mb_survey_leave;
    // A script that never ends is stopped (js/limits.rs) with an error that
    // skips every `finally`, the boot scripts' own too. What they keep beyond
    // one call is put right here before anything else runs. (The page never
    // sees `__mb_stops`: mod.rs takes it away after the last boot script.)
    var onStop = [], underway = [];
    var jobs = Promise.resolve(), then = Promise.prototype.then, apply = Reflect.apply;
    // (So that `then` makes its promise without asking the page's Promise.)
    Object.defineProperty(jobs, 'constructor', { value: undefined });
    function always(run, done) {
        underway[underway.length] = done;
        try {
            return run();
        } finally {
            underway.length--;
            done();
        }
    }
    Object.defineProperty(globalThis, '__mb_stops', {
        value: {
            onStop: function (putRight) { onStop[onStop.length] = putRight; },
            // `finally` for a call into the page's own code: `done` is called
            // after a stop too.
            always: always,
            // `visit` for each of `list`, which calls into the page's code:
            // the one that was stopped is over, the ones after it have their
            // turn in a job.
            each: function (list, visit) {
                var at = 0;
                function rest() {
                    always(function () {
                        while (at < list.length) visit(list[at++]);
                        at = -1;
                    }, function () {
                        if (at >= 0 && at < list.length) apply(then, jobs, [rest]);
                    });
                }
                rest();
            },
        },
        enumerable: false, configurable: true,
    });
    Object.defineProperty(globalThis, '__mb_after_stop', {
        value: function () {
            while (underway.length > 0) {
                var done = underway[underway.length - 1];
                underway.length--;
                try { done(); } catch (e) {}
            }
            for (var i = 0; i < onStop.length; i++) {
                try { onStop[i](); } catch (e) {}
            }
        },
        enumerable: false,
    });
    Object.defineProperty(globalThis, '__mb_survey', {
        value: Object.freeze({
            src: function () { return surveySrc(); },
            enter: function (src) { surveyEnter(typeof src === 'string' ? src : ''); },
            leave: function () { surveyLeave(); },
        }),
        enumerable: false,
    });
    delete globalThis.__mb_survey_src;
    delete globalThis.__mb_survey_enter;
    delete globalThis.__mb_survey_leave;
})();
