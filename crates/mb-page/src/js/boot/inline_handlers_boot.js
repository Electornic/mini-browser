
(function (ids, events, bodies) {
    for (var i = 0; i < ids.length; i++) {
        var fn;
        try { fn = new Function('event', bodies[i]); }
        catch (err) { console.error('inline ' + events[i] + ' handler: ' + err); continue; }
        (function (id, type, handler) {
            globalThis.__mb_listener_add(id, type, function (event) {
                var result = handler.call(this, event);
                if (result === false && event && event.preventDefault) event.preventDefault();
            });
        })(ids[i], events[i], fn);
    }
})
