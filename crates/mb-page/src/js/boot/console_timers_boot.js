
(function () {
    var shown = globalThis.__mb_shown;
    delete globalThis.__mb_shown;
    var now = globalThis.__mb_clock_now;
    var log = console.log, warn = console.warn;
    var started = new Map();
    var apply = Reflect.apply, slice = Array.prototype.slice;
    var mapGet = Map.prototype.get, mapSet = Map.prototype.set;
    var mapHas = Map.prototype.has, mapDelete = Map.prototype['delete'];
    function label(value) { return value === undefined ? 'default' : shown(value); }
    function elapsed(key, extra) {
        if (!apply(mapHas, started, [key])) {
            warn("Timer '" + key + "' does not exist");
            return false;
        }
        var args = [key + ': ' + (now() - apply(mapGet, started, [key])) + ' ms'];
        for (var i = 0; i < extra.length; i++) args[args.length] = extra[i];
        apply(log, null, args);
        return true;
    }
    console.time = function (name) {
        var key = label(name);
        if (apply(mapHas, started, [key])) {
            warn("Timer '" + key + "' already exists");
            return;
        }
        apply(mapSet, started, [key, now()]);
    };
    console.timeLog = function (name) {
        elapsed(label(name), apply(slice, arguments, [1]));
    };
    console.timeEnd = function (name) {
        var key = label(name);
        if (elapsed(key, [])) apply(mapDelete, started, [key]);
    };
})();
