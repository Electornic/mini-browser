// `Intl` (compat round 7 4h — QuickJS has none; github's code view
// evaluates `new Intl.DateTimeFormat("en-US", {dateStyle: "long",
// timeZone: "UTC"})` at the top of its module, so the whole module — the
// one that fills the file list's commit cells — died on `Intl is not
// defined`).
//
// One locale, honestly: every constructor resolves to `en-US` (the
// default locale a browser falls back to; `resolvedOptions().locale` says
// so) and formats with en-US's CLDR patterns. Done: `DateTimeFormat`
// (styles and components, `format` / `formatToParts` / `formatRange` /
// `resolvedOptions`), `RelativeTimeFormat`, `NumberFormat` (decimal,
// percent, currency, unit, compact, significant digits, sign display),
// `PluralRules` (cardinal and ordinal), `ListFormat`, `Locale`, `Collator`,
// `getCanonicalLocales`, and the `toLocaleString` family of numbers, big
// integers and dates. Not done: `Segmenter`, `DisplayNames`,
// `DurationFormat`, `supportedValuesOf`, eras and non-Gregorian calendars.
//
// Time zones: `UTC` (and its aliases) and fixed offsets (`+09:00`,
// `Etc/GMT-9`) are exact. No zone given means the zone `Date`'s local
// getters use, so the two agree. Any other well-formed IANA name formats
// as UTC (no tz database here) while `resolvedOptions` echoes the name.
// `format()` with no date reads `Date.now()` — the engine clock.
//
// Built-ins are bound once here (docs/gotchas/js.md — pages replace them).
(function () {
    var g = globalThis;
    if (g.Intl !== undefined) return;
    var defineProperty = Object.defineProperty;
    var create = Object.create;
    var StringCtor = String;
    var NumberCtor = Number;
    var DateCtor = Date;
    var TypeErrorCtor = TypeError;
    var RangeErrorCtor = RangeError;
    var isFiniteNum = Number.isFinite;
    var isNaNNum = Number.isNaN;
    var floor = Math.floor, abs = Math.abs, mathMin = Math.min;
    var call = Function.prototype.call.bind(Function.prototype.call);
    var dateNow = DateCtor.now;
    var dp = DateCtor.prototype;
    var getTime = dp.getTime, getTzOffset = dp.getTimezoneOffset;
    var uYear = dp.getUTCFullYear, uMonth = dp.getUTCMonth, uDate = dp.getUTCDate,
        uDay = dp.getUTCDay, uHours = dp.getUTCHours, uMinutes = dp.getUTCMinutes,
        uSeconds = dp.getUTCSeconds, uMs = dp.getUTCMilliseconds;
    var sp = StringCtor.prototype;
    var sSlice = sp.slice, sToLower = sp.toLowerCase, sToUpper = sp.toUpperCase,
        sIndexOf = sp.indexOf, sNormalize = sp.normalize, sReplace = sp.replace,
        sCharCodeAt = sp.charCodeAt, sSplit = sp.split;
    var np = NumberCtor.prototype;
    var nToFixed = np.toFixed, nToPrecision = np.toPrecision;
    var reTest = RegExp.prototype.test, reExec = RegExp.prototype.exec;
    var hasOwn = Object.prototype.hasOwnProperty;
    var NBSP = ' ', NNBSP = ' ';
    var LOCALE = 'en-US';

    function slice(s, a, b) { return call(sSlice, s, a, b); }
    function lower(s) { return call(sToLower, s); }
    function upper(s) { return call(sToUpper, s); }
    function indexOf(s, t) { return call(sIndexOf, s, t); }
    function test(re, s) { return call(reTest, re, s); }
    function exec(re, s) { return call(reExec, re, s); }
    function pad(n, width) {
        var s = StringCtor(n);
        while (s.length < width) s = '0' + s;
        return s;
    }
    function install(obj, name, value) {
        defineProperty(obj, name, { value: value, writable: true, configurable: true });
    }
    function getter(obj, name, fn) {
        defineProperty(obj, name, { get: fn, configurable: true });
    }
    function tag(proto, name) {
        defineProperty(proto, g.Symbol.toStringTag, { value: name, configurable: true });
    }
    function joinParts(parts) {
        var out = '';
        for (var i = 0; i < parts.length; i++) out += parts[i].value;
        return out;
    }
    function partsCopy(parts) {
        var out = [];
        for (var i = 0; i < parts.length; i++) out[i] = { type: parts[i].type, value: parts[i].value };
        return out;
    }

    // ---- options and locales -------------------------------------------
    function toOptions(options) {
        if (options === undefined) return create(null);
        if (options === null) throw new TypeErrorCtor('Cannot convert undefined or null to object');
        return Object(options);
    }
    function getOption(options, name, allowed, fallback) {
        var v = options[name];
        if (v === undefined) return fallback;
        if (allowed === 'boolean') return !!v;
        v = StringCtor(v);
        if (allowed && indexOf(allowed, '|' + v + '|') < 0) {
            throw new RangeErrorCtor('Value ' + v + ' out of range for Intl options property ' + name);
        }
        return v;
    }
    function getNumberOption(options, name, min, max, fallback) {
        var v = options[name];
        if (v === undefined) return fallback;
        v = NumberCtor(v);
        if (isNaNNum(v) || v < min || v > max) throw new RangeErrorCtor(name + ' value is out of range.');
        return floor(v);
    }
    var LANG_TAG = /^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$/;
    function canonicalLocales(locales) {
        if (locales === undefined) return [];
        var list = typeof locales === 'string' || (locales && locales.__mbLocale)
            ? [locales] : Object(locales);
        var out = [];
        var n = list.length >>> 0;
        for (var i = 0; i < n; i++) {
            var item = list[i];
            if (item === undefined || item === null) continue;
            var t = item.__mbLocale ? item.baseName : StringCtor(item);
            if (!test(LANG_TAG, t)) throw new RangeErrorCtor('Incorrect locale information provided');
            var bits = call(sSplit, t, '-');
            var c = lower(bits[0]);
            for (var j = 1; j < bits.length; j++) {
                var b = bits[j];
                c += '-' + (b.length === 2 ? upper(b) : b.length === 4
                    ? upper(slice(b, 0, 1)) + lower(slice(b, 1)) : lower(b));
            }
            var seen = false;
            for (var k = 0; k < out.length; k++) if (out[k] === c) seen = true;
            if (!seen) out[out.length] = c;
        }
        return out;
    }
    function supportedLocalesOf(locales) {
        var list = canonicalLocales(locales), out = [];
        for (var i = 0; i < list.length; i++) {
            if (list[i] === 'en' || slice(list[i], 0, 3) === 'en-') out[out.length] = list[i];
        }
        return out;
    }
    function requireNew(newTarget, name) {
        if (newTarget === undefined) throw new TypeErrorCtor("Constructor Intl." + name + " requires 'new'");
    }
    function slotted(map, self, name) {
        var s = map.get(self);
        if (s === undefined) throw new TypeErrorCtor('Method Intl.' + name + ' called on incompatible receiver');
        return s;
    }
    function boundGetter(proto, slots, cacheKey, name, fn) {
        getter(proto, name, function () {
            var s = slotted(slots, this, name);
            if (s[cacheKey] === undefined) {
                var self = this;
                s[cacheKey] = function (a, b) { return call(fn, self, a, b); };
            }
            return s[cacheKey];
        });
    }

    // ---- numbers ---------------------------------------------------------
    function groupInt(digits, useGrouping) {
        if (!useGrouping || digits.length <= 3) return [digits];
        var groups = [], end = digits.length;
        while (end > 3) {
            groups[groups.length] = slice(digits, end - 3, end);
            end -= 3;
        }
        groups[groups.length] = slice(digits, 0, end);
        var out = [];
        for (var i = groups.length - 1; i >= 0; i--) out[out.length] = groups[i];
        return out;
    }
    // A non-negative finite x as [integer digits, fraction digits].
    function roundDigits(x, o) {
        var s;
        if (o.maxSig !== undefined) {
            s = x === 0 ? '0' : call(nToPrecision, x, o.maxSig);
            if (indexOf(s, 'e') >= 0) s = call(nToFixed, NumberCtor(s), 0);
            var dot = indexOf(s, '.');
            var int = dot < 0 ? s : slice(s, 0, dot), frac = dot < 0 ? '' : slice(s, dot + 1);
            var sig = int === '0' && x !== 0 ? 0 : int.length;
            var minFrac = o.minSig - sig;
            while (frac.length > 0 && frac.length > minFrac && slice(frac, frac.length - 1) === '0') {
                frac = slice(frac, 0, frac.length - 1);
            }
            while (frac.length < minFrac) frac += '0';
            return [int, frac];
        }
        if (x >= 1e21) {
            s = call(nToPrecision, x, 21);
            var e = indexOf(s, 'e');
            var mant = call(sReplace, slice(s, 0, e), '.', '');
            var exp = NumberCtor(slice(s, e + 1));
            while (mant.length < exp + 1) mant += '0';
            return [slice(mant, 0, exp + 1), ''];
        }
        s = call(nToFixed, x, o.maxFrac);
        var d = indexOf(s, '.');
        var i2 = d < 0 ? s : slice(s, 0, d), f2 = d < 0 ? '' : slice(s, d + 1);
        while (f2.length > o.minFrac && slice(f2, f2.length - 1) === '0') f2 = slice(f2, 0, f2.length - 1);
        while (i2.length < o.minInt) i2 = '0' + i2;
        return [i2, f2];
    }
    // The same of a big integer, whose last digits a number would lose.
    var BigIntCtor = g.BigInt, bValueOf = BigIntCtor.prototype.valueOf, bToString = BigIntCtor.prototype.toString;
    function bigDigits(big, o) {
        if (big < 0n) big = -big;
        if (o.style === 'percent') big *= 100n;
        var s = call(bToString, big), frac = '';
        if (o.maxSig !== undefined && s.length > o.maxSig) {
            var unit = 10n ** BigIntCtor(s.length - o.maxSig);
            s = call(bToString, (big + unit / 2n) / unit * unit);
        }
        var fracLength = o.maxSig === undefined ? o.minFrac : o.minSig - s.length;
        while (frac.length < fracLength) frac += '0';
        while (s.length < o.minInt) s = '0' + s;
        return [s, frac];
    }
    var CURRENCY_SYMBOLS = {
        USD: '$', EUR: '€', GBP: '£', JPY: '¥', KRW: '₩', CNY: 'CN¥',
        INR: '₹', CAD: 'CA$', AUD: 'A$', BRL: 'R$', MXN: 'MX$', HKD: 'HK$', TWD: 'NT$',
        ILS: '₪', VND: '₫', NZD: 'NZ$', PHP: '₱',
    };
    var ZERO_DIGIT_CURRENCIES = '|JPY|KRW|VND|CLP|ISK|UGX|XAF|XOF|PYG|';
    var UNIT_SHORT = {
        byte: 'byte', kilobyte: 'kB', megabyte: 'MB', gigabyte: 'GB', terabyte: 'TB',
        petabyte: 'PB', bit: 'bit', kilobit: 'kb', megabit: 'Mb', gigabit: 'Gb',
        millisecond: 'ms', second: 'sec', minute: 'min', hour: 'hr', day: 'day', week: 'wk',
        month: 'mth', year: 'yr', meter: 'm', kilometer: 'km', centimeter: 'cm',
        millimeter: 'mm', mile: 'mi', foot: 'ft', inch: 'in', kilogram: 'kg', gram: 'g',
        pound: 'lb', liter: 'L', milliliter: 'mL', celsius: '°C', fahrenheit: '°F',
        percent: '%', degree: 'deg',
    };

    var nfSlots = new WeakMap();
    function NumberFormat(locales, options) {
        canonicalLocales(locales);
        options = toOptions(options);
        var self = this instanceof NumberFormat ? this : create(NumberFormat.prototype);
        var style = getOption(options, 'style', '|decimal|percent|currency|unit|', 'decimal');
        var currency = options.currency;
        if (currency !== undefined) {
            currency = upper(StringCtor(currency));
            if (!test(/^[A-Z]{3}$/, currency)) throw new RangeErrorCtor('Invalid currency code : ' + currency);
        }
        if (style === 'currency' && currency === undefined) {
            throw new TypeErrorCtor('Currency code is required with currency style.');
        }
        var unit = options.unit;
        if (style === 'unit') {
            if (unit === undefined) throw new TypeErrorCtor('Unit is required with unit style.');
            unit = StringCtor(unit);
        }
        var notation = getOption(options, 'notation', '|standard|scientific|engineering|compact|', 'standard');
        var o = {
            style: style, currency: currency, unit: unit,
            currencyDisplay: getOption(options, 'currencyDisplay', '|code|symbol|narrowSymbol|name|', 'symbol'),
            currencySign: getOption(options, 'currencySign', '|standard|accounting|', 'standard'),
            unitDisplay: getOption(options, 'unitDisplay', '|short|narrow|long|', 'short'),
            notation: notation,
            compactDisplay: getOption(options, 'compactDisplay', '|short|long|', 'short'),
            signDisplay: getOption(options, 'signDisplay', '|auto|never|always|exceptZero|negative|', 'auto'),
            minInt: getNumberOption(options, 'minimumIntegerDigits', 1, 21, 1),
        };
        var grouping = options.useGrouping;
        o.useGrouping = grouping === undefined ? (notation === 'compact' ? 'min2' : 'auto')
            : grouping === false || grouping === 'false' ? false : grouping === true ? 'always' : StringCtor(grouping);
        var curDigits = style === 'currency'
            ? (indexOf(ZERO_DIGIT_CURRENCIES, '|' + currency + '|') >= 0 ? 0 : 2) : 0;
        var defMin = style === 'currency' && notation !== 'compact' ? curDigits : 0;
        var defMax = style === 'currency' && notation !== 'compact' ? curDigits
            : style === 'percent' ? 0 : notation === 'compact' ? 0 : 3;
        var minSig = getNumberOption(options, 'minimumSignificantDigits', 1, 21, undefined);
        var maxSig = getNumberOption(options, 'maximumSignificantDigits', 1, 21, undefined);
        if (minSig !== undefined || maxSig !== undefined) {
            o.minSig = minSig === undefined ? 1 : minSig;
            o.maxSig = maxSig === undefined ? 21 : maxSig;
            if (o.minSig > o.maxSig) throw new RangeErrorCtor('maximumSignificantDigits value is out of range.');
        }
        var minFrac = getNumberOption(options, 'minimumFractionDigits', 0, 100, undefined);
        var maxFrac = getNumberOption(options, 'maximumFractionDigits', 0, 100, undefined);
        o.minFrac = minFrac === undefined ? (maxFrac === undefined ? defMin : mathMin(defMin, maxFrac)) : minFrac;
        o.maxFrac = maxFrac === undefined ? (o.minFrac > defMax ? o.minFrac : defMax) : maxFrac;
        if (o.minFrac > o.maxFrac) throw new RangeErrorCtor('maximumFractionDigits value is out of range.');
        o.fracGiven = minFrac !== undefined || maxFrac !== undefined;
        nfSlots.set(self, o);
        return self;
    }
    function numberParts(o, value) {
        var x = NumberCtor(value);
        var parts = [];
        function add(type, v) { parts[parts.length] = { type: type, value: v }; }
        var negative = x < 0 || (x === 0 && 1 / x < 0);
        var mag = abs(x);
        if (o.style === 'percent') mag = mag * 100;
        var compactSuffix = '';
        var digits;
        if (typeof value === 'bigint' && o.notation !== 'compact') {
            digits = bigDigits(value, o);
        } else if (isNaNNum(x)) {
            digits = null;
        } else if (!isFiniteNum(mag)) {
            digits = null;
        } else if (o.notation === 'compact') {
            var units = o.compactDisplay === 'long'
                ? ['', ' thousand', ' million', ' billion', ' trillion']
                : ['', 'K', 'M', 'B', 'T'];
            var idx = 0, scaled = mag;
            while (scaled >= 1000 && idx < 4) { scaled = scaled / 1000; idx++; }
            var co = { minInt: 1, minFrac: 0, maxFrac: 0 };
            if (o.maxSig !== undefined) { co.minSig = o.minSig; co.maxSig = o.maxSig; }
            else if (o.fracGiven) { co.minFrac = o.minFrac; co.maxFrac = o.maxFrac; }
            else if (scaled < 100) { co.minSig = 1; co.maxSig = 2; }
            digits = roundDigits(scaled, co);
            if (digits[0] === '1000' && idx < 4) {
                idx++;
                digits = ['1', ''];
            }
            compactSuffix = units[idx];
        } else {
            digits = roundDigits(mag, o);
        }
        var isZero = digits !== null && test(/^0*$/, digits[0] + digits[1]);
        var sign = '';
        if (!isNaNNum(x)) {
            if (o.signDisplay === 'always') sign = negative ? '-' : '+';
            else if (o.signDisplay === 'exceptZero') sign = isZero ? '' : negative ? '-' : '+';
            else if (o.signDisplay === 'negative') sign = negative && !isZero ? '-' : '';
            else if (o.signDisplay === 'auto') sign = negative ? '-' : '';
        }
        var accounting = o.style === 'currency' && o.currencySign === 'accounting' && sign === '-';
        if (accounting) add('literal', '(');
        else if (sign) add(sign === '-' ? 'minusSign' : 'plusSign', sign);
        var cur = '';
        var curAfter = false;
        if (o.style === 'currency') {
            if (o.currencyDisplay === 'code') cur = o.currency + NBSP;
            else if (o.currencyDisplay === 'name') { cur = ''; curAfter = true; }
            else if (o.currencyDisplay === 'narrowSymbol') {
                var sym = CURRENCY_SYMBOLS[o.currency];
                cur = sym === undefined ? o.currency + NBSP : slice(sym, sym.length - 1);
            } else {
                var s2 = CURRENCY_SYMBOLS[o.currency];
                cur = s2 === undefined ? o.currency + NBSP : s2;
            }
            if (cur) {
                var bare = cur[cur.length - 1] === NBSP ? slice(cur, 0, cur.length - 1) : cur;
                add('currency', bare);
                if (bare !== cur) add('literal', NBSP);
            }
        }
        if (digits === null) {
            add(isNaNNum(x) ? 'nan' : 'infinity', isNaNNum(x) ? 'NaN' : '∞');
        } else {
            var grouping = o.useGrouping === false ? false
                : o.useGrouping === 'min2' ? digits[0].length >= 5 : true;
            var groups = groupInt(digits[0], grouping);
            for (var gi = 0; gi < groups.length; gi++) {
                if (gi > 0) add('group', ',');
                add('integer', groups[gi]);
            }
            if (digits[1].length > 0) { add('decimal', '.'); add('fraction', digits[1]); }
        }
        if (compactSuffix) {
            if (compactSuffix[0] === ' ') { add('literal', ' '); add('compact', slice(compactSuffix, 1)); }
            else add('compact', compactSuffix);
        }
        if (o.style === 'percent') add('percentSign', '%');
        if (curAfter) {
            add('literal', ' ');
            add('currency', o.currency);
        }
        if (o.style === 'unit') {
            var u = o.unit;
            var short = UNIT_SHORT[u] === undefined ? u : UNIT_SHORT[u];
            if (u === 'percent') add('unit', '%');
            else if (o.unitDisplay === 'long') {
                var plural = !(digits !== null && digits[0] === '1' && digits[1] === '');
                add('literal', ' ');
                add('unit', u + (plural ? 's' : ''));
            } else if (o.unitDisplay === 'narrow') add('unit', short);
            else { add('literal', ' '); add('unit', short); }
        }
        if (accounting) add('literal', ')');
        return parts;
    }
    NumberFormat.prototype = create(Object.prototype);
    install(NumberFormat.prototype, 'constructor', NumberFormat);
    boundGetter(NumberFormat.prototype, nfSlots, 'bound', 'format', function (v) {
        return joinParts(numberParts(slotted(nfSlots, this, 'NumberFormat.prototype.format'), v));
    });
    install(NumberFormat.prototype, 'formatToParts', function formatToParts(v) {
        return numberParts(slotted(nfSlots, this, 'NumberFormat.prototype.formatToParts'), v);
    });
    install(NumberFormat.prototype, 'formatRange', function formatRange(a, b) {
        var o = slotted(nfSlots, this, 'NumberFormat.prototype.formatRange');
        return joinParts(numberParts(o, a)) + '–' + joinParts(numberParts(o, b));
    });
    install(NumberFormat.prototype, 'resolvedOptions', function resolvedOptions() {
        var o = slotted(nfSlots, this, 'NumberFormat.prototype.resolvedOptions');
        var r = { locale: LOCALE, numberingSystem: 'latn', style: o.style };
        if (o.style === 'currency') {
            r.currency = o.currency; r.currencyDisplay = o.currencyDisplay; r.currencySign = o.currencySign;
        }
        if (o.style === 'unit') { r.unit = o.unit; r.unitDisplay = o.unitDisplay; }
        r.minimumIntegerDigits = o.minInt;
        if (o.maxSig !== undefined) {
            r.minimumSignificantDigits = o.minSig; r.maximumSignificantDigits = o.maxSig;
        } else {
            r.minimumFractionDigits = o.minFrac; r.maximumFractionDigits = o.maxFrac;
        }
        r.useGrouping = o.useGrouping;
        r.notation = o.notation;
        if (o.notation === 'compact') r.compactDisplay = o.compactDisplay;
        r.signDisplay = o.signDisplay;
        return r;
    });
    install(NumberFormat, 'supportedLocalesOf', supportedLocalesOf);
    tag(NumberFormat.prototype, 'Intl.NumberFormat');
    function plainNumber(n) {
        return joinParts(numberParts(nfSlots.get(new NumberFormat()), n));
    }

    // ---- dates -----------------------------------------------------------
    var MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July',
        'August', 'September', 'October', 'November', 'December'];
    var WEEKDAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
    var UTC_NAMES = '|UTC|ETC/UTC|GMT|ETC/GMT|ETC/UCT|UCT|ETC/ZULU|ZULU|ETC/UNIVERSAL|UNIVERSAL|ETC/GMT0|GMT0|ETC/GREENWICH|';
    // { name, offset (minutes east of UTC, or null = Date's local zone) }
    function resolveZone(tz) {
        if (tz === undefined) return { name: null, offset: null };
        var s = StringCtor(tz);
        var up = upper(s);
        if (indexOf(UTC_NAMES, '|' + up + '|') >= 0) return { name: 'UTC', offset: 0 };
        var m = exec(/^([+-])(\d{2}):?(\d{2})?$/, s);
        if (m) {
            var mins = NumberCtor(m[2]) * 60 + NumberCtor(m[3] || 0);
            if (mins > 23 * 60 + 59) throw new RangeErrorCtor('Invalid time zone specified: ' + s);
            return { name: m[1] + m[2] + ':' + (m[3] || '00'), offset: m[1] === '-' ? -mins : mins };
        }
        var e = exec(/^ETC\/GMT([+-])(\d{1,2})$/, up);
        if (e && NumberCtor(e[2]) <= 14) {
            var h = NumberCtor(e[2]);
            return { name: 'Etc/GMT' + e[1] + h, offset: (e[1] === '-' ? 60 : -60) * h };
        }
        if (test(/^[A-Za-z][A-Za-z0-9_+\-]*(\/[A-Za-z0-9_+\-]+)*$/, s)) return { name: s, offset: 0 };
        throw new RangeErrorCtor('Invalid time zone specified: ' + s);
    }
    function offsetAt(zone, t) {
        if (zone.offset !== null) return zone.offset;
        return -call(getTzOffset, new DateCtor(t));
    }
    function fields(zone, t) {
        var off = offsetAt(zone, t);
        var d = new DateCtor(t + off * 60000);
        return {
            year: call(uYear, d), month: call(uMonth, d), day: call(uDate, d),
            weekday: call(uDay, d), hour: call(uHours, d), minute: call(uMinutes, d),
            second: call(uSeconds, d), ms: call(uMs, d), offset: off,
        };
    }
    function zoneName(zone, f, style) {
        if (zone.name === 'UTC' || (zone.offset === 0 && zone.name !== null)) {
            return style === 'long' ? 'Coordinated Universal Time' : 'UTC';
        }
        var off = f.offset, sign = off < 0 ? '-' : '+';
        off = abs(off);
        var h = floor(off / 60), m = off % 60;
        if (style === 'long' || style === 'longOffset') return 'GMT' + sign + pad(h, 2) + ':' + pad(m, 2);
        return off === 0 ? 'GMT' : 'GMT' + sign + h + (m ? ':' + pad(m, 2) : '');
    }
    var DATE_KEYS = ['weekday', 'era', 'year', 'month', 'day', 'dayPeriod', 'hour', 'minute',
        'second', 'fractionalSecondDigits', 'timeZoneName'];
    var STYLE_DATE = {
        full: { weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' },
        long: { year: 'numeric', month: 'long', day: 'numeric' },
        medium: { year: 'numeric', month: 'short', day: 'numeric' },
        short: { year: '2-digit', month: 'numeric', day: 'numeric' },
    };
    var STYLE_TIME = {
        full: { hour: 'numeric', minute: '2-digit', second: '2-digit', timeZoneName: 'long' },
        long: { hour: 'numeric', minute: '2-digit', second: '2-digit', timeZoneName: 'short' },
        medium: { hour: 'numeric', minute: '2-digit', second: '2-digit' },
        short: { hour: 'numeric', minute: '2-digit' },
    };

    var dtfSlots = new WeakMap();
    function DateTimeFormat(locales, options) {
        canonicalLocales(locales);
        options = toOptions(options);
        var self = this instanceof DateTimeFormat ? this : create(DateTimeFormat.prototype);
        var o = { c: create(null) };
        o.hour12 = options.hour12 === undefined ? undefined : !!options.hour12;
        o.hourCycle = getOption(options, 'hourCycle', '|h11|h12|h23|h24|', undefined);
        o.zone = resolveZone(options.timeZone);
        var spec = {
            weekday: '|narrow|short|long|', era: '|narrow|short|long|', year: '|2-digit|numeric|',
            month: '|2-digit|numeric|narrow|short|long|', day: '|2-digit|numeric|',
            dayPeriod: '|narrow|short|long|', hour: '|2-digit|numeric|', minute: '|2-digit|numeric|',
            second: '|2-digit|numeric|',
            timeZoneName: '|short|long|shortOffset|longOffset|shortGeneric|longGeneric|',
        };
        var any = false;
        for (var i = 0; i < DATE_KEYS.length; i++) {
            var k = DATE_KEYS[i];
            var v = k === 'fractionalSecondDigits'
                ? getNumberOption(options, k, 1, 3, undefined) : getOption(options, k, spec[k], undefined);
            if (v !== undefined) { o.c[k] = v; any = true; }
        }
        o.dateStyle = getOption(options, 'dateStyle', '|full|long|medium|short|', undefined);
        o.timeStyle = getOption(options, 'timeStyle', '|full|long|medium|short|', undefined);
        if ((o.dateStyle || o.timeStyle) && any) {
            throw new TypeErrorCtor("Can't set option " + (o.c.year ? 'year' : 'components') +
                ' when ' + (o.dateStyle ? 'dateStyle' : 'timeStyle') + ' is used');
        }
        if (o.dateStyle || o.timeStyle) {
            var ds = o.dateStyle ? STYLE_DATE[o.dateStyle] : {};
            var ts = o.timeStyle ? STYLE_TIME[o.timeStyle] : {};
            for (var a in ds) o.c[a] = ds[a];
            for (var b in ts) o.c[b] = ts[b];
        } else if (!any || (o.c.timeZoneName && !o.c.weekday && !o.c.year && !o.c.month &&
            !o.c.day && !o.c.hour && !o.c.minute && !o.c.second && !o.c.dayPeriod &&
            !o.c.fractionalSecondDigits)) {
            o.c.year = 'numeric'; o.c.month = 'numeric'; o.c.day = 'numeric';
        }
        var cycle = o.hourCycle;
        if (o.hour12 !== undefined) cycle = o.hour12 ? 'h12' : 'h23';
        o.cycle = cycle || 'h12';
        dtfSlots.set(self, o);
        return self;
    }
    function toTime(date) {
        var t = date === undefined ? dateNow() : typeof date === 'object' && date !== null
            ? call(getTime, date) : NumberCtor(date);
        if (!isFiniteNum(t)) throw new RangeErrorCtor('Invalid time value');
        return t;
    }
    function dateParts(o, t) {
        var c = o.c, f = fields(o.zone, t);
        var parts = [];
        function add(type, v) { parts[parts.length] = { type: type, value: v }; }
        function lit(v) { add('literal', v); }
        var hasDate = c.weekday || c.year || c.month || c.day;
        var textMonth = c.month === 'long' || c.month === 'short' || c.month === 'narrow';
        var wd = c.weekday === 'long' ? WEEKDAYS[f.weekday]
            : c.weekday === 'short' ? slice(WEEKDAYS[f.weekday], 0, 3)
            : c.weekday ? slice(WEEKDAYS[f.weekday], 0, 1) : null;
        var yr = c.year === '2-digit' ? pad(f.year % 100, 2) : c.year ? StringCtor(f.year) : null;
        var dy = c.day === '2-digit' ? pad(f.day, 2) : c.day ? StringCtor(f.day) : null;
        if (hasDate) {
            if (wd !== null) { add('weekday', wd); if (c.year || c.month || c.day) lit(', '); }
            if (textMonth) {
                var mn = c.month === 'long' ? MONTHS[f.month]
                    : c.month === 'short' ? slice(MONTHS[f.month], 0, 3) : slice(MONTHS[f.month], 0, 1);
                add('month', mn);
                if (dy !== null) { lit(' '); add('day', dy); }
                if (yr !== null) { lit(dy !== null ? ', ' : ' '); add('year', yr); }
            } else {
                var first = true;
                if (c.month) {
                    add('month', c.month === '2-digit' ? pad(f.month + 1, 2) : StringCtor(f.month + 1));
                    first = false;
                }
                if (dy !== null) { if (!first) lit('/'); add('day', dy); first = false; }
                if (yr !== null) { if (!first) lit('/'); add('year', yr); }
            }
        }
        var hasTime = c.hour || c.minute || c.second || c.fractionalSecondDigits;
        if (hasTime) {
            if (hasDate) {
                lit(o.dateStyle && o.timeStyle && (o.dateStyle === 'full' || o.dateStyle === 'long')
                    ? ' at ' : ', ');
            }
            var twelve = o.cycle === 'h12' || o.cycle === 'h11';
            var timeFirst = true;
            if (c.hour) {
                var h = f.hour;
                if (o.cycle === 'h12') h = h % 12 || 12;
                else if (o.cycle === 'h11') h = h % 12;
                else if (o.cycle === 'h24') h = h || 24;
                // en-US's 24-hour patterns are `HH` (Chrome: "03", "15:04").
                var hourText = c.hour === '2-digit' || !twelve ? pad(h, 2) : StringCtor(h);
                add('hour', hourText);
                timeFirst = false;
            }
            if (c.minute) {
                if (!timeFirst) lit(':');
                add('minute', timeFirst && c.minute === 'numeric' && !c.second ? StringCtor(f.minute) : pad(f.minute, 2));
                timeFirst = false;
            }
            if (c.second || c.fractionalSecondDigits) {
                if (!timeFirst) lit(':');
                add('second', timeFirst && c.second === 'numeric' && !c.minute ? StringCtor(f.second) : pad(f.second, 2));
                if (c.fractionalSecondDigits) {
                    lit('.');
                    add('fractionalSecond', slice(pad(f.ms, 3), 0, c.fractionalSecondDigits));
                }
            }
            if (c.hour && twelve) {
                lit(NNBSP);
                add('dayPeriod', f.hour < 12 ? 'AM' : 'PM');
            }
        }
        if (c.timeZoneName) {
            if (parts.length) lit(' ');
            add('timeZoneName', zoneName(o.zone, f, c.timeZoneName));
        }
        return parts;
    }
    DateTimeFormat.prototype = create(Object.prototype);
    install(DateTimeFormat.prototype, 'constructor', DateTimeFormat);
    boundGetter(DateTimeFormat.prototype, dtfSlots, 'bound', 'format', function (date) {
        return joinParts(dateParts(slotted(dtfSlots, this, 'DateTimeFormat.prototype.format'), toTime(date)));
    });
    install(DateTimeFormat.prototype, 'formatToParts', function formatToParts(date) {
        return partsCopy(dateParts(slotted(dtfSlots, this, 'DateTimeFormat.prototype.formatToParts'), toTime(date)));
    });
    install(DateTimeFormat.prototype, 'formatRange', function formatRange(a, b) {
        var o = slotted(dtfSlots, this, 'DateTimeFormat.prototype.formatRange');
        if (a === undefined || b === undefined) throw new TypeErrorCtor('startDate or endDate is undefined');
        var x = joinParts(dateParts(o, toTime(a))), y = joinParts(dateParts(o, toTime(b)));
        return x === y ? x : x + ' – ' + y;
    });
    install(DateTimeFormat.prototype, 'resolvedOptions', function resolvedOptions() {
        var o = slotted(dtfSlots, this, 'DateTimeFormat.prototype.resolvedOptions');
        var tz = o.zone.name;
        if (tz === null) {
            var off = -call(getTzOffset, new DateCtor(dateNow()));
            tz = off === 0 ? 'UTC' : off % 60 === 0
                ? 'Etc/GMT' + (off > 0 ? '-' : '+') + abs(off / 60) : 'UTC';
        }
        var r = { locale: LOCALE, calendar: 'gregory', numberingSystem: 'latn', timeZone: tz };
        if (o.c.hour) { r.hourCycle = o.cycle; r.hour12 = o.cycle === 'h12' || o.cycle === 'h11'; }
        if (o.dateStyle || o.timeStyle) {
            if (o.dateStyle) r.dateStyle = o.dateStyle;
            if (o.timeStyle) r.timeStyle = o.timeStyle;
        } else {
            for (var i = 0; i < DATE_KEYS.length; i++) {
                var k = DATE_KEYS[i];
                if (o.c[k] !== undefined) r[k] = o.c[k];
            }
        }
        return r;
    });
    install(DateTimeFormat, 'supportedLocalesOf', supportedLocalesOf);
    tag(DateTimeFormat.prototype, 'Intl.DateTimeFormat');

    // ---- relative time ---------------------------------------------------
    var REL_UNITS = {
        second: ['second', 'sec.'], minute: ['minute', 'min.'], hour: ['hour', 'hr.'],
        day: ['day', 'day'], week: ['week', 'wk.'], month: ['month', 'mo.'],
        quarter: ['quarter', 'qtr.'], year: ['year', 'yr.'],
    };
    var REL_AUTO = {
        second: { 0: 'now' }, minute: { 0: 'this minute' }, hour: { 0: 'this hour' },
        day: { '-1': 'yesterday', 0: 'today', 1: 'tomorrow' },
        week: { '-1': 'last week', 0: 'this week', 1: 'next week' },
        month: { '-1': 'last month', 0: 'this month', 1: 'next month' },
        quarter: { '-1': 'last quarter', 0: 'this quarter', 1: 'next quarter' },
        year: { '-1': 'last year', 0: 'this year', 1: 'next year' },
    };
    var rtfSlots = new WeakMap();
    function RelativeTimeFormat(locales, options) {
        requireNew(new.target, 'RelativeTimeFormat');
        canonicalLocales(locales);
        options = toOptions(options);
        rtfSlots.set(this, {
            style: getOption(options, 'style', '|long|short|narrow|', 'long'),
            numeric: getOption(options, 'numeric', '|always|auto|', 'always'),
        });
    }
    function relUnit(unit) {
        var u = StringCtor(unit);
        if (u.length > 1 && slice(u, u.length - 1) === 's') u = slice(u, 0, u.length - 1);
        if (!call(hasOwn, REL_UNITS, u)) {
            throw new RangeErrorCtor('Invalid unit argument for format() \'' + StringCtor(unit) + '\'');
        }
        return u;
    }
    function relParts(o, value, unit) {
        var v = NumberCtor(value);
        if (!isFiniteNum(v)) throw new RangeErrorCtor('Invalid value');
        var u = relUnit(unit);
        if (o.numeric === 'auto') {
            var key = v === 0 && 1 / v < 0 ? null : StringCtor(v);
            var word = key !== null ? REL_AUTO[u][key] : undefined;
            if (word !== undefined) return [{ type: 'literal', value: word }];
        }
        var past = v < 0 || (v === 0 && 1 / v < 0);
        var n = abs(v);
        var numText = plainNumber(n);
        var names = REL_UNITS[u];
        var name = o.style === 'long' ? names[0] : names[1];
        if (!(numText === '1') && (o.style === 'long' || u === 'day' || u === 'quarter')) {
            name = u === 'quarter' && o.style !== 'long' ? 'qtrs.' : name + 's';
        }
        var numParts = numberParts(nfSlots.get(new NumberFormat()), n);
        for (var i = 0; i < numParts.length; i++) numParts[i].unit = u;
        var out = [];
        if (!past) out[out.length] = { type: 'literal', value: 'in ' };
        for (var j = 0; j < numParts.length; j++) out[out.length] = numParts[j];
        out[out.length] = { type: 'literal', value: ' ' + name + (past ? ' ago' : '') };
        return out;
    }
    RelativeTimeFormat.prototype = create(Object.prototype);
    install(RelativeTimeFormat.prototype, 'constructor', RelativeTimeFormat);
    install(RelativeTimeFormat.prototype, 'format', function format(value, unit) {
        return joinParts(relParts(slotted(rtfSlots, this, 'RelativeTimeFormat.prototype.format'), value, unit));
    });
    install(RelativeTimeFormat.prototype, 'formatToParts', function formatToParts(value, unit) {
        return relParts(slotted(rtfSlots, this, 'RelativeTimeFormat.prototype.formatToParts'), value, unit);
    });
    install(RelativeTimeFormat.prototype, 'resolvedOptions', function resolvedOptions() {
        var o = slotted(rtfSlots, this, 'RelativeTimeFormat.prototype.resolvedOptions');
        return { locale: LOCALE, style: o.style, numeric: o.numeric, numberingSystem: 'latn' };
    });
    install(RelativeTimeFormat, 'supportedLocalesOf', supportedLocalesOf);
    tag(RelativeTimeFormat.prototype, 'Intl.RelativeTimeFormat');

    // ---- plural rules ----------------------------------------------------
    var prSlots = new WeakMap();
    function PluralRules(locales, options) {
        requireNew(new.target, 'PluralRules');
        canonicalLocales(locales);
        options = toOptions(options);
        prSlots.set(this, { type: getOption(options, 'type', '|cardinal|ordinal|', 'cardinal') });
    }
    PluralRules.prototype = create(Object.prototype);
    install(PluralRules.prototype, 'constructor', PluralRules);
    install(PluralRules.prototype, 'select', function select(n) {
        var o = slotted(prSlots, this, 'PluralRules.prototype.select');
        var v = abs(NumberCtor(n));
        if (!isFiniteNum(v)) return 'other';
        if (o.type === 'ordinal') {
            if (v !== floor(v)) return 'other';
            var m10 = v % 10, m100 = v % 100;
            if (m10 === 1 && m100 !== 11) return 'one';
            if (m10 === 2 && m100 !== 12) return 'two';
            if (m10 === 3 && m100 !== 13) return 'few';
            return 'other';
        }
        return v === 1 ? 'one' : 'other';
    });
    install(PluralRules.prototype, 'resolvedOptions', function resolvedOptions() {
        var o = slotted(prSlots, this, 'PluralRules.prototype.resolvedOptions');
        return {
            locale: LOCALE, type: o.type, minimumIntegerDigits: 1, minimumFractionDigits: 0,
            maximumFractionDigits: 3,
            pluralCategories: o.type === 'ordinal' ? ['few', 'one', 'two', 'other'] : ['one', 'other'],
        };
    });
    install(PluralRules, 'supportedLocalesOf', supportedLocalesOf);
    tag(PluralRules.prototype, 'Intl.PluralRules');

    // ---- list format -----------------------------------------------------
    var lfSlots = new WeakMap();
    function ListFormat(locales, options) {
        requireNew(new.target, 'ListFormat');
        canonicalLocales(locales);
        options = toOptions(options);
        lfSlots.set(this, {
            type: getOption(options, 'type', '|conjunction|disjunction|unit|', 'conjunction'),
            style: getOption(options, 'style', '|long|short|narrow|', 'long'),
        });
    }
    function listParts(o, list) {
        var items = [];
        if (list !== undefined) {
            var iter = list[g.Symbol.iterator];
            if (typeof iter !== 'function') throw new TypeErrorCtor('list is not iterable');
            var it = call(iter, list), step;
            while (!(step = it.next()).done) {
                if (typeof step.value !== 'string') throw new TypeErrorCtor('Iterable yielded ' + StringCtor(step.value) + ' which is not a string');
                items[items.length] = step.value;
            }
        }
        var pair, last, mid = ', ';
        if (o.type === 'conjunction') {
            var w = o.style === 'long' ? 'and' : o.style === 'short' ? '&' : null;
            pair = w === null ? ', ' : ' ' + w + ' ';
            last = w === null ? ', ' : ', ' + w + ' ';
        } else if (o.type === 'disjunction') {
            pair = ' or '; last = ', or ';
        } else {
            mid = o.style === 'narrow' ? ' ' : ', ';
            pair = mid; last = mid;
        }
        var parts = [];
        for (var i = 0; i < items.length; i++) {
            if (i > 0) {
                parts[parts.length] = {
                    type: 'literal',
                    value: items.length === 2 ? pair : i === items.length - 1 ? last : mid,
                };
            }
            parts[parts.length] = { type: 'element', value: items[i] };
        }
        return parts;
    }
    ListFormat.prototype = create(Object.prototype);
    install(ListFormat.prototype, 'constructor', ListFormat);
    install(ListFormat.prototype, 'format', function format(list) {
        return joinParts(listParts(slotted(lfSlots, this, 'ListFormat.prototype.format'), list));
    });
    install(ListFormat.prototype, 'formatToParts', function formatToParts(list) {
        return listParts(slotted(lfSlots, this, 'ListFormat.prototype.formatToParts'), list);
    });
    install(ListFormat.prototype, 'resolvedOptions', function resolvedOptions() {
        var o = slotted(lfSlots, this, 'ListFormat.prototype.resolvedOptions');
        return { locale: LOCALE, type: o.type, style: o.style };
    });
    install(ListFormat, 'supportedLocalesOf', supportedLocalesOf);
    tag(ListFormat.prototype, 'Intl.ListFormat');

    // ---- locale ----------------------------------------------------------
    function Locale(tagName, options) {
        requireNew(new.target, 'Locale');
        if (typeof tagName !== 'string' && !(tagName && tagName.__mbLocale)) {
            throw new TypeErrorCtor('First argument to Intl.Locale constructor can\'t be empty or missing');
        }
        var canon = canonicalLocales(tagName)[0];
        options = toOptions(options);
        var bits = call(sSplit, canon, '-');
        var language = bits[0], script, region;
        for (var i = 1; i < bits.length; i++) {
            if (bits[i].length === 4 && script === undefined && region === undefined) script = bits[i];
            else if ((bits[i].length === 2 || test(/^\d{3}$/, bits[i])) && region === undefined) region = bits[i];
        }
        if (options.language !== undefined) language = lower(StringCtor(options.language));
        if (options.script !== undefined) script = StringCtor(options.script);
        if (options.region !== undefined) region = upper(StringCtor(options.region));
        var base = language + (script ? '-' + script : '') + (region ? '-' + region : '');
        defineProperty(this, '__mbLocale', { value: true });
        defineProperty(this, 'baseName', { value: base, enumerable: false });
        defineProperty(this, 'language', { value: language });
        defineProperty(this, 'script', { value: script });
        defineProperty(this, 'region', { value: region });
    }
    Locale.prototype = create(Object.prototype);
    install(Locale.prototype, 'constructor', Locale);
    install(Locale.prototype, 'toString', function toString() { return this.baseName; });
    install(Locale.prototype, 'maximize', function maximize() { return this; });
    install(Locale.prototype, 'minimize', function minimize() { return this; });
    tag(Locale.prototype, 'Intl.Locale');

    // ---- collator --------------------------------------------------------
    var colSlots = new WeakMap();
    function Collator(locales, options) {
        canonicalLocales(locales);
        options = toOptions(options);
        var self = this instanceof Collator ? this : create(Collator.prototype);
        colSlots.set(self, {
            usage: getOption(options, 'usage', '|sort|search|', 'sort'),
            sensitivity: getOption(options, 'sensitivity', '|base|accent|case|variant|', 'variant'),
            ignorePunctuation: getOption(options, 'ignorePunctuation', 'boolean', false),
            numeric: getOption(options, 'numeric', 'boolean', false),
            caseFirst: getOption(options, 'caseFirst', '|upper|lower|false|', 'false'),
        });
        return self;
    }
    function stripAccents(s) {
        return call(sReplace, call(sNormalize, s, 'NFD'), /[̀-ͯ]/g, '');
    }
    function cmpPlain(a, b, numeric) {
        var i = 0, j = 0;
        while (i < a.length && j < b.length) {
            var ca = call(sCharCodeAt, a, i), cb = call(sCharCodeAt, b, j);
            var da = ca >= 48 && ca <= 57, db = cb >= 48 && cb <= 57;
            if (numeric && da && db) {
                var si = i, sj = j;
                while (i < a.length && call(sCharCodeAt, a, i) >= 48 && call(sCharCodeAt, a, i) <= 57) i++;
                while (j < b.length && call(sCharCodeAt, b, j) >= 48 && call(sCharCodeAt, b, j) <= 57) j++;
                var na = call(sReplace, slice(a, si, i), /^0+(?=\d)/, '');
                var nb = call(sReplace, slice(b, sj, j), /^0+(?=\d)/, '');
                if (na.length !== nb.length) return na.length < nb.length ? -1 : 1;
                if (na !== nb) return na < nb ? -1 : 1;
                continue;
            }
            if (ca !== cb) return ca < cb ? -1 : 1;
            i++; j++;
        }
        var ra = a.length - i, rb = b.length - j;
        return ra === rb ? 0 : ra < rb ? -1 : 1;
    }
    function collate(o, a, b) {
        a = StringCtor(a); b = StringCtor(b);
        if (o.ignorePunctuation) {
            a = call(sReplace, a, /[\s!-\/:-@\[-`{-~]/g, '');
            b = call(sReplace, b, /[\s!-\/:-@\[-`{-~]/g, '');
        }
        var r = cmpPlain(lower(stripAccents(a)), lower(stripAccents(b)), o.numeric);
        if (r !== 0 || o.sensitivity === 'base') return r;
        if (o.sensitivity !== 'case') {
            r = cmpPlain(lower(a), lower(b), o.numeric);
            if (r !== 0 || o.sensitivity === 'accent') return r;
        }
        // Case: lower before upper (ICU's default), unless caseFirst says.
        var swap = function (s) {
            var out = '';
            for (var i = 0; i < s.length; i++) {
                var ch = s[i], lo = lower(ch);
                out += ch === lo ? upper(ch) : lo;
            }
            return out;
        };
        return o.caseFirst === 'upper' ? cmpPlain(a, b, o.numeric) : cmpPlain(swap(a), swap(b), o.numeric);
    }
    Collator.prototype = create(Object.prototype);
    install(Collator.prototype, 'constructor', Collator);
    boundGetter(Collator.prototype, colSlots, 'bound', 'compare', function (a, b) {
        return collate(slotted(colSlots, this, 'Collator.prototype.compare'), a, b);
    });
    install(Collator.prototype, 'resolvedOptions', function resolvedOptions() {
        var o = slotted(colSlots, this, 'Collator.prototype.resolvedOptions');
        return {
            locale: LOCALE, usage: o.usage, sensitivity: o.sensitivity,
            ignorePunctuation: o.ignorePunctuation, collation: 'default', numeric: o.numeric,
            caseFirst: o.caseFirst,
        };
    });
    install(Collator, 'supportedLocalesOf', supportedLocalesOf);
    tag(Collator.prototype, 'Intl.Collator');

    // ---- the namespace -----------------------------------------------------
    var Intl = create(Object.prototype);
    install(Intl, 'DateTimeFormat', DateTimeFormat);
    install(Intl, 'NumberFormat', NumberFormat);
    install(Intl, 'RelativeTimeFormat', RelativeTimeFormat);
    install(Intl, 'PluralRules', PluralRules);
    install(Intl, 'ListFormat', ListFormat);
    install(Intl, 'Locale', Locale);
    install(Intl, 'Collator', Collator);
    install(Intl, 'getCanonicalLocales', function getCanonicalLocales(locales) {
        return canonicalLocales(locales);
    });
    tag(Intl, 'Intl');
    install(g, 'Intl', Intl);

    // ---- `toLocaleString` ----------------------------------------------------
    // (QuickJS's own ones have no commas and fixed patterns. What the page
    // asks for most, no options, is made once.)
    var nValueOf = np.valueOf, plain = nfSlots.get(new NumberFormat());
    function localeNumber(x, locales, options) {
        var o = plain;
        if (options !== undefined) o = nfSlots.get(new NumberFormat(locales, options));
        else canonicalLocales(locales);
        return joinParts(numberParts(o, x));
    }
    install(np, 'toLocaleString', function toLocaleString(locales, options) {
        return localeNumber(call(nValueOf, this), locales, options);
    });
    install(BigIntCtor.prototype, 'toLocaleString', function toLocaleString(locales, options) {
        return localeNumber(call(bValueOf, this), locales, options);
    });
    // ECMA-402 `CreateDateTimeFormat(…, required, defaults)`: what is added
    // when the options name none of the parts the method is about.
    var DATE_PARTS = ['weekday', 'year', 'month', 'day'];
    var TIME_PARTS = ['dayPeriod', 'hour', 'minute', 'second', 'fractionalSecondDigits'];
    function numeric(options, part) { install(options, part, 'numeric'); }
    function localeMethod(name, required, date, time) {
        function slots(locales, options) {
            options = create(options === undefined ? null : toOptions(options));
            var bare = true;
            for (var i = 0; i < required.length; i++) if (options[required[i]] !== undefined) bare = false;
            if (options.dateStyle !== undefined || options.timeStyle !== undefined) {
                if (options[date ? 'timeStyle' : 'dateStyle'] !== undefined && !(date && time)) {
                    throw new TypeErrorCtor('Invalid option : ' + (date ? 'timeStyle' : 'dateStyle'));
                }
                bare = false;
            }
            if (bare && date) { numeric(options, 'year'); numeric(options, 'month'); numeric(options, 'day'); }
            if (bare && time) { numeric(options, 'hour'); numeric(options, 'minute'); numeric(options, 'second'); }
            return dtfSlots.get(new DateTimeFormat(locales, options));
        }
        var usual;
        install(dp, name, { f(locales, options) {
            var t = call(getTime, this), o;
            if (!isFiniteNum(t)) return 'Invalid Date';
            if (options === undefined) {
                canonicalLocales(locales);
                o = usual || (usual = slots());
            } else {
                o = slots(locales, options);
            }
            return joinParts(dateParts(o, t));
        } }.f);
        defineProperty(dp[name], 'name', { value: name, configurable: true });
    }
    localeMethod('toLocaleDateString', DATE_PARTS, true, false);
    localeMethod('toLocaleTimeString', TIME_PARTS, false, true);
    localeMethod('toLocaleString', call([].concat, DATE_PARTS, TIME_PARTS), true, true);
})();
