
(function () {
    var record = globalThis.__mb_dialog_record;
    delete globalThis.__mb_dialog_record;
    var text = function (v) { return v === undefined ? '' : String(v); };
    globalThis.alert = function (msg) { record('alert', text(msg)); };
    globalThis.confirm = function (msg) { record('confirm', text(msg)); return false; };
    globalThis.prompt = function (msg) { record('prompt', text(msg)); return null; };
    globalThis.open = function (url) { record('open', text(url)); return null; };
})();
