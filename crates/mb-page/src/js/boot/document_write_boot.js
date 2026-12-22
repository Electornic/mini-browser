// `document.write` & co. (10th survey A6 — `document_write.rs` has the
// model): the text goes to the host, which keeps it for the running
// parser-run script or drops it.
(function () {
    var hostWrite = globalThis.__mb_doc_write;
    delete globalThis.__mb_doc_write;
    var doc = globalThis.document;
    var StringCtor = String;
    var apply = Reflect.apply;
    var join = Array.prototype.join;
    var defineProperty = Object.defineProperty;

    function textOf(args) {
        var parts = [];
        for (var i = 0; i < args.length; i++) parts[i] = StringCtor(args[i]);
        return apply(join, parts, ['']);
    }
    function method(name, fn) {
        defineProperty(doc, name, {
            value: fn, writable: true, configurable: true, enumerable: true,
        });
    }
    method('write', function write() { hostWrite(textOf(arguments)); });
    method('writeln', function writeln() { hostWrite(textOf(arguments) + '\n'); });
    method('open', function open() { return doc; });
    method('close', function close() {});
})();
