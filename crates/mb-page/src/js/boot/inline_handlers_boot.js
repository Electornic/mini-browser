
(function (ids, events, bodies, onWindow) {
    for (var i = 0; i < ids.length; i++) {
        var fn;
        try { fn = new Function('event', bodies[i]); }
        catch (err) { console.error('inline ' + events[i] + ' handler: ' + err); continue; }
        if (onWindow[i]) {
            // `<body onload>` etc.: the window's handler slot
            // (event_boot.js `defineHandler`), so `this` is the window and
            // a later `window.onload = f` replaces it.
            globalThis.__mb_window_handler_set(events[i], fn);
            continue;
        }
        (function (id, type, handler) {
            globalThis.__mb_listener_add(id, type, function (event) {
                var result = handler.call(this, event);
                if (result === false && event && event.preventDefault) event.preventDefault();
            });
        })(ids[i], events[i], fn);
    }
})
