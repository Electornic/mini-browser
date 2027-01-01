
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
        globalThis.__mb_element_handler_set(ids[i], events[i], fn);
    }
})
