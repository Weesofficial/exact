<!-- Published on exact.expo.dev. Keep contributor notes, LLPs, and checklists in README.md or issues/. -->

# Contract function rules

## Standard functions and intrinsics

The complete current `stdlib` name inventory is below. `T` and `U` express generic
relationships enforced by the type checker, not user-declarable type parameters.
Signatures are authored forms; localization's internal lowered signature differs.
An app's `fn` of one of these names shadows it in every free call (`indexOf(xs, x)`), as
a JavaScript function declared over a global does: a name the inventory gains later
never breaks an app that declared it first. A method call (`xs.indexOf(x)`, `s.length`)
is always the built-in, so a file that declares a `fn`, shape or action of that name and
also calls it as a method is refused (`syntax-method-shadowed`), since the call would
otherwise reach the app's function, which TypeScript's method never does.

`contract vocab <name>` prints one function's entry from these tables (its rows and
examples) beside the roster's signature, so what a row says here is what `vocab`
says. Every roster function has a row and an example, and each example written
`` `call` is `value` `` holds: a contract test evaluates them. A row written
`x.f(…)` is called on its first argument, as the web's method is; the
others are called as functions.

| Call | Result / restriction | Example |
| --- | --- | --- |
| `performanceNow()` | Milliseconds on the runner's clock since this launch of the app (it restarts at 0 on every launch; the driver's clock under the agent, from 0), as the web's `performance.now()`, not `Date.now()`: the date is `time.epochAtZero + performanceNow()`, with `resource time = exactTime() as shape T` declared, and that sum is what anything stored or sent takes ([The date](../../../docs/site/pages/contract.md#the-date)). `now()` is refused (`type-now-renamed`) with both repairs. A read does not schedule a render, and a derive that reads it is not read again as time passes (when it is depends on the host's clock), so a value that follows the clock comes from a timer: keep the time in state that a `task … every` action writes | `performanceNow() - startedAt`, in a timer's action, is the milliseconds since `startedAt` |
| `utcOffsetAt(ms, timeZone)` | `option<number>` in minutes east of UTC at the given Unix milliseconds in an IANA zone. Pass `time.timeZone` from `resource time = exactTime()` for the reader’s zone. Fractional milliseconds truncate toward zero. An unknown zone, non-finite value or UTC year outside 1–9999 gives `none`. | `utcOffsetAt(1772944200000, "America/New_York")` is `some(-300)` |
| `timestampAt(day, "HH:MM", timeZone)` | `option<number>` holding the Unix milliseconds at which clocks in an IANA zone show that time on that `YYYY-MM-DD` day, the reverse of `utcOffsetAt`. The time is on the 24-hour clock, as `input type="time"` gives it. When the clocks go forward they skip an hour, and when they go back they show one twice. Both give `none`, as Temporal’s [`disambiguation: "reject"`](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Temporal/ZonedDateTime/from#disambiguation) refuses them, and so does an invalid day or time, an unknown zone and a UTC year outside 1–9999. | `timestampAt("2026-03-08", "05:00", "America/New_York")` is `some(1772960400000)` |
| `formatTime(ms, offsetOrZone, "short" or "2-digit")` | String; at a fixed offset in minutes east of UTC, or in an [IANA time zone](https://www.iana.org/time-zones) given by name, in the [format locale](#formatting-by-locale). `exactTime().utcOffset` is the offset now, answered again when it changes; for a stored time pass `time.timeZone`, which takes the zone's offset at `ms`. An unknown zone prints `""`. `"short"` is `Intl.DateTimeFormat`'s `{ timeStyle: "short" }`; `"2-digit"` is `{ hour: "2-digit", minute: "2-digit" }`, each locale's own pattern for it (`01:02 AM` in en-US, `凌晨01:02` in zh-TW) | `formatTime(1790000000000, 0, "short")` is `"2:13 PM"`; `formatTime(3720000, 0, "2-digit")` is `"01:02 AM"` |
| `formatShortcut(chord)` | String. Pass one `aria-keyshortcuts` chord. An invalid chord or a list gives `""`. The published HTML leaves the label empty until the page reads the keyboard platform. In a test the label is a Linux keyboard's, unless `--target` names a platform other than `web`. | `formatShortcut("Mod+Shift+O")` gives `"⇧⌘O"` on macOS and `"Ctrl+Shift+O"` on Windows |
| `formatDate(msOrDayKey, offsetOrZone, "medium" or "month-year" or "month-day" or "iso" or "month" or "month-short" or "weekday" or "weekday-short" or "weekday-narrow" or "full")` | String; format is a literal choice, not an expression containing `or`. `"medium"` is `Intl.DateTimeFormat`'s `{ dateStyle: "medium" }`, `"month-year"` `{ month: "long", year: "numeric" }`, `"month-day"` `{ month: "short", day: "numeric" }` (`Sep 21`, `21. Sept.` in de). `"month"` and `"month-short"` give standalone month names (`December`, `Dec` in en-US). `"weekday"`, `"weekday-short"` and `"weekday-narrow"` give standalone weekdays (`Thursday`, `Thu`, `T` in en-US). `"full"` is `{ dateStyle: "full" }`: `Thursday, December 24, 2026` in en-US, `2026年12月24日 木曜日` in ja. The app selects the language. Argument two is the offset in minutes, or an [IANA time zone](https://www.iana.org/time-zones) by name, which takes the zone's offset at that instant. A number is epoch milliseconds shifted by the offset; `"iso"` is the date at that wall time, `toISOString`'s date part at a whole-minute offset (a fractional offset's sub-millisecond wall time is not clipped again). A string must be exactly `YYYY-MM-DD` in ASCII digits and a real Gregorian date in years 0001–9999; it keeps its calendar day regardless of the offset or zone. Every style prints `""` for invalid input, an unknown zone, years outside 1–9999, or a non-finite offset or one outside ±1080 minutes ([The date](../../../docs/site/pages/contract.md#the-date)) | `formatDate("2026-10-16", 0, "medium")` is `"Oct 16, 2026"` in en-US |
| `formatDateRange(startKey, endKey, "medium" or "month-year" or "month-day")` | String; two `YYYY-MM-DD` keys as `Intl.DateTimeFormat`'s [`formatRange`](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Intl/DateTimeFormat/formatRange) prints them with `formatDate`'s options for that style. A month or year that both dates share is written once where the locale does so: `Sep 3 – Oct 9, 2026` in en-US, `03.–09.09.2026` in de, `2026/09/03～2026/09/09` in ja. Dates in two years show both years, except with `"month-day"` in a few locales such as `fa`, as in `Intl`. Equal dates print one date, and `"month-year"` prints one month for two days of it. An end before the start keeps the order given. An invalid key prints `""` | `formatDateRange("2026-09-03", "2026-09-09", "medium")` is `"Sep 3 – 9, 2026"` in en-US |
| `formatDay(then, now, offsetOrZone, "day" or "day-time" or "list" or "section")` | String; `then`'s day named from `now`'s, both at the one offset, or each at its own offset in an [IANA time zone](https://www.iana.org/time-zones) given by name. Pass `time.timeZone` so that a day before a clock change keeps its own day. The label is in the [format locale](#formatting-by-locale); in en-US: `"day"` is `Today`, `Yesterday`, `Tomorrow`, else `formatDate`'s `"medium"`; `"day-time"` adds ` at ` and `formatTime`'s time (`Today at 4:42 PM`, `Oct 11, 2026 at 4:42 PM`); `"list"` is Mail's and Notes' list label: the time today, `Yesterday`, the weekday two to six days back, else `10/11/26` (a later day too); `"section"` is a chat's day separator: `Today`, `Yesterday`, `Tomorrow`, the weekday two to six days either side, else `Thu, Oct 15`, with the year when it is not `now`'s (`Sun, May 4, 2025`). Pure: `now` is the app's ticked clock ([The date](../../../docs/site/pages/contract.md#the-date)); `""` for an unknown zone or when either instant is outside years 1–9999 | `formatDay(1790000000000, 1790000000000 + 86400000, 0, "day")` is `"Yesterday"` |
| `formatDuration(ms, "short" or "long", units)` | String; a length of time in milliseconds as whole units, in the [format locale](#formatting-by-locale). `units` is `"hours-minutes"` (the default), `"hours-minutes-seconds"` or `"minutes"`. Nothing is rounded up, and hours have no upper end (`25 hr`). A part that is zero is left out (`1 hr`). A length shorter than the smallest unit asked for is shown in seconds (`42 sec`), and zero in the smallest unit asked for (`0 min`). A negative length has one sign, in front. `NaN` and the infinities print `""`. There is no clock style such as `1:01:00`; another style or other units are refused (`type-format-style`) | `formatDuration(3660000, "short")` is `"1 hr 1 min"`, and `"1 hour, 1 minute"` with `"long"` |
| `relativeTime(ms, unit)` | String; how far a time is from now, in the [format locale](#formatting-by-locale), as [`Intl.RelativeTimeFormat`](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Global_Objects/Intl/RelativeTimeFormat) prints it. `ms` is the time less the reference time: positive is ahead, negative is past. The count is a whole number, rounded half away from zero. Without `unit`, the largest unit that fits the rounded count is used: seconds below 60, minutes below 60, hours below 24, days below 30, months below 12, then years. With `"seconds"`, `"minutes"`, `"hours"`, `"days"`, `"months"` or `"years"`, that unit is used (`in 90 minutes`), and a time that rounds to zero in it takes the smaller unit that fits. Zero seconds are `now`. A month and a year are the Gregorian calendar’s mean ones (30.436875 and 365.2425 days), so use `calendarDiff` to count calendar months, and `formatDay` for `Yesterday` and `Tomorrow`. A `time` element with `format="relative"` instead follows the device’s clock and language by itself, in short words. `NaN` and the infinities print `""`. Another unit is refused (`type-format-style`) | `relativeTime(300000)` is `"in 5 minutes"`, and `relativeTime(-300000)` is `"5 minutes ago"` |
| `formatNumber(bytes, "file")` | String; a count of bytes as a file manager shows it, in the [format locale](#formatting-by-locale). Below 1,000 it is whole bytes with the plural of the language (`1 byte`, `42 bytes`). Above, the units are decimal (1 KB is 1,000 bytes): KB without a fraction, MB with at most one digit, GB, TB and PB with at most two. The number is rounded half away from zero before the unit is chosen, so 999,999 is `1 MB`. A negative count keeps its sign; `NaN` and the infinities print `""`. It takes no digit count (`type-format-style`) | `formatNumber(1500000, "file")` is `"1.5 MB"`, `1,5 Mo` in fr |
| `formatNumber(n, "compact")` | String; admitted deterministic compact format (`1.2K`) | `formatNumber(1249, "compact")` is `"1.2K"` |
| `formatNumber(n, "decimal")`, `formatNumber(n, "decimal", digits)`, `formatNumber(n, "percent")`, `formatNumber(n, "percent", digits)`, `formatNumber(n, "currency", "USD")` | String; `Intl.NumberFormat`'s deterministic forms in the [format locale](#formatting-by-locale), in en-US: `"decimal"` is grouped with at most three fraction digits (`1,234.567`), and with `digits`, a whole-number literal from 0 to 100, exactly that many (`minimumFractionDigits` and `maximumFractionDigits` both `digits`: `formatNumber(1, "decimal", 1)` is `1.0`, `1,0` in de), `"percent"` moves the point two places before rounding. It uses zero fraction digits by default and the same literal `digits` rule as `"decimal"` (`formatNumber(0.996, "percent", 1)` is `99.6%`), `"currency"` takes an ISO 4217 code literal and prints its symbol and fraction digits (`$1,481.47`, `-$5.00`, `¥1,235`, `CHF 5.00`; the codes are USD, EUR, GBP, JPY, CNY, INR, CAD, AUD, NZD, HKD, SGD, CHF, SEK, NOK, DKK, PLN, MXN, BRL, KRW, ZAR, TWD, ILS, PHP and VND). Each rounds the value's shortest decimal digits half away from zero, as `Intl` does (`1.005` is `$1.01`, where `toFixed` says `1.00`), and signs a negative zero (`-0`); `NaN` and the infinities print `""`. The code is written with `"currency"` only (`type-format-style`) | `formatNumber(1481.47, "currency", "USD")` is `"$1,481.47"` |
| `n.toFixed(digits)` | String; JavaScript's `Number.prototype.toFixed`: the binary value rounded (`(1.005).toFixed(2)` is `"1.00"`), a tie away from zero, `-0.001` at 2 is `"-0.00"`, `1e21` and up as `toString` prints; one declared difference: `NaN` and the infinities print `""`. `digits` is a whole-number literal 0–100 | `(3.14159).toFixed(2)` is `"3.14"` |
| `formatDecimal(units, digits)` | String; an integer count of a smallest unit as a decimal, exactly: `formatDecimal(1234, 2)` is `"12.34"`, `formatDecimal(-5, 2)` is `"-0.05"`, `-0` is `"0.00"`; a count that is not an integer, or not finite, is `""`, so money is a count of cents, or `formatDecimal(round(price * 100), 2)` for a price of at most two decimals under a trillion. `digits` is a whole-number literal 0–20 | `formatDecimal(1234, 2)` is `"12.34"` |
| `value.length` | Number; list item count or string UTF-16 code-unit count | `[4, 5, 6].length` is `3` |
| `value.isEmpty()` | Boolean; empty string or list | `"".isEmpty()` is `true` |
| `value.toString()` | String; number, boolean, or string conversion | `(42).toString()` is `"42"` |
| `floor(n)` | Number | `floor(2.7)` is `2` |
| `ceil(n)` | Number; `Math.ceil` | `ceil(2.1)` is `3` |
| `round(n)` | Number; JavaScript's `Math.round`: a half rounds up (`round(2.5)` is 3, `round(-2.5)` is -2), not away from zero. Two decimals is `round(v * 100) / 100` | `round(2.5)` is `3` |
| `parseNumber(text)` | `option<number>`; `some` for a decimal numeral in the text, trimmed as `trim` does: an optional sign, digits with an optional fraction or a fraction alone, an optional exponent (`" 12.5 "`, `"-3"`, `".5"`, `"1e3"`), the nearest double as `Number()` reads it; `none` for anything else (`""`, `"12px"`, `"0x1F"`, `"1_000"`, `"Infinity"`), past the largest finite, or a nonzero numeral that rounds to zero | `parseNumber(" 12.5 ")` is `some(12.5)` |
| `calendarAdd(day, n, "days" or "months" or "years")` | `option<string>` holding the Gregorian `YYYY-MM-DD` key after moving `day` by `n` whole units. A negative count moves back. If the target month lacks the day, the result is its last day. An invalid key, a fractional or non-finite count, or a result outside years 0000–9999 gives `none`. | `calendarAdd("2027-01-31", 1, "months")` is `some("2027-02-28")` |
| `calendarDiff(from, to, "years" or "months" or "days")` | `option<number>` counting whole periods between two Gregorian `YYYY-MM-DD` dates in years 0000–9999. Days count date boundaries regardless of clock changes. A month completes when the later day reaches the earlier day, a year when the month and day do. A Feb 29 start completes a year on Mar 1 of a common year. Reversing the keys negates the result. An invalid key gives `none`. | `calendarDiff("2026-03-07", "2026-03-09", "days")` is `some(2)` |
| `max(a, b)` | Number | `max(3, 7)` is `7` |
| `min(a, b)` | Number | `min(3, 7)` is `3` |
| `sqrt(x)` | Number. The correctly rounded square root preserves negative zero and gives NaN for negative inputs. | `sqrt(25)` is `5` |
| `cbrt(x)` | Number. The correctly rounded real cube root keeps the sign of its input, including negative zero. | `cbrt(-8)` is `-2` |
| `exp(x)` | Number. Raises e to the power `x`. | `exp(0)` is `1` |
| `log(x)` | Number. Natural logarithm. Zero gives negative infinity and negative inputs give NaN. | `log(1)` is `0` |
| `pow(x, y)` | Number. Raises `x` to the power `y`. A negative finite base with a fractional exponent gives NaN. A zero exponent gives 1. | `pow(2, 3)` is `8` |
| `atan2(y, x)` | Number. Angle in radians from the positive x-axis to `(x, y)`, from −π to π. The signs of both zeros matter. | `atan2(0, -0)` is `3.141592653589793` |
| `sin(rad)` | Number. Sine in radians, with the same digits on every host, including the web. | `sin(0)` is `0` |
| `cos(rad)` | Number. Cosine in radians, computed as `sin` is. A point on a ring is `cx + r * cos(a)`, `cy + r * sin(a)`. | `cos(0)` is `1` |
| `sum(xs)` | Number; a list of numbers added left to right from 0, as `xs.reduce((a, x) => a + x, 0)` (`sum([])` is `0`), a list step an item; `sum(xs.map(x => …))` totals a field | `sum([1, 2, 3])` is `6` |
| `range(n)` | `number[]`; Exact's own, not the web's: the whole numbers from 0 to `n - 1` in order (`range(0)` is `[]`), a list step an item. `n` is a whole number at least 0: another literal is refused, and another computed value traps (`RangeCount`), refusing the commit that made it. `range(a, b)` is refused: the numbers from `a` are `range(b).slice(a)`, a window `range(n).slice(a, b)` | `range(4)` is `[0, 1, 2, 3]` |
| `text.includes(substring)` | Boolean, case-sensitive literal substring | `"grocery".includes("roc")` is `true` |
| `xs.includes(item)` | Boolean; `T` a string, number or bool, compared by SameValueZero (`NaN` is found, `-0` is `0`) | `["a", "b"].includes("b")` is `true` |
| `text.startsWith(prefix)` | Boolean, case-sensitive | `"/settings".startsWith("/")` is `true` |
| `text.endsWith(suffix)` | Boolean, case-sensitive | `"photo.png".endsWith(".png")` is `true` |
| `text.trim()` | String, JavaScript whitespace/line-terminator trimming | `"  milk ".trim()` is `"milk"` |
| `text.slice(start, end?)` | String; JavaScript's `slice` over UTF-16 code units: fractions truncate, NaN is 0, a negative index counts from the end, an omitted `end` is the end; a cut surrogate half is U+FFFD | `"Tuesday".slice(0, 3)` is `"Tue"` |
| `firstGraphemes(text, n)` | String; Exact's own, not the web's: the first `n` characters as people see them (Unicode's extended grapheme clusters), in the text's own spelling. `""` for `n` of 0 or less, the whole text when it has fewer. A computed `n` truncates; a literal one is a whole number | `firstGraphemes("👩‍💻A", 1)` is `"👩‍💻"` |
| `canonicalLocale(tag)` | String; the language tag in the order and case of [RFC 5646](https://www.rfc-editor.org/rfc/rfc5646#section-4.5), `""` for text that is no language tag. The web's `Intl.getCanonicalLocales(tag)[0]`, except that an outdated code keeps its spelling on every host: `iw` stays `iw`, not `he` | `canonicalLocale("EN-us")` is `"en-US"` |
| `xs.slice(start, end?)` | `T[]`; the items, the indices clamped as text's are | `[1, 2, 3, 4].slice(1)` is `[2, 3, 4]` |
| `xs.concat(T[])` | `T[]`; both lists' items in order (`[...xs, x]` is `xs.concat([x])`) | `[1, 2].concat([3])` is `[1, 2, 3]` |
| `xs.flat()` | `T[]`; a list of lists' items in order, one level, as the web's `flat()`. It takes no depth (`flat(2)` is refused): two levels are `xs.flat().flat()`, and the web's `flatMap` is `xs.map(x => …).flat()` when the callback returns a list (`xs.map(x => …)` when it returns one value) | `[[1], [2, 3]].flat()` is `[1, 2, 3]` |
| `text.indexOf(substring)` | Number; the first match's position in UTF-16 code units, `-1` for none, `0` for `""` | `"a,b".indexOf(",")` is `1` |
| `xs.indexOf(item)` | Number; `T` a string, number or bool, compared by `===` (`NaN` is never found, `-0` is `0`); `-1` for none | `["a", "b"].indexOf("c")` is `-1` |
| `text.split(separator)` | `string[]`; the pieces between the separator's matches, left to right; `""` splits into UTF-16 code units (a cut surrogate half is U+FFFD), and `"".split("")` is `[]` | `"a,b,c".split(",")` is `["a", "b", "c"]` |
| `text.replaceAll(find, with)` | String; every match of the string `find`, left to right; `$$`, `$&`, `` $` ``, `$'` in `with` (`$1` is literal); an empty `find` inserts at every code-unit boundary; no regular expressions | `"a-b-c".replaceAll("-", " ")` is `"a b c"` |
| `escapeHtml(text)` | String for HTML text or a quoted attribute. Escapes `&`, `<`, `>`, `"` and `'` as `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#39;`. Other characters pass through. The result must fit the expression string limit in UTF-8 bytes. | `escapeHtml("A&B")` is `"A&amp;B"` |
| `text.toLowerCase()` | String; Unicode's default lowercase, final sigma kept, no locale (the web core links the case tables by use) | `"Milk".toLowerCase()` is `"milk"` |
| `text.toUpperCase()` | String; Unicode's default uppercase through the same tables, its full mappings included (`"ß"` is `"SS"`), no locale. Text on screen is uppercased by `text-transform="uppercase"`, which each platform applies as it draws; `toUpperCase` is for a string handed elsewhere: a native view's argument, `share`, a value stored or sent | `"Straße".toUpperCase()` is `"STRASSE"` |
| `text.normalize(form?)` | String; the web's `String.prototype.normalize`: `"NFC"` (also when omitted), `"NFD"`, `"NFKC"` or `"NFKD"`, written as a literal. `"NFKC"` makes half-width kana, full-width letters and ligatures ordinary letters and joins a separate voicing mark or accent to its letter | `"ｶﾞ".normalize("NFKC")` is `"ガ"` |
| `foldAccents(text)` | String; Exact's own, not the web's: `text` without its accents, a key to match on and not text to show. It is canonical decomposition (NFD) with every nonspacing mark (`Mn`) removed and Hangul syllables as written, with no locale and no change of case. Letters without a decomposition (`ß`, `ø`, `ł`, `æ`) and compatibility forms (`ﬁ`) stay. Every nonspacing mark goes: `が` folds to `か`, and Arabic and Hebrew points and some Thai and Devanagari vowel signs are removed too | `foldAccents("Café".toLowerCase())` is `"cafe"` |
| `graphemes(text)` | List of `Grapheme { segment: string, index: number }`: the characters of `text` as people see them, in order. The fields have the names of the web's `Intl.Segmenter`: `segment` is the character in the text's own spelling and `index` is where it starts in UTF-16 units, as `slice` counts. `g.segment.length` is its length in the same units. One list step for each character, so bound a long text as for `split` | `graphemes("か\u{3099}𠮷")` has the indexes 0 and 2 |
| `isIdeographic(text)` | `true` when a character of `text` has Unicode's `Ideographic` property: Han characters, `〇` and `〆`, and not kana or `々` | `isIdeographic("葛")` is `true` |
| `first(T[])` | `option<T>` | `first([4, 5])` is `some(4)` |
| `xs.at(index)` | `option<T>`; truncates index toward zero, negative from end | `[4, 5, 6].at(-1)` is `some(6)` |
| `xs.map(callback)` | `U[]`; callback returns one value | `[1, 2].map(x => x * 10)` is `[10, 20]` |
| `xs.filter(callback)` | `T[]`; callback returns boolean | `[1, 2, 3].filter(x => x > 1)` is `[2, 3]` |
| `xs.join(separator)` | String; `xs` a list of strings, numbers or bools, each printed | `["a", "b"].join(", ")` is `"a, b"` |
| `sortBy(xs, x => key)`, `sortBy(xs, x => key, "desc")` | `T[]`; the items in a stable order of one key, a number or a string, computed once an item (the callback is `map`'s, item and index). Numbers ascend by `<` with `NaN` counted as `0` (so `NaN`, `-0` and `0` tie); strings by UTF-16 code units as `<` compares them, no locale. `"desc"` (a literal, as is `"asc"`, the default) reverses the order of the keys, not of ties: equal keys keep their input order in both directions, so a second key is an earlier sort (`sortBy(sortBy(xs, x => x.created), x => x.bpm)` is by bpm, ties oldest first). Exact's own function, not TypeScript's `toSorted`, whose comparator is refused; a locale's collation, a stored order and rows the view has not loaded are the data module's | `sortBy([3, 1, 2], x => x)` is `[1, 2, 3]` |
| `encodeURIComponent(text)` | String | `encodeURIComponent("a b&c")` is `"a%20b%26c"` |
| `encodeRouteSegment(text)` | String; routing's checked segment encoding | `encodeRouteSegment("a b")` is `"a%20b"` |
| `open(router, location)` | Router | `top(open(nav, "/item/7")).name` is `"item"` |
| `push(router, location)` | Router; same top URL does not add a visit. `push(nav, path(...), result=action)` names the action that receives a value from `back(nav, result=value)`. It must be the only statement in its action. See [Move between screens](../../../docs/site/pages/contract.md#move-between-screens). | `depth(push(nav, "/item/7"))` is `2` |
| `replace(router, location)` | Router. Changes the top location. A different route, path parameter or query value marked `identity` creates a new visit. At the root, a different route is refused and the router stays unchanged. On the web a new visit resets positions. In the same visit and tab the router leaves scrolling alone. If the app reads `fragment(entry)`, a new fragment can request a jump. See [Move between screens](../../../docs/site/pages/contract.md#move-between-screens) for filters and welcome screens. | `top(replace(push(nav, "/item/7"), "/item/8")).url` is `"/item/8"` |
| `reset(router, location)` | Router; replaces the whole active stack with the canonical chain for `location` | `depth(reset(push(nav, "/item/7"), "/"))` is `1` |
| `back(router)` | Router. `back(nav, result=value)` returns a value to the screen that pushed this one with `result=`. It must be the only statement in its action. | `depth(back(push(nav, "/item/7")))` is `1` |
| `select(router, tabName)` | Router | `nav = select(nav, "search")`, in an action, shows the `search` tab |
| `go(router, location)` | Router; the top, a pop to it on the selected stack, another tab whose top it is, or else a push onto the selected stack, whatever tab declares its route (into the route's declared tab: `open`) | `top(go(nav, "/item/7")).name` is `"item"` |
| `stack(router)` | `Entry[]` | `stack(push(nav, "/item/7")).length` is `2` |
| `top(router)` | `Entry` | `top(nav).name` is `"home"` |
| `depth(router)` | Number | `depth(nav)` is `1` |
| `params(router, parameterName)` | `string[]`: that parameter's non-empty values over the selected stack, bottom first, duplicates kept (one entry's own value is `entry.params.<name>`, `""` where its route does not bind it; the name must be a parameter of some route) | `params(push(nav, "/item/7"), "id")` is `["7"]` |
| `searchParam(entry, name)` | String | `searchParam(top(push(nav, "/item/7?tab=notes")), "tab")` is `"notes"` |
| `fragment(entry)` | String: what the entry's location had after `#`, fragment-encoded as the browser's `hash` is, `""` when none. It is no part of the screen: `/item/7#moves` is the visit to `/item/7`, and a `push`, `replace` or `go` that changes only the fragment changes it on that visit. Written as `path("item", id) + "#moves"`, or `href="#moves"` on a `link` to the screen shown. On the web, a session that reads `fragment(entry)` looks for the matching `id` as content arrives. A missing target leaves the reader in place on the same visit. Native hosts fall back to the top of the route. | `fragment(top(push(nav, "/item/7#moves")))` is `"moves"` |
| `sharedFiles(entry, name)` | `SharedFiles`: `{files: Picked[], dropped, pending}`, the files a received share carried, by the token in the entry's `name` parameter; `pending` counts those still being copied, and a token the host did not set this launch answers no files | `sharedFiles(top(nav), "files").files.length` is the count of shared files that have landed |
| `t("key", name=value, …)` | Looks up text in the selected table. A web page opens with the base text and changes it once the table has loaded. An entry can give one text for each plural form (`contract vocab plural`). In native apps and live standalone web pages, an action can select another table with [`setLocale`](#formatting-by-locale). | `t("greeting", name=user.name)` is the `greeting` string of the app's locale with `{name}` filled |
| `frame(id)` | `Geometry`, actions only; last layout where the viewer sees it, as `getBoundingClientRect`: in the viewport, every scroll offset and transform applied | `frame("card").height`, in an action, is the card's height as drawn |
| `rangeFrame(id, start, end)` | `Geometry` (actions only). `start` and `end` are UTF-16 offsets in a text control such as a `textarea`, and the answer is the range's bounding rectangle. Equal offsets give the caret's rectangle. A missing control, a password field or a range past the text sets `unavailable`. Browsers without `createValueRange` measure a temporary text node and set `provisional`. | `rangeFrame("composer", caret, caret)`, in an action, is where a mention popover goes |
| `measure("id")` | `Geometry`, actions only; literal id, the border box as if `height` were `auto`, other styles kept (padding, border, `min-height`, `max-height`, insets): 0 for a bare box whose children are all absolutely positioned (a navigation root). The web measures this natural height. The other hosts and `exact test` give the height the element has now, as `frame` does | `measure("note").height`, in an action, is the note's natural height on the web |
| `scrollMetrics(id)` | `option<ScrollMetrics>`, actions only: `scrollLeft`, `scrollTop`, `scrollWidth`, `scrollHeight`, `clientWidth` and `clientHeight` of the scroller with this `id`. On iOS and macOS the part behind a bar or the keyboard counts as neither content nor client size; the `scroll` event counts it in both. A virtualized list answers its whole extent and mounts no row to answer. `none` when no shown element with this `id` scrolls | `scrollMetrics("feed")`, in an action, is `some(m)`; there is more below while `m.scrollTop + m.clientHeight < m.scrollHeight` |
| `langOf(id)` | String, actions only: the `lang` of the element with this `id`, or of the nearest element around it that has one, at the last layout. The element may be hidden or `inert`. Give each row an `id` of its own: which of several elements with one `id` answers depends on the host. `""` where that `lang` is empty, which says that the language is unknown. Where there is none, and when no element has the `id`, the page's language: the tag of the strings table that `t` reads, with `lang` in `app.json` in place of the base table's, and `en` in an app with neither | `langOf("quote")`, in an action, is `"ja"` inside `column lang="ja"` |
| `elementFromPoint(x, y)` | `option<string>`, actions only; the `id` of the front-most of `frame`'s boxes at the viewport point, or of its nearest ancestor with one (DOM's `elementFromPoint(x, y)?.closest("[id]")?.id`): a box reaches as far as its `-exact-hit-slop`, ancestors' overflow clips apply, `pointer-events: none` and hidden boxes are passed over. The front modal's host-reported backdrop also hits where it accepts input, beneath later top-layer content | `elementFromPoint(x, y)`, in a pointer action, is `some("card-3")` over that card |
| `elementsFromPoint(x, y)` | `string[]`, actions only; own ids of every hit box, including hit ancestors, front to back; id-less boxes skipped, with `elementFromPoint`'s clips, transforms and skips. The front modal's host-reported backdrop includes its own id once where it accepts input, beneath later top-layer content | `elementsFromPoint(e.clientX, e.clientY)` sees through an Inspect overlay |
| `querySelectorAll(selector)` | `string[]`, actions only; only `[data-word~="value"]` for a declared `data-*` word; own ids of mounted, displayed, non-inert matches in tree order, excluding covered routes and unselected tabs; any other dynamic selector gives `[]` | `querySelectorAll("[data-paint~=\"accent\"]")` lists the accent nodes |

On Apple, Linux and Windows, `frame` of an inline `text` run returns the
viewport-space union of its line fragments, using the run's own font ascent
and descent and excluding collapsible spaces at a soft wrap. Preserved spaces
and tabs remain in the rectangle, including at a soft wrap. An empty run has a
zero-width rectangle at its insertion point with its font's height. Scrolling
moves this rectangle; clipping does not trim it. Linux and Windows read the acknowledged
paragraph, including multi-column placement and affine transforms; a
perspective-projected paragraph is unavailable. These readers give a cross-run
ligature's advance to its first character's run; later runs have zero-width
rectangles at its end, as in Chrome. Windows shares the Linux presenter;
runtime verification was on Linux. Android and the terminal have no inline-run
reader.

For `elementsFromPoint`, an id-less hit outside a named ancestor's own box
includes that ancestor once before lower layers. This keeps its first entry
equal to `elementFromPoint`'s nearest-id answer, a rare difference from
Chrome's raw filtered list.
An id-less hit inside that box is skipped even when it covers a named sibling.
Both point reads skip covered navigation routes, inert subtrees, and closed dialogs or popovers. Open painted top-layer content uses its presented frame and escapes clips on its authored ancestors. A macOS alert projected as an `NSAlert` sheet or an iOS UIKit confirmation has no authored hit boxes.
The front modal's host-reported backdrop names its dialog or presented route
where it accepts input, below any later popover. Its hit region is independent
of the content's clip and pointer events. Native sheet chrome outside authored
content is not part of the backdrop; neither read exposes the page or a lower modal.
For `querySelectorAll`, a closed popover or dialog is hidden by its presenter;
an open one is included when it matches. A wide split list is included only
where the host presents it (on the web); native hosts hide the unselected route.

The router functions (`open` through `sharedFiles`) and `encodeRouteSegment`
exist only in an app with a `routes` declaration. In an app with a `split`
route, `splitCollapsed(router, "split")` returns whether that split shows one
column (for example, `splitCollapsed(nav, "home")` is `true` when the panes
share one column). The second argument is the literal name of a declared
`split` route. Root state initializers and route guards cannot read it, even
through a function or a `derive`.

On the web, each document or embedded app (`--embed`) measures its own split
outlet. A `--fragment` build has no split outlet and rejects `splitCollapsed`.
The function also works on macOS, Linux, standalone iOS builds and apps with
their own Windows host. Android, tvOS, `exact check windows` and
`exact build windows` refuse it.

On standalone iOS builds and macOS, `paneHidden(router, "split")` returns
whether the person has hidden the first column of that split. With three
columns, only the first can hide. The commands `showPane("split")` and
`hidePane("split")` change the choice, and so do the system's own controls. The
names and places are those of `splitCollapsed`. The other targets refuse all
three.

In the `when` of a `task` or a `resource`, `visitVisible()` returns whether the
page of its component is on screen. It is false while another page covers it, its
split pane is hidden or another tab is selected. A sheet does not cover the page.
The component must be one that an `outlet` shows, or one used on such a page.
tvOS refuses it, and Android refuses it in an app with a `split` route.

For a 500-scalar limit, write `Array.from(text).length <= 500`. It counts
Unicode scalars without normalizing the string or building a list. `𠮷` counts
as one, `か` followed by U+3099 as two and `が` as one. Both `text.length` and
`text.split("").length` still count UTF-16 code units. Contract accepts
`Array.from` only with one string and an immediate `.length`. A local binding
named `Array` takes precedence.

`firstGraphemes(text, n)` cuts between characters as a reader sees them.
`firstGraphemes(word, 1)` keeps `か` with a U+3099 after it, a flag, a joined
emoji and a carriage return with its line feed whole, where `word.slice(0, 1)`
takes one UTF-16 code unit. The compiler and the native hosts use Unicode 18's
boundary rules and the web uses the browser's `Intl.Segmenter`. For a character
or a joined emoji newer than the browser's Unicode version, the page can end
the prefix at another place.

`normalize`, `===` and `includes` never change the text they are given, so an app can
compare `reading.normalize("NFKC")` and still show `reading` as it was typed. The
compiler and the native hosts use Unicode 18's data, and the web uses the
browser's. They can differ only for a character newer than the browser's Unicode
version. A native app carries the data only when it calls one of the functions that
read it: `normalize`, `foldAccents` or `isIdeographic`.

`<`, `<=`, `>` and `>=` take two numbers or two strings. Two strings compare as
JavaScript's do, by UTF-16 code units in order with a proper prefix first, no
locale (`"09:30" < "10:00"`, `"Z" < "a"`). `slice` and `replaceAll` work on code
units as JavaScript does and make the whole result well formed once: a lone
surrogate half is U+FFFD, since the native runners hold Unicode scalar values.
A result past the runner's string bound (64 MiB of UTF-8) traps on every
executor. `padStart` is not in Contract;
the refusals say what to write instead. Neither `indexOf` nor `split` takes
the web's second argument (a start position, a limit), and `split` takes no
regular expression.

`concat`, `split`, `sum`, `range`, `flat`, and `slice`, `includes` and `indexOf` over a list, take
list steps on the evaluation's budget as `map` and `join` do: one
for each item `concat`, `slice`, `split`, `range` or `flat` makes (and `flat` one for each list it reads), taken before the list is
built, one for each item `sum` adds, and one for each item `includes` or
`indexOf` scans up to its match. A
list they build is bounded as any built value is. `sortBy` takes one step an
item, as its key is computed, and none for its comparisons: a stable merge sort
makes at most n·⌈log₂ n⌉ of them, which is the cost the budget does not count.
So 5,000 rows filtered and then sorted take 10,000 of the 65,536 steps, and
the sort of 30,000 is about 450,000 comparisons on every evaluation that reads
it, which a `derive` makes once per change of what it reads.
A component's `derive` that a callback reads is charged again for each item.
Pass its value as an argument of a `fn` to charge it once.

To count the selected rows on a page, keep the selected IDs in list state and
write `derive count = visible.filter(id => selected.includes(id)).length`.
Contract indexes the selection once per evaluation. Two `number[256]` lists
take at most 512 list steps, even on disjoint pages. Each matching row in
`visible` counts once. Repeating an ID in `selected` leaves the count unchanged.
This also works for strings and booleans. Looking up the row index or a
computed key instead of the item uses the usual scan per row.

Compiler intrinsics and special forms additionally include:

| Form | Meaning | Example |
| --- | --- | --- |
| `pending(subject)` | Boolean. A resource or mutation request is in flight. A collection is opening. A named write has an admitted edit awaiting settlement. | `pending(saved)` is `true` from `send saved = …` until its reply |
| `current(resourceOrCollection)` | Boolean. A resource shows an answer for its current call arguments. A placeholder, an answer for other arguments or a closed `when` gate makes it false. A refresh or a change to `with` keeps a matching answer current even if the request fails. The web refuses `current` on a resource with `for`. There, compare a field of each answer with what the row asks for. A collection has a usable run for its current demand. | `current(cards) && failed(cards)` means the refresh failed and the displayed cards still match the arguments |
| `failed(subject)` | Boolean for a resource, mutation, collection or named write. A one-shot resource reports whether its latest request failed, even when it still shows a previous answer. Starting another request clears the flag. | `failed(cards)` covers both a failed first load and a failed refresh |
| `failure(subject)` | `option<Failure>` for a resource, mutation, collection or named write. It is `none` until a failure, then `some({ code, message, reason })`. A one-shot resource reports a failed refresh alongside the previous answer. A new request clears the failure, even with identical arguments. `code` is the nonempty source `reason` when supplied, otherwise one of the infrastructure codes below, the same on every host. `message` is the detail shown in `state.failed` and can differ by host. `reason` is the source's refusal string (such as `SLOT_FULL` or `E_RULE`), else `""`. | `match failure(cards) { case some(e) => e.code, case none => "" }` |
| `path("route", args…)` | Checked encoded route location | `path("item", "7")` is `"/item/7"` |
| `localId("field")` | Private target for one component instance, for `focus` and `langOf`. Use a nonempty string literal once per component. Write the binding on exactly one element, even across `if` branches. In a loop or repeated slot, put the declaration and binding in the component that repeats. | `derive fieldID = localId("field")`, `input id=fieldID aria-label=title`, `focus(fieldID)`, `langOf(fieldID)` |
| `empty(field=value, …)` | Resource placeholder's zero record with overrides | `resource days = loadDays() as shape Days else empty()` shows `Days`' zero until the answer |
| `some(expr)` | Construct an option | `some(3)` is an `option<number>` holding 3 |
| `DeclaredShape(field=value, …)` | Construct a record. Omitted fields take their declared defaults, such as `ml: number = 0`. | `Day(key="mon", ml=0)` is a `Day` |
| `base with { field: value, … }` | Update a record. In one block of an action, including the actions it calls, `d = d with { … }` updates of one state `d` combine if no later one reads the whole record, or reads or changes a field that an earlier one changed. | `d with { ml: d.ml + 250 }` is `d` with `ml` changed |
| `pendingMore(feed)` | Boolean. A resource with `pages` is loading a page after the first. `pending` covers the first page. | `pendingMore(feed)` is `true` from `more feed` until its reply, also while the request waits for a `refresh` |
| `failedMore(feed)` | Boolean. The request for a page after the first failed. Earlier pages stay. `retry` asks for the page again. | `failedMore(feed)` is `true` once the second page fails |
| `failureMore(feed)` | `Failure?`. Gives the error for a failed request for a later page. Use `failure(feed)` for the first page. | `match failureMore(feed)` with `case some(f)` reads `f.code` |
| `hasMore(feed)` | Boolean. The last page supplied a next token and the page count is below `limit`. A failed request for the next page leaves it `true`. | After checking `failedMore(feed)`, use `hasMore(feed)` to offer "Load more" |
| `capped(feed)` | Boolean. The list reached `limit` with a next token still available. | `capped(feed)` is `true` after page 10 of `limit 10` when there is a page 11 |

`failure(x).code` preserves a nonempty string `reason` from a source error.
A declared HTTP `source` or an `api` accepts one `refusal "field"` line. It
names a top-level member, or gives a [JSON Pointer](https://www.rfc-editor.org/rfc/rfc6901)
to a nested one, as in `refusal "/error/code"` or `refusal "/errors/0/code"`.
A value that starts with `/` is a pointer. In a pointer, write `~` as `~0` and
a `/` inside a key as `~1`. Both forms can include Unicode, as in
`refusal "échec"`. Use 1 to 128 UTF-8 bytes with at least one non-whitespace
character and no ASCII control characters. A member name has no dots or slashes
and cannot be `reason`, `constructor`, `prototype` or `__proto__`.

An `api` supplies a default. A source can override it or clear
it with `refusal none`. Only a source accepts `none`. Clear any default on a
source used by `event_streams`, which does not read error bodies. Binary
`remote X3RS` sources reject `refusal`.

On a status outside 200–299, Exact reads only members that the JSON body itself
holds. A nonempty string in the top-level `reason` wins. Otherwise Exact tries the
declared field. A nonempty string supplies both `code` and `reason`. If neither qualifies,
`code` is `"error"` and `reason` is `""`. Only successful replies use the
`pointer` and result shape.

For a `graphql` source, a nonempty `errors` list in a 2xx reply is a failure
even if the reply includes `data`. Exact reads the first error's
`extensions.code`, then `extensions.errorCode`. The first nonempty string
supplies both `code` and `reason`. If neither qualifies, `code` is `"error"`
and `reason` is `""`.

Without a domain code, `failure(x).code` uses one of the six
[infrastructure codes](../../../data/seam/src/failure.rs) below.

| Code | When |
| --- | --- |
| `offline` | A request the source made reached no server (no connection, DNS, TLS, a reset, the driver's `fail fetch`) and the source let the rejection through |
| `timeout` | A request reached its source's `timeout`, its deadline in `app.ts` (`exactTimeout`, let through) or the host's own limit |
| `refused` | A request exceeded the app's grants or limits and the source let the refusal through. On the web, this code also covers a module operation that Contract calls directly if the operation throws [without a valid `code`](../../../modules/AUTHORING.md#choose-the-public-interface). |
| `shape` | The answer is outside the resource's declared shape |
| `storage` | A storage call failed (a coded storage refusal: `denied`, `full`, `EBUSY`, a filesystem error, storage unavailable here), let through |
| `error` | Anything else: the source's own error (a TypeScript `throw` or rejection, a Rust source's `Err`), an aborted request, a host that cannot make it, a module over its time budget |

"Let through" means the TypeScript module rethrew the `fetch` or storage
rejection or did not catch it. A module that calls `fetch` receives a
response even for HTTP 500. If it throws without a reason, its code is
`error`. A Rust source's own error is `error` on
every host. A request the caller aborted is `error`. A response over its size
limit (`exactIndependentHttp.maxResponseBytes`, else the host's 64 MiB; a
stream's event or message over its ceiling) is `refused` on every host: the
server answered, and the host will not take more than the app said it would;
asking again gets the same answer, which `offline` would not imply. A
new code is a breaking change; branch with a default case.

`failure(x).reason` retains the domain string as well, empty when none was supplied.
For a mutation, failure belongs to its latest send: a new send, a successful answer,
or an explicit assignment clears it. A `parallel` mutation's belongs to its latest
send to conclude: a send's failure shows unless a later send has already answered
or failed, and an earlier send's success, which does not land in the slot then,
leaves a later send's failure standing. A failed request retains its previous value,
does not retry, and does not run `then`. A synchronous throw that refuses the sending
action still rolls that action back; only an admitted request's failure persists.

The action after `then` can take one parameter of the mutation's answer type. It
gets the answer that ran it, also when the mutation has been cleared or answered again since,
so several mutations can share it:

```contract
type Ack = { error: string }

source decide(id: string) -> Ack:
  url "https://desk.example/decide"
  method "POST"
  body json

source revoke(id: string) -> Ack:
  url "https://desk.example/revoke"
  method "POST"
  body json

component App:
  state problem = ""
  mutation decided as shape Ack then noteError
  mutation revoked as shape Ack then noteError
  action noteError(r: Ack):
    problem = r.error
  action approve:
    send decided = decide("a1")
  action undo:
    send revoked = revoke("a1")
  view:
    column:
      button "Approve" press=approve
      button "Undo" press=undo
      text problem
```

Each accepted answer runs the action once. An action without a parameter reads the mutation.

A mutation can end with `on failed(e):` after the optional `then` clause. Indent
the handler's actions beneath it. The handler runs once for each failure the
mutation accepts, with `e` bound to that send's `Failure`. Late replies to
cancelled or superseded sends and replies to a retired component do not run
the handler. It cannot send the same mutation, even through an action it calls.

The handler runs on a later turn, even if Exact detects the failure while
preparing the request. For a mutation named `saved`, writing `saved = none`
in its handler acknowledges only that failure. It preserves the last answer
and any newer send.

When rows share a `parallel` mutation, give each send a key to tell them apart:

```contract
type Reply = { ok: bool }

source archive(id: string) -> Reply:
  url "https://mail.example/archive"
  method "POST"
  body json

component App:
  state failedId = ""
  mutation archived as shape Reply parallel
    on failed(e, id):
      failedId = id
  action remove(id: string):
    failedId = ""
    send archived = archive(id) key=id
  view:
    column:
      for id in ["a", "b"] key=id:
        row:
          button (failedId == id ? "Retry" : "Archive") press=remove(id)
          if pending(archived, id):
            text "Saving"
```

`pending(archived, id)` is true until the last send with that key ends, while
`pending(archived)` covers every send. The second parameter of `on failed(e, id):`
is the key of the send that failed, even if its row has left the list. The key is
a string, number or bool, and every send to the mutation supplies one of the same
type. It stays in the app: `archive` declares one parameter, and the request
carries only that. As for any `parallel` mutation, at most 64 sends can be waiting.

The slot of a `parallel` mutation skips a reply when a later send has already
answered or failed. To handle every reply, name an action in `then` that takes the
reply and, when the sends have `key=`, the key:

```contract
type Reply = { revision: number }

source store(id: string, text: string) -> Reply:
  url "https://notes.example/store"
  method "POST"
  body json

component App:
  state log = ""
  mutation saved as shape Reply parallel then landed
  action save(id: string):
    send saved = store(id, "Hello") key=id
  action landed(reply, id):
    log = `${log} ${id} is at ${reply.revision}.`
  view:
    column:
      for id in ["a", "b"] key=id:
        button `Save ${id}` press=save(id)
      text log
```

`landed` runs once for each reply, on a turn of its own, in the order the replies
arrive. Failures join the same order through `on failed`. An action of the root also
receives the reply to a row that has left the list.

A child component can own a mutation in any of these places:

- at a fixed use, under an `if` or in any view `match` arm, including `some`
  and `none`;
- in a keyed `for` row, such as `Editor(id=id)` under
  `for id in ["one", "two"] key=id:`;
- on a component with `key=`, such as `Editor(id=selected) key=selected`;
- on a route screen, drawn by `outlet` or by a `for` loop over `stack(nav)`;
- in a tab panel.

Each row, key, option arm, tab panel or route visit has its own pending state,
reply and failure. A `then` or `on failed(e)` runs in the child that sent, so a
link component can open the browser itself:

```contract
use openBrowser, BrowserResult from "@exact/in-app-browser"
component App:
  view:
    column:
      for page in ["privacy", "terms"] key=page:
        ExternalLink(page=page)
component ExternalLink(page: string):
  mutation opened as shape BrowserResult
  action open:
    send opened = openBrowser(url=`https://example.com/${page}`)
  view:
    column:
      button page press=open disabled=pending(opened)
      if failed(opened):
        text "This page did not open."
```

A child that also owns a data resource or a task has fewer places:

- With a data resource, do not use a component `key=` or a `some` or `none`
  arm. In a row, use one `for` that is not virtualized, and put no `if`,
  `match` or second `for` around the loop or around the child in its row.
- With a task, use the child at a fixed place, under an `if`, in a
  `match` arm other than `some` and `none`, or in a tab panel as described
  below.
- On a page that an `outlet` shows, the route's own component can own a task if
  it declares a `state` and the task has no scheduling option, such as `wait=`.
  Outside a tab panel, a child on that page can do the same if it has its own
  state and no mutation or data resource.
- The web and tvOS refuse a task on a page. There, keep the task and its state
  in the root, share the state with `provide` and read it on the page with
  `inject`.
- A tab panel can hold a child with a data resource or a task when the panel is
  outside every other tab panel, no `for`, `if` or `match` surrounds the panel
  or the child, and neither the child nor a component around it has a `key=`.
  For a task, the panel must also be outside any route screen.

If the child unmounts during a send, the session keeps the accepted write
until it finishes or the session ends. Unmounting clears the mutation's
result and status. A late reply cannot run that send's handlers, even if
the child appears again.

The mutation's `refreshes` can name only the child's own resources. Under
an `if` or view `match` arm, those resources request nothing while the
child is hidden. In a tab panel, they do not wait for the tab to be
selected and continue while another tab is selected.

To refresh a root resource after the child closes, declare the mutation in
the root component and pass the action that sends it as a prop.

Finite string parameters are written `enum<"draft", "published">`. Members must be
quoted, distinct strings, with at least one member. A literal call argument must be a
member; a dynamic argument must have a compatible declared enum type. Shapes may
use enums too; a source answer outside the declared vocabulary fails its shape check.
Generated TypeScript uses the corresponding string literal union. An enum's placeholder
is its first member. Enums use ordinary string values at the data seam.

A named string enum lists distinct quoted members after `=`, as in
`enum Sort = "price-asc" | *"featured"`. The name `Sort` then stands for
`enum<"price-asc", "featured">`. A `*` marks at most one member as the default; the
placeholder is still the first member. Separate the members with `|` on one line, or
indent one member per line. The first member on a line may take a leading `|`.

`Router`, `Tab`, `Entry`, `Params`, and `SharedFiles` are introduced by routes. The compiler
also declares `Geometry` (geometry reads), `Failure` (`failure(x)`'s
`{ code: string, message: string, reason: string }`), `MarkdownSelection` (the `select`
payload). Apps cannot construct these records.

The `change` action of a file input receives a `Picked[]`. To pass a photo to
an action that takes one `Picked`, supply the seven fields below, as in
`Picked(path="app:/tmp/a.jpg", name="a.jpg", type="image/jpeg", size=10, width=none, height=none, duration=none)`.
Use `none` for unknown measurements. `relativePath` is the path from a folder that
a person chose, and is empty when you leave it out. Building or updating a `Picked` record
does not read the file or grant access to it. An action can share the name
`Picked` and take positional arguments. A `fn` must have a different name.

The actual sources are [`format.json`](../../../plan/tables/format.json),
[`engine/stdlib`](../../../engine/stdlib/src/lib.rs),
[`engine/core-eval`](../../../engine/core-eval/src/calls.rs), and the compiler's type/lowering
modules. A function available in JavaScript, CSS, Swift, or a data module does
not automatically become a Contract function.

### Runtime support in Exact 3

The Contract compiler accepts every function in the table above, while individual
Exact 3 runtimes do not yet execute all of them:

- **Native core evaluator (`engine/core-eval/` and `engine/core-plan/`):**
  `querySelectorAll` and `sharedFiles` are not yet wired into the core evaluator.
  `elementFromPoint` and `elementsFromPoint` answer on Android and Linux. `rangeFrame` answers on iOS, macOS and Linux.
  `frame`, `measure`, `scrollMetrics` and `langOf` answer on the web, iOS, macOS, Android, Linux and
  Windows. There, `langOf` reads the nearest
  [`lang`](../../../docs/site/pages/contract-grammar.md#the-language-of-a-text).
  `contract build --target tvos` refuses `lang`. Omit it in a
  [file for tvOS](../../../docs/site/pages/contract.md#use-another-file-on-one-platform).
  `formatTime`, `formatDate`, `formatDateRange`, `formatDuration`, `formatNumber`, `formatDay`
  and `relativeTime` use the selected table on every host.
- **Static web compiler (`web/`):** For expressions that run in the browser,
  the compiler refuses `sharedFiles`. For `params`, pass the literal name
  of a path parameter, as in `params(nav, "id")`.
  Live `formatNumber` calls support every style, including an optional
  fraction digit count for `"decimal"` and `"percent"`. Live formats use the selected
  table. Times keep the hour cycle of the language, because a browser does not tell a
  page about the person's 24-hour setting.

`calendarAdd` and `calendarDiff` work on every host and in published pages.
Both operate on day keys without reading a clock, time zone or locale.

### Formatting by locale

`exactTime().resolvedLocale` names the strings table that `t` reads. iOS, macOS,
Android, Linux, Windows and live web pages choose the table from the person's
preferred languages, in order. Android tries its display language first. For
each language, Exact tries the full tag and then shorter prefixes, so someone who
prefers `de-AT` and then `fr` reads a `de` table before an `fr` one. The first
match ends the search, even when it is the base table. If no language matches,
Exact uses the base table. Terminal apps do not read this list yet. Their texts
and formats use the base table.

In native apps and live standalone web pages, `setLocale("de-AT")` chooses the
first available table among `de-AT`, `de` and the base table. In a native app
the switch takes effect when the action commits, and the app keeps the tag where it
keeps persisted root state, so the first frame of the next launch is in that
language. An app that cannot save persisted state keeps the choice for the session.

A web page switches when the table is ready. When browser storage is available,
the page saves the tag, and a tab keeps its language when it reloads, whatever
other tabs choose. A new tab normally starts in the language last chosen in the
app. A new window that `openWindow` can reuse starts in the language of the tab
that opened it. Use `setLocale("")` to follow the system or browser language again.

The compiler prepares locale data for `formatTime`, `formatDate`, `formatDateRange`,
`formatDuration`, `formatDay`, `formatNumber` and `relativeTime` (ICU 78.1, CLDR 48). The runtime limits above still apply.
For example, the formats for a `de` table include
`26.09.2026`, `September 2026`, `13:02`, `1.234,5`, `26 %`, `1.234,50 €`,
`1,2 Mio.` and `Heute, 13:02`. An app with no tables, or with only `en` and `en-US`
tables, prints the en-US forms above. The compiler bakes each table's data into the
plan; a host carries none.

- **A table's tag chooses CLDR's locale**, the longest prefix CLDR lists (`de-AT-x`,
  then `de-AT`); a tag CLDR lists no prefix of formats as `en`. A region is a table's:
  `en-GB` prints `26 Sep 2026` and `13:02`, `de-CH` `1'234.5`. An app that wants a
  region's formats ships that region's table, which may be `{}` (it reads the base).
- **The viewer's 12- or 24-hour choice applies**: `exactTime().formatLocale`'s
  `-u-hc-h12` or `-u-hc-h23`. On iOS, macOS, Android and a GNOME desktop the tag has it
  when the person's setting differs from the hours of the locale: `en-US-u-hc-h23` on a
  phone in the United States that is set to 24-hour time. That choice still applies after
  `setLocale` switches languages. Other Linux desktops, Windows and the web leave it out,
  and so does a macOS app with an account collection and no strings tables.
  The viewer's region does not otherwise change a format.
- **Digits are the locale's own** (`ar-EG` and `fa` print their digits, `ar` Latin
  ones), as `Intl` and Apple choose them. **Dates are Gregorian** in every locale
  (`Intl`'s `-u-ca-gregory`): `th`, `fa` and `ar-SA` print Gregorian years where
  their platforms default to another calendar.
- **`formatDay`'s words** are CLDR's relative day names with a capital first letter
  (`Heute`, `Gestern`, `Morgen`), in the date's place in the medium date and short
  time (`Heute, 13:02`; en-US `Today at 1:02 PM`). A `"section"` label begins with a
  capital as a line does, the locale's first letter upper-cased (`Mercredi`,
  `Jeu. 15 oct.`, `Dim. 4 mai 2025`); its dates are CLDR's `MMMEd` and `yMMMEd`.
- **`"file"`'s units** are CLDR's: the long name of a byte (`42 octets` in fr, `42 bajty` in pl)
  and the short names above it (`1,5 Mo`, `1,5 MB`). English writes `KB` for CLDR's `kB`, as
  file managers do.
- **`formatDuration`'s units and joins** are CLDR's: `1 h et 1 min` in fr, `1 godz. i 1 min` in
  pl, `1 時間 1 分` in ja. Short English has a space between the parts, where CLDR has a comma.
- **`relativeTime`'s words** are CLDR's long forms: `in 5 Minuten` and `vor 5 Minuten` in de,
  `5 分後` and `5 分前` in ja. A locale without words of its own has ICU's fallback or the English ones.
- **`"iso"`** is `YYYY-MM-DD` in every locale.

## Origin collection forms

| Form | Rule |
| --- | --- |
| `collection name: Shape key field origin` | Declares rows of one shape with a `string` key field. The declaration can also put `key field` on an indented line after `collection name: Shape`. |
| Row fields | Each field of the shape is a `string`, `number` or `bool`, or a string `enum` or `Id` carried as one; any other field is refused where it is declared (`type-collection-field`). |
| `order (field)`, `order (field asc)`, `order (field desc)` | Orders an origin by one required `string` or `number` field. Omitting the direction means ascending. Ties use the primary key ascending. Omitting the clause uses the primary key ascending. |
| `write name.add(Shape(…))` | In an action, omit the generated key and supply each field that has no default. |
| `write name.put(Shape(…))` | In an action, supply the key and each field that has no default. |
| `write name.set(key, field=value, …)` | In an action, give the row's string key, then one or more of its other fields. The named fields change and the others stay; an absent row is refused, *missing*. A key does not change: remove the row and write it again. The key and values are evaluated in the shape's field order, as a record literal's are, whatever order they are written in. |
| `write name.remove(key)` | In an action, give one string key. |
| `write result = name.put(Shape(…))` | Bind a distinct name to this write. Read it with `pending(result)`, `failed(result)` or `failure(result)`. The same prefix names an `add`, `set` or `remove` result. |
| `for row in name` | Read a collection once, directly under `list virtualized=true` with literal `height` and `estimated-item-height`. The repeat uses the declared key. |
| Target admission | The target must provide the collection port. A target without it refuses at the declaration. |
| Action path | An action can reach at most eight writes in one turn. A branch contributes the larger arm and an action call contributes its callee's bound. Split a turn that needs more. |
| Write status | `pending(result)` lasts until settlement. `failed(result)` tests whether the latest attempt was refused, and `failure(result)` supplies its reason. Use `current` on the collection itself. |
| Write continuation | Use a named result and its status reads to show the outcome of a collection write. |

## ARIA attributes for composite widgets

The [WAI-ARIA attributes](https://www.w3.org/TR/wai-aria-1.2/) below accept the listed value or an option of it. `none` omits the attribute. The web prints both `true` and `false`.

| Attribute | Value | Role or element |
| --- | --- | --- |
| `aria-multiselectable` | `bool` | `listbox`, `tree`, `grid`, `treegrid`, `tablist` |
| `aria-readonly` | `bool` | A `select` element or the role `checkbox`, `columnheader`, `combobox`, `grid`, `gridcell`, `listbox`, `radiogroup`, `rowheader`, `searchbox`, `slider`, `spinbutton`, `switch`, `textbox` or `treegrid`. Use `readonly` on text, number, date and time inputs and on `textarea`. Checkboxes, switches and ranges take `aria-readonly`. |
| `aria-posinset`, `aria-setsize` | Position, size | `article`, `comment`, `listitem`, `menuitem`, `menuitemcheckbox`, `menuitemradio`, `option`, `radio`, `row`, `tab`, `treeitem` |
| `aria-rowcount`, `aria-colcount` | Size | `table`, `grid`, `treegrid` |
| `aria-rowindex`, `aria-colindex` | Position | `row`, `cell`, `gridcell`, `columnheader`, `rowheader` |
| `aria-roledescription` | Nonempty `string` | Any element with an explicit or native role |

Positions are whole numbers from 1 to 2,147,483,647. Sizes are whole numbers from 0 to the same limit, or `-1` for an unknown size. Contract refuses an invalid literal. The web omits a computed value while it is out of range.

A role expression can have several results. At least one must allow the attribute. Android passes these attributes to the screen reader, except `aria-readonly`. Linux passes them on, except the row and column numbers, and [some only in a window that the app draws](../../../docs/site/pages/accessibility.md#states). iOS accepts them on supported roles and leaves them out of the accessibility tree, and Windows refuses all nine by name.

macOS passes on known `aria-rowcount` and `aria-colcount` totals on a `table` or `grid`, `aria-rowindex` on a `row`, and `aria-posinset` on a `treeitem`. It refuses the counts, the row index and the `treeitem` role in an app with a `collection`, or with `worlds` or `surfaces` in `app.json`. `exact check` warns about each attribute that a host never passes on. It does not warn about counts on a `treegrid` or a row index on a cell, which macOS leaves out.

`aria-actions` takes the literal ids of one or more buttons, separated by spaces. Each is a `button` with `press` in the same component. Use the attribute on a `text`, a `button`, a `link`, a box with `role="group" a11y-merge=true` or an element with a widget role. Put the named button beside a merged box, not inside it, so the box stays a single stop on iOS and Android. iOS, macOS and Android offer each press as an accessibility action on that element, the web writes the attribute, and the other targets refuse it.

`aria-details` takes the literal ids of one or more `dl` elements in the same component, separated by spaces. It goes on the same elements as `aria-actions`. iOS and macOS offer each term with its description on demand, Linux and the web lead a screen reader to the list, and the other targets refuse the attribute.

`speak-as` on a `text`, or on a `text` inside one, takes `"spell-out"`, `"literal-punctuation"` or `"normal"`. iOS and macOS tell the screen reader, the web writes the CSS property, and the other targets refuse it.

## Authored tests

`app.test.contract` holds the tests and [properties](#properties) of the app beside it.
[Test and verify an app](../../../docs/site/pages/testing.md) shows how to write them. In the
tables, square brackets mark optional parts and `…` marks repetition. Supply a value for
each capitalized word and each quoted placeholder. `"<id>"` stands for a `testId`.

```contract-test
test "Back returns to the search page" on web:
  type "search" "Soup"
  expect text "echo" == "Soup"
  tap "go"
  expect text "title" == "detail"
  back
  expect text "title" == "home"

test "open the other tab by URL":
  at "/other"
  expect text "title" == "other"
```

A `test` line takes a name, then optionally `on` and a comma-separated list of hosts.
Choose from `web`, `ios`, `macos`, `android`, `linux`, `windows` and `tvos`. Indent the
steps under the name. If the file also declares components, `exact test FILE` tests
the first component on its own. It must take no props.

| Command | What it runs |
| --- | --- |
| `exact test` | Each test without `on` in a fresh hostless session. It accepts every step below except [those that need a host](#steps-that-need-a-host). |
| `exact verify` | The same tests in `app.test.contract`, under the same rules, as one claim each. |
| [`exact test ios`](recipes/ios-driving.md) | On a Mac with Xcode, each test without `on` or with `ios` in its list opens a fresh simulator app. Use a leading `at`, plain `tap`, replacement `type`, `back` and `expect text` by test ID. A straight drag along a scroll view’s main axis, such as `tap "list" drag 0 -80 over 300`, runs the case on live time without a replay checkpoint. Other steps make the case `unknown` before launch. |
| [`exact test web`](../../../docs/site/pages/testing.md#run-a-file-in-a-browser) | Each test without `on` or with `web` in its list, in a fresh browser context. At launch it accepts `at`, `size`, `epoch`, `time-zone`, `locale`, `prefer prefers-color-scheme`, `prefer prefers-reduced-motion`, `prefer pointer`, `prefer permission.notifications`, `stored NAME JSON` and `before data`. It runs `tap`, `scroll`, `type`, `pick`, `burst`, `back` and [the browser’s pointer, key and drag steps](#steps-that-need-a-host), `answer events` for a stream in `event_streams`, `answer fetch`, `fail fetch`, `pass fetch`, `answer call`, `fail call`, the `defer` and `release` steps for sends, fetches and calls, `clock data`, `clock settle`, `clock +MS`, `resize`, `reload`, `expect fetch`, `expect request`, `expect no requests`, `expect text`, `expect tree`, `expect state`, `expect sent`, `expect layout`, `remember layout`, `expect name`, `expect focused`, `expect enabled`, `expect disabled`, `expect refusal`, `expect no failures` and [screenshot comparisons](#steps-that-need-a-host). Any other step makes the whole test `unknown`. |

In this example, `exact test web` runs both tests. The tap opens a detail page so the
browser has a page to go back to. The two hostless commands report the first test as
`unknown` and run the second. Put browser-only tests in a separate file and run it with
`exact test web FILE` to keep them out of the hostless run.

### Launch lines

Put launch lines before the first interaction or check. A top-level launch line applies
to every test unless the test overrides it. For example, a shared `size` also reaches
tests marked `on web`. The browser applies a preference at launch only.

Give each launch setting once per test. You can set one `stored` value per state and
one `prefer` value per preference. Give one reply or failure per source or per URL
prefix, method and `body`. You can change `answer`, `fail` and `prefer` between steps.

| Form | Rule | Example |
| --- | --- | --- |
| `size WIDTHxHEIGHT` | The opening viewport, in positive whole points. | `size 390x844` |
| `at "<path>"`, `open "<path>"` | The URL the app opens at, starting with `/`, with its query and fragment. | `at "/item/7#moves"` |
| `before data` | The first step runs before the app's first replies land. `exact test` and `exact test web` hold those from `answer fetch`, `fail fetch`, `answer source`, `answer call`, `fail call` and the app's own functions. | `before data` |
| `stored secret "<name>" "<value>"` | Seed an in-memory `auth.secret` or `secret.keep` name before the opening path. | `stored secret "auth.token" "abc"` |
| `stored NAME JSON` | The stored value of a root state declared with `persist` or [`restore`](../../../docs/site/pages/data.md#keep-a-value-with-its-window). A `restore` state takes it once the window has opened, as on Android, after the other states have their first values. | `stored draft "Soup"` |
| `epoch "<date>"`, `epoch MS`, `epoch now` | Sets the date at clock zero to an ISO date (optionally with a time and offset), whole Unix milliseconds or the current time. Use an instant on or after 1970-01-01 UTC. | `epoch "2026-09-21T12:00:00Z"` |
| `time-zone "<zone>"` | An IANA time zone. | `time-zone "Asia/Tokyo"` |
| `locale "<tag>"` | A BCP 47 language tag. The app chooses among the languages it ships as it does on a device. | `locale "fr-FR"` |
| `prefer NAME VALUE` | `prefers-color-scheme` (`dark`, `light`), `prefers-reduced-motion` (`reduce`, `no-preference`), `pointer` (`coarse`, `fine`), `visibility-state` (`hidden`, `visible`), `root-font-size`, `safe-area`, `hinge` or `permission.notifications` (`granted`, `denied`). Quote a value that holds a number. | `prefer safe-area "47 0 34 0"` |
| `answer events "<resource>" with [at MS JSON, …] [close at MS or error at MS]` | Supply an ordered list, optionally empty, for each subscription to a declared HTTP, local module or standard package stream. Resources that share a call share its list. Times are whole milliseconds since subscription. Omit the end to keep the stream open. | `answer events "message" with [at 99 {"text":"Hi"}, at 100 {"text":"!"}] close at 101` |
| `answer socket "<prefix>" with [at MS MESSAGE, …] [close [CODE] at MS or error at MS]` | Accepts each `WebSocket` that a [session actor](../../../docs/site/pages/testing.md#answer-a-websocket-from-typescript) opens at an address with this prefix, and sends the messages. The longest matching prefix wins. A message is quoted text or JSON, up to 64 KiB. Times are whole milliseconds since opening. The code is from 1000 through 4999, or 1000 when omitted. | `answer socket "wss://feed.example.com/" with [at 0 "Hi"] close 4000 at 50` |
| `answer fetch "<prefix>" [method METHOD] [body JSON] with STATUS [header "<name>" "<value>"]… [BODY]` | Answers matching requests. The longest matching prefix wins. With `body`, the request’s JSON body must hold these values, and an object in it can have more fields. At the same prefix, a rule with a `body` wins over one without, and the longer JSON over the shorter. Then a rule for the method wins over one for all methods. The status is from 200 through 599, without the redirects 301, 302, 303, 307 and 308. `BODY`, the body of the reply, is quoted text or JSON, up to 64 KiB, and empty for 204, 205 and 304. | `answer fetch "https://api.example.com/meals" method GET with 200 header "ETag" "1" [{"id": 1}]` |
| `answer call "<name>" with JSON`, `answer source "<name>" with JSON` | Supplies up to 64 KiB of JSON matching the return type of the named source or module operation. In a hostless test, `answer source "exactActivities"` gives [what the host knows of the app's Live Activities](../../../modules/BUILTINS.md#start-an-activity-by-push-on-ios). | `answer call "loadMeals" with "Soup"` |
| `fail fetch "<prefix>" [times N]`, `fail fetch "<prefix>" as KIND times N` | Fails the next `N` matching requests, or all of them until `pass fetch`. With `times`, a line that no request matches fails the test. `N` must be positive. The kind is `timeout`, `refused`, `status` or `decode`. Without one, the connection is lost. | `fail fetch "https://api.example.com/" as timeout times 1` |
| `fail call "<name>" as KIND times N` | Fails the next `N` calls, where `N` is a positive whole number. If the app makes none, the test fails. The kind is `unknown-source`, `bad-arguments` or `unavailable`. | `fail call "loadMeals" as unavailable times 1` |
| `fail call "<name>" as error "<code>" times N` | Fails the next `N` calls with an application `code` of 1 to 64 printable ASCII characters without spaces, leaving `reason` empty. | `fail call "loadMeals" as error "menu_closed" times 1` |
| `fail secret "<name>" as unavailable` | Fails the next `exact:secrets` operation on a name that `secret.keep` declares, with `SecretUnavailable`, and keeps the stored value. If the app makes none, the test fails. | `fail secret "totp.entries" as unavailable` |

### Input, time and device steps

Use `burst` when the next input must reach the app before a reply. Indent one or
more plain taps, edits, key presses or `emit` steps. Each runs in its own turn and sees the
previous turn’s writes and focus changes. The test holds replies, including
fixture failures, until the last input commits. It then waits for data once.
A request assertion after the block sees requests from the whole block.

```contract-test
test "The first key after leaving search moves the selection"
  type "search" "abc"
  burst
    type "search" key "Escape"
    type "list" key "j"
  expect state selected == 1
```

Here the search field starts with focus. Its Escape handler moves focus to the
list. If the list still lacks focus when `j` arrives, the key step fails.

| Form | Rule | Example |
| --- | --- | --- |
| `tap "<id>" [contextmenu] [expect refusal]` | Presses the control, or opens its context menu. In a hostless test, a press on a control without a `press` handler toggles a checkbox or switch that has `bind`, `input` or `change`, or selects a radio that has `input` or `change`. With no such `testId`, a press takes the one control with that accessible name. A disabled control, one with `aria-disabled` on it or around it, or a refused action fails the step, or passes it with `expect refusal`. | `tap "save" expect refusal` |
| `tap "<id>" drag DX DY [from X Y] [press MS] [over MS] [hold MS] [release X Y]` | One finger's drag, from the node's middle or a point from its top left, for a node with its own `pointerdown`, `pointermove` or `pointerup` action. The elements around the node hear the touch too, until a handler calls `stopPropagation()`. Without such an action, a `scroll`, a `list` or a box that scrolls by its `overflow` scrolls by a drag that names no point and no time, if a finger in its middle would scroll it and do nothing else. Each axis moves by its part of the drag and stops at its end, and an axis that does not scroll stays in place. The box would not scroll if its overflow on the axis of the drag is `hidden`, `clip` or `visible`, if another element covers the box or takes the drag inside it, or if the box or an element under the finger has a drag, pan or pointer action, `refresh`, `scrollsnapchange`, `scroll-snap-type`, `touch-action` or `keyboardDismissMode`. With `release X Y`, the finger lifts at that offset from the node’s top left without another move. Otherwise it lifts where the move ended. The clock moves by `press` and `over` before the move and by `hold` before the release. Any other drag makes the test `unknown`. | `tap "talk" drag 0 -80 press 1500 hold 100` |
| `tap "<id>" action "<name>" [expect refusal]` | Runs an action that the element offers to a screen reader, by the name that it speaks. These are the buttons of `aria-actions` and, in a hostless test, the buttons of the swipe row around the element. The focus stays where it was, and nothing has to be in view. A name that the element does not offer fails the step, also with `expect refusal`, and the message lists the names that it does. The action of a disabled button or one that the app refuses fails the step, or passes it with `expect refusal`. | `tap "qty" action "Reset quantity"` |
| `tap "@browser" dismissed` | Answers the one `openBrowser` call that is waiting with the action `"dismissed"`. In a test with this step, such a call waits if the source takes one string and returns `type BrowserResult = { action: string }`. | `tap "@browser" dismissed` |
| `scroll "<id>"` | Scrolls the views around the node until it shows, without pressing it. A missing or hidden node fails the step. | `scroll "older"` |
| `type "<id>" "<text>" [append] [expect refusal]` | Replaces the control's value, or adds to its end. In a hostless test, a checkbox or switch takes `"true"`, `"on"` or `"1"` for on and `"false"`, `"off"` or `"0"` for off. A radio takes its own `value`, or `"on"` without one. A `select` takes the value of an enabled `option`, or the option's text if it has no `value`. A range takes a finite number, clamps it to its bounds and snaps it to its step unless `step="any"`. For these controls and for a date or time input, repeating the value that `checked` or `value` already shows runs neither `input` nor `change`. | `type "draft" " and bread" append expect refusal` |
| `type "<id>" key "<key>"` | Runs the `keycapture` handlers around the focused control, then its `keydown` handler and those around it, each once. A `keydown` handler that takes only the key’s name ends the route, as on iOS and macOS. So does `stopPropagation()`. Use a key of 1 to 256 UTF-8 bytes. Password fields require a keyboard host. Enter has the separate submission rule below. | `type "list" key "j"` |
| `type "<id>" key "Enter"` | Submits the field. | `type "draft" key "Enter"` |
| `type "<id>" paste "<text>"` | Runs the field's `paste` action, if it has one, then adds the text to the end of the value that the action left. The action's `ClipboardEvent` has the text, an empty `files` list and `html` set to `none`. If the action removes, hides or disables the field, or sets `readonly` on it, the text is not added. | `type "draft" paste "Soup"` |
| `pick "<id>" "<path>"…`, `pick "<id>" cancel`, `pick "<id>" error` | Chooses JPEG or PNG files under the test file's directory for a file input, cancels its picker, or fails the copy of the chosen files, which runs only the input's `error` action. `error` needs a hostless test. | `pick "photo" "photo.jpg"` |
| `back` | Closes the top dialog or sheet, or returns from a pushed route. In a hostless test, `back` runs the dialog's `cancel` action first and leaves the dialog and page in place if that action calls `preventDefault()`. A hostless `back` also leaves a dialog with `closedby="none"` and its page in place, without running `cancel`. | `back` |
| `reload` | Restarts the app at the URL the test launched with, on the same storage, date, viewport and preferences. | `reload` |
| `defer send SLOT` | Keeps replies to the named mutation pending, in every component that declares one with that name. The source still runs. Other slots can use the same source. Advancing the clock leaves the replies pending until the source's `timeout`, which ends the send. | `defer send saved` |
| `release send SLOT` | Ends the deferral and delivers live replies in the order they became ready. A reload drops both the deferral and its replies. | `release send saved` |
| `defer fetch "<prefix>" [method METHOD]` | Keeps replies to matching requests pending, including requests already out that have no reply yet. Each reply is the one its request matched when it was made. The longest matching prefix wins. At the same prefix, a deferral for the method wins over one for all methods. Advancing the clock leaves the replies pending until the source's `timeout`. If it holds no reply, the test fails. A function in `app.ts` waits in `fetch` while its reply is held. Stream events aren't held. | `defer fetch "https://api.example.com/meals" method GET` |
| `release fetch "<prefix>" [method METHOD] [times N]` | Ends the deferral with the same prefix and method, and delivers live replies in the order they became ready. With `times`, delivers the oldest `N` and keeps the deferral. Fails if there is no such deferral or it holds fewer than `N`. A reload drops both the deferral and its replies. | `release fetch "https://api.example.com/meals" method GET times 1` |
| `defer call "<name>"` | Keeps replies to calls of the named source or package operation pending, whether the function, `answer call`, `answer source` or `fail call` gives them. The call is still made and counted, and its reply stays as it was when it became ready. Advancing the clock leaves the replies pending. If it holds no reply, the test fails. Package calls from `app.ts` and stream events aren't held. A reply that `defer send` also matches waits for both releases. | `defer call "loadMeals"` |
| `release call "<name>" [times N]` | Ends the deferral and delivers live replies in the order they became ready. With `times`, delivers the oldest `N` and keeps the deferral. Fails if there is no such deferral or it holds fewer than `N`. A reload drops both the deferral and its replies. | `release call "loadMeals" times 1` |
| `emit "<id>" EVENT [with JSON] [expect refusal]` | The native view sends an event that its module declares, with the payload as JSON. The test does not start if no such view listens for the event or if the payload has the wrong type. A device drops an event from a view that is gone, disabled or inert. So does this step, and it then fails unless it ends with `expect refusal`, which also accepts a refused action. | `emit "pad" strokes with 2` |
| `defer emit "<id>" EVENT [with JSON] as NAME` | Keeps an event for the view that is mounted now. | `defer emit "pad" recognized with {"request": 1, "text": "A"} as first` |
| `release emit NAME [expect refusal]` | That view sends the kept event, once. The event is dropped if the view was removed since, even if another with the same `testId` took its place, and after a `reload`. | `release emit first expect refusal` |
| `clock data` | Lands the replies that are ready. | `clock data` |
| `clock settle` | Lands replies and runs the work due within a millisecond, up to 16 rounds. | `clock settle` |
| `clock +MS` | Moves the clock forward, firing the timers on the way. | `clock +5000` |
| `clock +MS real` | Advances the test clock alongside real time so that a module can reply during the wait. | `clock +100 real` |
| `clock until state PATH == VALUE within MS` | Waits in real time, with the clock stopped, until the state holds a string, number, `true`, `false` or `null`. Give a positive whole number of milliseconds, up to one hour. | `clock until state saved == true within 100` |
| `prefer midi.state STATE [midi.inputs "<names>"] [midi.outputs "<names>"]` | The MIDI permission (`prompt`, `granted`, `denied`, `unavailable`) and ports, in any order, one or more of the three. The app needs a `sequence` and a literal `device.midi` in its grants. It cannot be written at the top level. A `reload` keeps the ports. `exact test` runs it, as does `exact verify` when the app reads neither `exactTransport()` nor `exactMIDI()`. No device is opened. | `prefer midi.state granted midi.inputs "keys, pads"` |
| `tap midi "<input>" BYTE…`, `tap midi "<input>" clock BPM MS` | Sends a message in two-digit hexadecimal bytes to the sequence whose `clock` names the input, or passes MS milliseconds, up to 600000, while the input ticks at BPM, from 1 to 2500. A test delivers Timing Clock (`f8`), Start (`fa`), Continue (`fb`), Stop (`fc`) and Song Position (`f2`). | `tap midi "keys" fa` |
| `resize WIDTHxHEIGHT` | Changes the viewport. | `resize 844x390` |
| `rotate ORIENTATION` | `portrait`, `portraitUpsideDown`, `landscapeLeft` or `landscapeRight`. | `rotate landscapeLeft` |
| `fold DEGREES` | The hinge angle, from 0 through 180. Between the two, the viewport has two panes. A hostless test also sends the angle to [`hingeChanges()`](../../../modules/PACKAGES.md#exactsensors), even when the split stays the same. | `fold 130` |
| `keyboard height POINTS`, `keyboard height clear` | Covers the bottom of the viewport as a keyboard does, or stops. | `keyboard height 300` |
| `pass fetch "<prefix>"` | Removes the answers and failures set for this prefix. | `pass fetch "https://api.example.com/"` |
| `request METHOD "<path>" [JSON] [as NAME] [expect STATUS]` | The runner sends a setup request directly to [the test server](../../../docs/site/pages/testing.md#set-up-a-test-server). `as` keeps the cookies that replies set for this name and sends them, and the bearer token that `EXACT_TEST_PERSONAS` holds for it, if any. Any 2xx status passes unless `expect` names one. | `request POST "/meals" {"name": "Soup"} as shopper expect 409` |

### Expectations

| Form | Rule | Example |
| --- | --- | --- |
| `expect text "<id>" == "<text>"` | The node's whole text and field values, in order. | `expect text "title" == "Meals"` |
| `expect name "<id>" == "<name>"` | The control's whole accessible name. | `expect name "add" == "Add a meal"` |
| `expect tree has "<id>"`, `expect tree missing "<id>"` | Whether the node is in the tree. | `expect tree missing "error"` |
| `expect disabled "<id>"`, `expect enabled "<id>"` | The control's `disabled`. | `expect disabled "save"` |
| `expect focused "<id>"` | The node has the keyboard focus. | `expect focused "draft"` |
| `expect state PATH == VALUE`, `expect state PATH >= NUMBER`, `expect state PATH <= NUMBER`, `expect state PATH in VALUE…` | Start at a root state, derive or resource. Follow dots to a field, a zero-based list index or a list’s `length`. A value is a number, a string, `true`, `false`, `none`, `some(VALUE)` or a list in brackets. | `expect state rows.0.kind in "lunch" "dinner"` |
| `expect state PATH == state PATH` | Two such values are equal. Each is a number, a string, `true`, `false` or `none`. | `expect state rows.0.id == state selected` |
| `expect sent SOURCE times == N` | How often the app has sent a mutation to this source since launch or the last `reload`, including sends still in the queue. For a local module or standard package stream, counts subscriptions, as in `expect sent samples times == 2`. A refused action sends nothing. | `expect sent save times == 2` |
| `expect sent SOURCE.INDEX == VALUE` | An argument of the latest send, counted from 0. For a local module or standard package stream, `SOURCE.0.FIELD` reads a field of the latest subscription’s options. Follow the same path segments as in `expect state`. A stream mismatch omits both values. | `expect sent save.0 == "Tea"` |
| `expect sent "<prefix>" times == N`, `expect sent "<prefix>" == MESSAGE` | How many messages the app has sent since the test began to a `WebSocket` with this address prefix, or the last one, as quoted text or JSON. | `expect sent "wss://feed.example.com/" == {"watch":"EUR"}` |
| `expect layout "<id>" MEASURE == POINTS [within POINTS]`, `expect layout "<id>" MEASURE == layout "<id>" MEASURE [+ POINTS] [within POINTS]` | Compares boxes in viewport points, also with `>=` or `<=`, and `-` for `+`. A measure is `width`, `height`, `left`, `right`, `top`, `bottom`, `x`, `y`, `centerX`, `centerY` or `baseline`. The step is `unknown` when the test ignores a style that can move the box. | `expect layout "row" top == layout "header" bottom + 8 within 0.5` |
| `remember layout "<id>" as NAME` | Keeps the node’s box under a name for the rest of the test. In `expect layout`, `layout NAME` without quotes [reads that box](#compare-with-an-earlier-box). | `remember layout "guide" as safe` |
| `expect drag "<id>" has "<type>" [== "<value>"]`, `expect drag "<id>" has "<type>" [name "<file>"]`, `expect drag "<id>" missing "<type>"`, `expect drag "<id>" none` | What a drag source offers. | `expect drag "card" has "text/plain" == "Soup"` |
| `expect sound has "<path>" [CLAUSE]…`, `expect sound missing "<path>" [CLAUSE]…` | Whether one sound since launch or the last `reload` matches every clause: `at MS`, `ends MS`, `gain N`, `playbackRate N`, `pan N` or `by` and how it ended. That is `end` (it plays out), `group` or `cut` (a later sound of its group ends it after or before it starts), `stop` or `cancelled` (it is stopped after or before it starts), `edit` (the sequence changed before it starts) or `clock` (the MIDI clock that the sequence follows moved it or started again). Times are milliseconds on the test's clock. A loop has ended only once it is stopped or cut. `gain`, `playbackRate` and `pan` are the values last set. `exact test` runs it without a host, as does `exact verify` when the app reads neither `exactTransport()` nor `exactMIDI()`. [Nothing is heard](#check-a-sound). | `expect sound has "assets/kick.wav" at 0 gain 0.8 by end` |
| `expect midi sent "<output>" BYTE… [at MS]`, `expect midi missing "<output>" BYTE… [at MS]` | Whether a `sequence` has queued this message since launch or the last `reload`, due at MS on the test's clock if given. | `expect midi sent "synth" 90 3c 64 at 500` |
| `expect wakelock held`, `expect wakelock released` | Whether a displayed element asks to keep the screen on. | `expect wakelock held` |
| `expect refusal "<mutation>"` | A send to this mutation failed since launch or the last such check. | `expect refusal "saved"` |
| `expect no failures` | No unexpected resource or send failures and no refused commits since the last check. | `expect no failures` |
| `expect request METHOD "<url>" [JSON]`, `expect request METHOD "<url>" file "<path>" [bytes START END]` | The app released exactly this request since the last launch, input or check of this kind. With `file`, its body is the bytes of a file under the test file's directory, from `START` up to but not including `END`, or all of them. | `expect request GET "https://api.example.com/meals"` |
| `expect stored secret "<name>" none` | Check that the case's secret store lacks this declared name. | `expect stored secret "auth.token" none` |
| `expect no requests` | The app released none since then. | `expect no requests` |
| `expect fetch "<prefix>" [method METHOD] times == N` | Counts the app's matching requests. | `expect fetch "https://api.example.com/" method GET times == 1` |
| `expect fetch "<prefix>" [method METHOD] has header "<name>"` | At least one request matched and the last match carried this header. | `expect fetch "https://api.example.com/" has header "Authorization"` |

Fetch checks match a nonempty URL prefix. A method is `GET`, `POST`, `PUT`, `PATCH` or `DELETE`.
`expect fetch` counts from the first launch through reloads. It includes requests that are still
pending, requests the app cancelled and requests a fixture answered or failed. `N` is a
whole number from 0 through 4294967295. `has header` checks the last matching request
the app released, regardless of reply order, and ignores ASCII case in the name
([RFC 9110 §5.1](https://www.rfc-editor.org/rfc/rfc9110#section-5.1)). It sees only that the
field is present, and cannot compare or print the value.

The address in `answer fetch`, `fail fetch`, `pass fetch`, `defer fetch`,
`release fetch`, `expect fetch` and `expect request` can start with `{env:NAME}`, as in
`expect request GET "{env:API_BASE_URL}/menu"`. List the name in `env` in
`app.json` without `launch: true`, and set it to an absolute HTTP(S) API base in
the environment, `.env.local` or `.env`. The rest of the address is joined to that
base as an endpoint's path is joined to its `api` group's `url`.

### Check a sound

`expect sound` reads what the app asked a player to do, so the test makes no noise. One sound
has to match every clause of the line:

```contract-test
test "a second hit cuts the first":
  tap "kick"
  clock +20
  tap "kick"
  expect sound has "assets/kick.wav" at 0 ends 20 by group
  expect sound has "assets/kick.wav" at 20 by end
```

A sound that `setSounds` slows or speeds up ends later or earlier, and `ends` follows it. While
a change still glides, `gain`, `playbackRate` and `pan` already read as its target. The path has to
be one that the app declares with `sound`.

### Compare with an earlier box

`expect layout` cannot measure a node that another route covers or that has left the screen.
Remember its box first, then name it on either side of a later check:

```contract-test
test "The next screen keeps the safe area":
  remember layout "guide" as safe
  tap "next"
  expect layout "toolbar" right <= layout safe right
  expect layout "toolbar" top == layout safe top + 8 within 0.5
```

The remembered box keeps its position and size in viewport points, and its text baseline if it
has one. Navigation, `resize` and `reload` do not change it. Use each name for one box in a test.
A check that names a box not yet remembered in its test is a syntax error. The test fails at
`remember layout` if the node has no box or is already covered. This works in `exact test`,
`exact test web` and `exact verify`.

### Steps that need a host

Use `exact test web` or [`exact test windows`](../../../docs/site/pages/testing.md) to compare two
regions of the presented page in one test.
Here the stage stays mounted while a drawing replaces the input.

```contract-test
test "The label stays in place" on web:
  expect text "words" == "Hi"
  remember screenshot "stage" at 96 88 size 120 40 as typed
  type "words" key "Enter"
  expect tree missing "words"
  expect screenshot "stage" at 96 88 size 120 40 matches typed within 2
```

`at X Y` gives nonnegative offsets from the top left of the target’s bounding box.
`size WIDTH HEIGHT` gives positive dimensions. Use whole CSS pixels. The browser
runs at 1×. A Windows app runs at the scale of the display, and the comparison covers each
physical pixel. Both round the crop’s origin to the nearest pixel. Keep both the
requested and rounded regions inside the visible part of the target. For a box
at a fractional position or a display at a fractional scale, leave a pixel of space at each edge.
Give the first crop a unique name with `as NAME`.
`matches NAME` compares an equally sized crop with that earlier one pixel by pixel.
Optional `within N` permits a difference of up to N in each 8-bit channel, from 0
(the default) through 255. It never shifts the images to improve the match.
The hostless commands report the test as `unknown`.

`exact test web` also runs these steps. It sends them as the browser's own input, so an
element that is covered or has `pointer-events: none` fails the step. The message names the
element that takes the pointer instead. `hover`, `dblclick`, `modifiers`, `copy` and `cut`
first scroll to the element as a person can. Before the other forms, use `scroll` to bring an
element into view. `exact test` and `exact verify` report the test as `unknown`.

| Form | Rule | Example |
| --- | --- | --- |
| `tap "<id>" at X Y` | Presses at a point from the node's top left. The press goes to the control at that point. | `tap "map" at 20 40` |
| `tap "<id>" modifiers "<keys>"` | Presses with keys held. Join `Alt`, `Control`, `Meta` and `Shift` with `+`. | `tap "row" modifiers "Shift+Meta"` |
| `tap "<id>" hover`, `tap "<id>" dblclick` | Moves the pointer over the node, or double-clicks it. The pointer stays there until the next pointer step. | `tap "row" dblclick` |
| `tap "<id>" wheel DX DY` | Turns the wheel over the node, in points. The view scrolls at once. | `tap "feed" wheel 0 240` |
| `tap "<id>" into "<key>"` | Brings the row with this key of a virtualized list into view. | `tap "feed" into "row-90"` |
| `tap "<id>" history N` | Moves through the browser’s history by a nonzero signed 32-bit integer. | `tap "app" history -1` |
| `tap "<id>" dragenter OFFER…`, `tap "<id>" drop OFFER… [refused]` | Holds an offer over the node, or drops it there. An offer is `text "<text>"`, `url "<url>"`, `file "<path>"` or `item "<type>" "<data>"`. A path starts at the test file's directory and stays inside it. `refused` passes only if the node declines the offer. | `tap "inbox" drop file "note.txt" text "Soup"` |
| `tap "<id>" drag DX DY [OPTION]… [then DX DY [OPTION]…]…` | A drag of up to eight moves by one finger, or by the left button with `mouse`. | `tap "card" drag 0 120 press 500 over 300 then 40 0 hold 100` |
| `tap "<id>" drag to "<id>" [at X Y] [OPTION]…` | Drags to the middle of another node, or to a point from its top left. | `tap "card" drag to "bin" at 10 10 mouse` |
| `tap "<id>" pinch SCALE [at X Y]` | Two fingers land around the node's middle or the point, move until their distance is `SCALE` times what it was, and lift. They spread as far as the visible part of the node allows. | `tap "photo" pinch 2 at 10 10` |
| `type "<id>" key "<key>" down`, `type "<id>" key "<key>" up`, `type "<id>" key "<key>" for MS` | Sends one half of a key press or holds the key. `down` and `for` need the focus in the node. A held key does not repeat. | `type "game" key "ArrowLeft" for 200` |
| `type "<id>" copy`, `type "<id>" cut` | Selects the node's text, then copies or cuts it. | `type "draft" copy` |

`at`, `modifiers`, `hover`, `dblclick`, `wheel` and `pinch` can end with `expect refusal`.

A drag's options are `mouse`, `from X Y`, `press MS` and `into keyboard`, once each in the
first move, and `over MS`, `hold MS` and `during "<op>"…` once in each move.

`during` comes last in its move. Its checks run when the pointer arrives, before `hold` and
before it lifts. In a browser it takes `clock data`, `clock settle`, `clock +MS` and up to 32 of
`expect state`, `expect tree` and `expect text`. After a failed check the drag still ends and the
test goes on. The grammar also accepts `tree`, `layout`, `state`, `logs` and `screenshot`, which
no command runs.

```contract-test
test "The card follows the finger" on web:
  tap "card" drag 40 0 during "expect state left == 40" then -40 0
  expect state left == 0
```

`into keyboard` is for a finger that ends on the software keyboard, so `mouse` cannot stand with
it. The focus must be in a text field, and the drag can end below the page. The test's browser
shows no keyboard, so the page keeps its size.

In a browser the times in a drag or in `for` pass both for the person and on the page's
clock, up to 20,000 milliseconds each. A finger's drag scrolls the page unless the node sets
`touch-action`.

The remaining forms parse, but no command runs them. `exact test` reports a
test as `unknown` before launch if it has an `on` list, a gesture listed below or a
held key or key phase. The other forms below fail when the test reaches
them. `exact verify`, `exact test ios` and `exact test web` report unsupported steps as `unknown`.

`mediasession` can end with `expect refusal`.

| Form | Rule | Example |
| --- | --- | --- |
| `seed N` | Sets `exactTime().seed` at launch to a whole number from 0 through 4294967295. | `seed 7` |
| `fresh ["<path>"]` | Empties the development data service at launch and loads rows from the file if given. | `fresh "seed.json"` |
| `tap "<id>" mediasession "<action>" [SECONDS]` | Sends `play`, `pause`, `seekbackward`, `seekforward`, `seekto`, `previoustrack`, `nexttrack` or `stop`. Only the seeks take seconds, and `seekto` needs them. | `tap "player" mediasession "seekto" 600` |
| `clock MS` | Moves the clock to this reading. | `clock 5000` |
| `clock held [RESOURCE]… [BOUND]` | Waits in real time for the replies to held requests, 20 s unless a bound in `s` or `ms` follows. | `clock held meals 5s` |
| `authorize`, `authorize cancel` | Completes or cancels a sign-in that is waiting. | `authorize cancel` |
| `await keyboard overlap`, `await keyboard no overlap` | Waits for the device's keyboard to cover the app or leave it. | `await keyboard overlap` |
| `close` | Presses the window's close button. | `close` |
| `screenshot "<file>"` | Saves the screen. | `screenshot "meals.png"` |
| `expect mediasession FIELD == "<value>"`, `expect mediasession owner == none` | `owner`, `title`, `artist`, `album`, `artwork` or `playbackState`. | `expect mediasession title == "Soup song"` |
| `expect mediasession has "<action>"`, `expect mediasession missing "<action>"` | Whether the app offers the action. | `expect mediasession has "nexttrack"` |

`perf` counts the work of the steps indented under it. The `expect perf` lines after the
block compare counts with `==` or `<=`. Follow `query` with a resource name. Follow `built`
or `evaluated` with a `testId` or component name in quotes.

```contract-test
test "one more meal builds one row":
  perf
    tap "add"
    clock data
  expect perf query meals == 1
  expect perf built "MealRow" <= 1
  expect perf evaluated "total" <= 1
```

Keep launch lines and other `perf` blocks outside the block. It also excludes `rotate`,
`fold`, `await keyboard`, `clock +MS real`, `clock held` and `clock until`.

### Properties

A property states what should hold across runs. Write it at the top level of
`app.test.contract` and indent its lines beneath it. Names refer to the root component.

| Form | When its lines are checked | Example |
| --- | --- | --- |
| `always "<name>":` | After each step. | `always "the count is positive":` |
| `after "<action>" "<name>":` | After this action commits and its continuations land. | `after "add" "adding counts one more":` |
| `after clock "<name>":` | After each clock step. | `after clock "time adds no meal":` |
| `never refuses "<action>"` | It has no lines. The action is never refused. | `never refuses "reset"` |

| Line | Rule | Example |
| --- | --- | --- |
| `expect state NAME == VALUE`, `expect state NAME in VALUE…`, `expect state NAME >= NUMBER`, `expect state NAME <= NUMBER` | A root state or derive, without fields or indexes. A value is a number, a string, `true`, `false`, `none` or `[]`. After `in`, `some` stands for any present value. | `expect state result in none some` |
| `expect state NAME whole` | A whole number. | `expect state count whole` |
| `expect state NAME stays VALUE` | Once the state has this value, it keeps it. Use only in `always`. | `expect state ready stays true` |
| `expect state NAME == old`, `expect state NAME == old + NUMBER`, `expect state NAME == not old` | Compares with the value before the step. Use `-` to subtract. These forms require `after`. | `expect state count == old + 1` |
| `expect EXPRESSION` | A Contract expression that is true. In `after`, `old(NAME)` is the value before the step. | `expect count > old(count)` |
| `only writes NAME…`, `writes none` | Limits the root states and mutations the step may write. Requires `after`. | `only writes count total` |
| `command NAME [VALUE]…` | Checks that the step issued this host command. Requires `after`. | `command focus "draft"` |

`contract verify` checks all property forms in `app.test.contract`. In that file,
`exact verify` selects a property if it has at least one line and every line is
`only writes`, `writes none` or `expect EXPRESSION`. It skips the entire property if
even one line uses `expect state` or `command`. It also skips `never refuses`.

You can also write a property inside a component. Names in its `expect EXPRESSION` lines
then refer to that component. With these lines, `after "<action>"` follows the
component's own action, even if another component has an action with the same name:

```contract
component Counter:
  state count = 0
  action add:
    count = count + 1
  after "add" "adding counts one more":
    expect count == old(count) + 1
  view:
    button `Add ${count}` press=add
```

If the app uses the component more than once, or repeats it with `for`, its `always`,
`after "<action>"` and `after clock` properties can be `unknown`. Use the component once,
or move the state, actions and property to a component that is used once.

`only writes` and `writes none` check the root component's action, even when you write
them inside another component. Write these properties in the root component or in
`app.test.contract`.

Only `exact verify` considers properties inside a component. All forms of
`exact test` skip properties.

`exact verify` reports `unknown` when it cannot establish a claim. In either place, a
comparison with a written enum case, such as `expect mode != Mode.Dark`, can be
`unknown`, including when the property reads it through a derive. String enums compare as
strings and, in `after`, `expect mode != old(mode)` compares two values of the state
`mode`; neither has this limit.
