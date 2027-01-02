
(function () {
    // Pending timer queue + raf queue + cancellation set.
    // Plain JS arrays / object — every operation runs synchronously inside
    // a single Rust drain, so there's no concurrency to worry about.
    var queue = [];
    var rafQueue = [];
    var nextId = 0;
    var nextRafId = 0;
    var cancelled = Object.create(null);
    // The due ones whose turn is still to come. A script that was stopped
    // for never ending (js/limits.rs) ends the loops below with it; the
    // others fire the next time.
    var dueNow = [], dueAt = 0, rafNow = [], rafAt = 0;
    // Round 6 P2: each entry keeps the script that registered it (`src`)
    // and runs under it — the probe's error attribution only.
    var survey = globalThis.__mb_survey;
    var apply = Reflect.apply, slice = Array.prototype.slice, sort = Array.prototype.sort;
    function sooner(a, b) { return a.deadline - b.deadline; }

    // Push the current pending count out to Rust so `has_pending_work()`
    // (and through it `wants_continuous_redraw`) can decide whether the
    // shell needs to keep redrawing. Called at every mutation point that
    // changes `queue.length + rafQueue.length`. Cancellations don't
    // change the live count — the entry sits in the queue until the
    // next `__mb_run_timers` filter pass — so they piggyback on that
    // drain's sync instead of syncing here.
    function syncPending() {
        globalThis.__mb_set_pending(queue.length + rafQueue.length, rafQueue.length);
    }

    // (A browser counts in whole milliseconds.)
    function wait(ms) {
        ms = +ms;
        return ms > 0 ? ms - (ms % 1 || 0) : 0;
    }

    globalThis.setTimeout = function (cb, ms) {
        var id = ++nextId;
        if (typeof cb !== 'function') { cancelled[id] = true; return id; }
        var delay = wait(ms);
        queue.push({
            id: id, cb: cb, args: apply(slice, arguments, [2]), delay: delay, repeat: false,
            deadline: globalThis.__mb_clock_now() + delay, src: survey.src(),
        });
        syncPending();
        return id;
    };

    globalThis.setInterval = function (cb, ms) {
        var id = ++nextId;
        if (typeof cb !== 'function') { cancelled[id] = true; return id; }
        var delay = wait(ms);
        queue.push({
            id: id, cb: cb, args: apply(slice, arguments, [2]), delay: delay, repeat: true,
            deadline: globalThis.__mb_clock_now() + delay, src: survey.src(),
        });
        syncPending();
        return id;
    };

    globalThis.clearTimeout = function (id) { cancelled[id] = true; };
    globalThis.clearInterval = function (id) { cancelled[id] = true; };

    globalThis.requestAnimationFrame = function (cb) {
        var id = ++nextRafId;
        if (typeof cb !== 'function') { cancelled['raf:' + id] = true; return id; }
        rafQueue.push({ id: id, cb: cb, src: survey.src() });
        syncPending();
        return id;
    };
    globalThis.cancelAnimationFrame = function (id) { cancelled['raf:' + id] = true; };

    // Fire every timer whose deadline has passed against the engine
    // clock, then loop so handlers that re-arm via setTimeout(0) still
    // get their slot in the same drain. Returns total fired so the Rust
    // drain knows whether to keep alternating with microtask drains.
    globalThis.__mb_run_timers = function () {
        var fired = 0;
        var iter = 0;
        while (iter < 1024) {
            iter++;
            var now = globalThis.__mb_clock_now();
            var due = [];
            var still = [];
            for (var i = 0; i < queue.length; i++) {
                var e = queue[i];
                if (cancelled[e.id]) continue;
                if (e.deadline <= now) due.push(e); else still.push(e);
            }
            queue = still;
            if (due.length === 0) break;
            // By when they were due; those of one time as they were set.
            dueNow = apply(sort, due, [sooner]);
            for (dueAt = 0; dueAt < dueNow.length;) {
                var entry = dueNow[dueAt++];
                if (cancelled[entry.id]) continue;
                fired++;
                survey.enter(entry.src);
                try { apply(entry.cb, globalThis, entry.args); } catch (err) { globalThis.__mb_report_error('timer callback', err); }
                finally { survey.leave(); }
                if (entry.repeat && !cancelled[entry.id]) {
                    queue.push({
                        id: entry.id, cb: entry.cb, args: entry.args, delay: entry.delay, repeat: true,
                        deadline: globalThis.__mb_clock_now() + entry.delay, src: entry.src,
                    });
                }
            }
            // (What the callbacks hold is not kept until the next ones.)
            dueNow = [];
        }
        syncPending();
        return fired;
    };

    // Earliest pending timer deadline on the engine clock, or -1 when no
    // timer is queued. Settle uses it to tell "a timer is about to fire"
    // apart from "a slow interval exists" (docs/concept.md "settle").
    globalThis.__mb_next_deadline = function () {
        var best = -1;
        for (var i = 0; i < queue.length; i++) {
            var e = queue[i];
            if (cancelled[e.id]) continue;
            if (best < 0 || e.deadline < best) best = e.deadline;
        }
        return best;
    };

    globalThis.__mb_run_raf = function (timestamp) {
        // Snapshot so a handler that re-schedules itself queues for the
        // *next* frame (browser-spec behaviour).
        rafNow = rafQueue;
        rafQueue = [];
        syncPending();
        for (rafAt = 0; rafAt < rafNow.length;) {
            var entry = rafNow[rafAt++];
            if (cancelled['raf:' + entry.id]) continue;
            survey.enter(entry.src);
            try { apply(entry.cb, globalThis, [timestamp]); } catch (err) { globalThis.__mb_report_error('animation frame callback', err); }
            finally { survey.leave(); }
        }
        rafNow = [];
        // A handler may have queued a new rAF or timer; resync after.
        syncPending();
    };

    // (An interval whose callback was stopped is over.)
    globalThis.__mb_stops.onStop(function () {
        function left(list, from, then) {
            var all = [];
            for (; from < list.length; from++) all[all.length] = list[from];
            for (var i = 0; i < then.length; i++) all[all.length] = then[i];
            return all;
        }
        queue = left(dueNow, dueAt, queue);
        rafQueue = left(rafNow, rafAt, rafQueue);
        dueNow = [];
        rafNow = [];
        syncPending();
    });

    // Patch `Date.now()` so it tracks the engine clock — tests using
    // FixedClock get deterministic `Date.now` reads, production runs see
    // wall-clock time. Other Date methods continue to use the host
    // implementation; only `now()` is engine-driven.
    Date.now = function () { return globalThis.__mb_clock_now(); };
})();
