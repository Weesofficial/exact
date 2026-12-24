//! The linked capability `format`: `formatDate`, `formatDay`, `formatNumber`,
//! `toFixed` and `formatDecimal` (LLP 1102 §3.2, decided (c)).
//!
//! @ref LLP 1054.000.003 D2 (dates), D3 (compact numbers), D7 (bounded
//! input), D8 (linked by use, the router's way); LLP 1116 D8 (decimal,
//! currency and percent numbers); LLP 1116.020 D8 (a day's label)
//!
//! An empty tag uses the built-in US English rules. Each generated step
//! selects one formatter so a plain clock links no catalog data.

use alloc::{borrow::ToOwned, format, string::String};
mod locale;

use core::fmt::Write;
use exact_num::date::{civil, MONTHS, WEEKDAYS};
use exact_num::Piece;
use exact_plan::{Plan, Stdlib, Value};
use exact_stdlib::time::{iso_day, wall_ms};

/// A `format` entry's value; `None` when `f` is not one, or its arguments
/// don't fit it (a style the compiler would have refused). A localized
/// entry's last argument is the format locale: `""` (or none) is `en-US`,
/// else a table of `plan` whose format data it reads.
#[inline(always)]
pub fn formatting(f: Stdlib, args: &[Value], plan: &Plan) -> Option<Value> {
    if f.localized() {
        let locale = match args.get(f.arity() - 1) {
            Some(v) => v.as_str()?,
            None => "",
        };
        if !locale.is_empty() {
            // A plain clock must not pull the catalog reader into its product.
            if cfg!(all(exact_core_product, not(exact_localized))) {
                return None;
            }
            let (data, cycle) = plan.format_data(locale)?;
            return locale::formatting(f, args, data, cycle);
        }
    }
    match f {
        Stdlib::FormatTime => {
            let two_digit = match style(args, 2)? {
                "short" => false,
                "2-digit" => true,
                _ => return None,
            };
            Some(Value::str(&exact_stdlib::time::format_time(
                num(args, 0)?,
                num(args, 1)?,
                two_digit,
            )))
        }
        Stdlib::FormatDate => format_date(args),
        Stdlib::FormatDay => format_day(args),
        Stdlib::FormatNumber => format_number(args),
        Stdlib::ToFixed => fixed(args),
        Stdlib::FormatDecimal => decimal(args),
        _ => None,
    }
}

fn num(args: &[Value], i: usize) -> Option<f64> {
    args.get(i).and_then(Value::as_number)
}

fn style(args: &[Value], i: usize) -> Option<&str> {
    args.get(i).and_then(Value::as_str)
}

/// `formatDate(input, utcOffset, style)` in `en-US`. Each `en-US` entry is its own
/// function, so a product that calls one links that one.
pub(super) fn format_date(args: &[Value]) -> Option<Value> {
    let style = match style(args, 2)? {
        "medium" => Style::Medium,
        "month-year" => Style::MonthYear,
        "month-day" => Style::MonthDay,
        "iso" => Style::Iso,
        "weekday" => Style::Weekday,
        "weekday-narrow" => Style::WeekdayNarrow,
        _ => return None,
    };
    Some(match date_wall(args.first()?, num(args, 1)?) {
        Some(wall) => Value::str(&date(wall, style)),
        None => Value::str(""),
    })
}

/// `formatDay(then, now, utcOffset, mode)` in `en-US`.
pub(super) fn format_day(args: &[Value]) -> Option<Value> {
    let mode = match style(args, 3)? {
        "day" => DayMode::Day,
        "day-time" => DayMode::DayTime,
        "list" => DayMode::List,
        "section" => DayMode::Section,
        _ => return None,
    };
    Some(day_label(num(args, 0)?, num(args, 1)?, num(args, 2)?, mode))
}

/// `formatNumber(n, style, code or digits)` in `en-US`.
pub(super) fn format_number(args: &[Value]) -> Option<Value> {
    let n = num(args, 0)?;
    match (style(args, 1)?, num(args, 2)) {
        ("compact", _) => Some(compact(n)),
        (s @ ("decimal" | "percent"), Some(d)) => styled(n, s, "", Some(digits(d, 100)? as usize)),
        (s, _) => styled(n, s, style(args, 2).unwrap_or(""), None),
    }
}

/// `toFixed(x, digits)`.
pub(super) fn fixed(args: &[Value]) -> Option<Value> {
    Some(to_fixed(num(args, 0)?, digits(num(args, 1)?, 100)?))
}

/// `formatDecimal(units, digits)`.
pub(super) fn decimal(args: &[Value]) -> Option<Value> {
    Some(format_decimal(num(args, 0)?, digits(num(args, 1)?, 20)?))
}

/// A timestamp's shifted wall time, or a day key's midnight without a zone
/// shift. Both keep the formatters' offset and year bounds.
fn date_wall(input: &Value, offset: f64) -> Option<f64> {
    if let Some(epoch) = input.as_number() {
        return wall_ms(epoch, offset);
    }
    wall_ms(0.0, offset)?;
    let days = iso_day(input.as_str()?)?;
    Some(days as f64 * 86_400_000.0)
}

/// A `formatDate` style.
#[derive(Clone, Copy, PartialEq)]
enum Style {
    Medium,
    MonthYear,
    MonthDay,
    Iso,
    Weekday,
    WeekdayNarrow,
}

/// `Sep 26, 2026` (`{ dateStyle: "medium" }`), `September 2026`
/// (`{ month: "long", year: "numeric" }`), `Sep 26` (`{ month: "short", day:
/// "numeric" }`) or `2026-09-26` (LLP 1102 §3.4: the
/// date part of `toISOString`) of a wall time in range. `en-US`'s short months are the first three letters of
/// the long ones.
fn date(wall: f64, style: Style) -> String {
    let days = day_index(wall);
    if matches!(style, Style::Weekday | Style::WeekdayNarrow) {
        let name = WEEKDAYS[(days + 4).rem_euclid(7) as usize];
        return if style == Style::Weekday {
            name
        } else {
            &name[..1]
        }
        .to_owned();
    }
    let (year, month, day) = civil(days);
    let mut out = String::with_capacity(16);
    if style == Style::Iso {
        // `wall_ms` admits years 1–9999 only (D7), so four digits always.
        write!(out, "{year:04}-{month:02}-{day:02}").unwrap();
        return out;
    }
    let name = MONTHS[month as usize - 1];
    if style == Style::MonthYear {
        out.push_str(name);
    } else {
        out.push_str(&name[..3]);
        out.push(' ');
        day.push_to(&mut out);
        if style == Style::MonthDay {
            return out;
        }
        out.push(',');
    }
    out.push(' ');
    year.push_to(&mut out);
    out
}

/// A `formatDay` mode.
#[derive(Clone, Copy, PartialEq)]
enum DayMode {
    Day,
    DayTime,
    List,
    Section,
}

/// `formatDay(thenMs, nowMs, utcOffset, mode)` (LLP 1116.020 D8): `then`'s
/// day counted from `now`'s in the offset's calendar days, as Foundation's
/// relative date formatting (`doesRelativeDateFormatting`) and Mail's list
/// name them in `en-US`:
///
/// - `Day`: `Today`, `Yesterday`, `Tomorrow`, else the medium date;
/// - `DayTime`: that, ` at `, and the short time (`Oct 11, 2026 at 4:42 PM`);
/// - `List`: the short time today, `Yesterday`, the weekday two to six days
///   back (seven back is today's weekday, so a date), else `M/D/YY`, as
///   `{ dateStyle: "short" }` prints it, a later day's too;
/// - `Section`: a chat's day separator: `Today`,
///   `Yesterday`, `Tomorrow`, the weekday two to six days either side, else
///   the weekday, month and day (`Thu, Oct 15`), with the year when it is
///   not `now`'s (`Sun, May 4, 2025`).
///
/// `""` when either instant is invalid (D7).
fn day_label(then: f64, now: f64, offset: f64, mode: DayMode) -> Value {
    let (Some(wall), Some(today)) = (wall_ms(then, offset), wall_ms(now, offset)) else {
        return Value::str("");
    };
    let (days, today_days) = (day_index(wall), day_index(today));
    let apart = days - today_days;
    let time = || exact_stdlib::time::format_time(then, offset, false);
    let weekday = || WEEKDAYS[(days + 4).rem_euclid(7) as usize];
    if mode == DayMode::List {
        return match apart {
            0 => Value::str(&time()),
            -1 => Value::str("Yesterday"),
            -6..=-2 => Value::str(weekday()),
            _ => {
                let (year, month, day) = civil(days);
                let mut out = String::with_capacity(8);
                month.push_to(&mut out);
                out.push('/');
                day.push_to(&mut out);
                out.push('/');
                let yy = year.rem_euclid(100) as u8;
                out.push(char::from(b'0' + yy / 10));
                out.push(char::from(b'0' + yy % 10));
                Value::str(&out)
            }
        };
    }
    let mut out = match apart {
        0 => "Today".to_owned(),
        -1 => "Yesterday".to_owned(),
        1 => "Tomorrow".to_owned(),
        -6..=6 if mode == DayMode::Section => return Value::str(weekday()),
        _ if mode == DayMode::Section => {
            let (year, month, day) = civil(days);
            let mut out = String::with_capacity(20);
            out.push_str(&weekday()[..3]);
            out.push_str(", ");
            out.push_str(&MONTHS[month as usize - 1][..3]);
            out.push(' ');
            day.push_to(&mut out);
            if year != civil(today_days).0 {
                out.push_str(", ");
                year.push_to(&mut out);
            }
            out
        }
        _ => date(wall, Style::Medium),
    };
    if mode == DayMode::DayTime {
        out.push_str(" at ");
        out.push_str(&time());
    }
    Value::str(&out)
}

fn day_index(wall: f64) -> i64 {
    crate::float::floor(wall / 86_400_000.) as i64
}

// Carry, largest finite f64, percent shift, fraction and first discarded digit.
const DECIMAL_CAPACITY: usize = 1 + 309 + 2 + 100 + 1;

struct Decimal {
    bytes: [u8; DECIMAL_CAPACITY],
    end: usize,
    point: Option<usize>,
}

impl Write for Decimal {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for byte in s.bytes() {
            if byte == b'.' {
                self.point = Some(self.end);
            } else {
                self.bytes[self.end] = byte;
                self.end += 1;
            }
        }
        Ok(())
    }
}

impl Decimal {
    const EMPTY: Self = Self {
        bytes: [b'0'; DECIMAL_CAPACITY],
        end: 1,
        point: None,
    };

    /// Compact notation truncates the shortest decimal. A value below one
    /// has no integer digits when choosing the magnitude and precision.
    fn shortest(&mut self, n: f64) -> (usize, &[u8]) {
        write!(self, "{}", exact_num::Shortest(n.abs())).unwrap();
        let start = if self.bytes[1] == b'0' { 2 } else { 1 };
        (
            self.point.unwrap_or(self.end) - start,
            &self.bytes[start..self.end],
        )
    }

    /// Keep the even shortest spelling on a tie, then round half away
    /// from zero at the requested precision. Slot zero absorbs any carry.
    fn rounded(&mut self, n: f64, shift: usize, min: usize, max: usize) -> (&[u8], &[u8]) {
        let x = n.abs();
        let mut exponent = 0i32;
        if (1e-6..1e21).contains(&x) || x == 0. {
            write!(self, "{}", exact_num::Shortest(x)).unwrap();
        }
        // As in exact_num::push_js, fewer than 16 digits cannot tie.
        if self.end == 1 || self.end - 1 >= 16 {
            *self = Self::EMPTY;
            let text = exact_num::js(x);
            if let Some((mantissa, exp)) = text.split_once('e') {
                exponent = exp.parse().unwrap();
                // Leave the leading fractional zeros in place for negative exponents.
                self.end += (-exponent).max(0) as usize;
                self.write_str(mantissa).unwrap();
            } else {
                self.write_str(&text).unwrap();
            }
        }
        let point = self.point.unwrap_or(self.end) as i32 + exponent;
        let point = usize::try_from(point).unwrap() + shift;
        let cut = point + max;
        let digits = &mut self.bytes;
        if digits[cut] >= b'5' {
            let i = digits[..cut].iter().rposition(|&d| d != b'9').unwrap();
            digits[i] += 1;
            digits[i + 1..cut].fill(b'0');
        }
        let first = digits[..point]
            .iter()
            .position(|&d| d != b'0')
            .unwrap_or(point - 1);
        let frac = &digits[point..cut];
        (&digits[first..point], trim_fraction(frac, min))
    }
}

fn trim_fraction(frac: &[u8], min: usize) -> &[u8] {
    let kept = frac.iter().rposition(|&d| d != b'0').map_or(0, |i| i + 1);
    &frac[..kept.max(min)]
}

fn compact_parts(digits: &[u8], cut: usize) -> (&[u8], &[u8]) {
    let (int, frac) = digits.split_at(cut);
    let places = match int.len() {
        0 => frac.iter().position(|&d| d != b'0').unwrap_or(frac.len()) + 2,
        1 => 1,
        _ => 0,
    };
    let kept = trim_fraction(&frac[..places.min(frac.len())], 0);
    (if int.is_empty() { b"0" } else { int }, kept)
}

/// `Intl.NumberFormat("en-US", { notation: "compact", roundingMode: "trunc",
/// signDisplay: "negative" })`, from the value's shortest decimal digits as
/// ICU reads them: `1.2K`, `999K`, `0.29`, `-1.2K`, `0` for `-0`, `10,000T`.
///
/// - The suffix is chosen from the unrounded magnitude: K from 10³, M from
///   10⁶, B from 10⁹, T from 10¹² and for everything above.
/// - Compact's default precision keeps every integer digit and, below 10,
///   two significant digits; truncation never carries, so the suffix stands.
/// - Grouping is `min2`: only an integer part of five digits or more.
/// - A non-finite value is `""` (Intl prints `NaN` and `∞`; D7).
fn compact(n: f64) -> Value {
    if !n.is_finite() {
        return Value::str("");
    }
    if n == 0.0 {
        return Value::str("0");
    }
    let mut decimal = Decimal::EMPTY;
    let (len, digits) = decimal.shortest(n);
    let scale = (len.saturating_sub(1) / 3).min(4);
    let (int, kept) = compact_parts(digits, len - 3 * scale);
    let mut out = String::with_capacity(int.len() + kept.len() + 8);
    if n < 0.0 {
        out.push('-');
    }
    grouped_number(&mut out, int, kept, 5);
    if scale > 0 {
        out.push(['K', 'M', 'B', 'T'][scale - 1]);
    }
    Value::str(&out)
}

/// The ISO 4217 codes `formatNumber(n, "currency", code)` takes (LLP 1116
/// D8), each with its `en-US` symbol and fraction digits, as Bun 1.4.2's
/// `Intl.NumberFormat("en-US", { style: "currency", currency })` (ICU 78.1)
/// prints them. A symbol that ends in a letter is set apart from the number
/// by a no-break space (`CHF 5.00`), as ICU's currency spacing does.
const CURRENCIES: [(&str, &str, u32); 24] = [
    ("USD", "$", 2),
    ("EUR", "€", 2),
    ("GBP", "£", 2),
    ("JPY", "¥", 0),
    ("CNY", "CN¥", 2),
    ("INR", "₹", 2),
    ("CAD", "CA$", 2),
    ("AUD", "A$", 2),
    ("NZD", "NZ$", 2),
    ("HKD", "HK$", 2),
    ("SGD", "SGD", 2),
    ("CHF", "CHF", 2),
    ("SEK", "SEK", 2),
    ("NOK", "NOK", 2),
    ("DKK", "DKK", 2),
    ("PLN", "PLN", 2),
    ("MXN", "MX$", 2),
    ("BRL", "R$", 2),
    ("KRW", "₩", 0),
    ("ZAR", "ZAR", 2),
    ("TWD", "NT$", 2),
    ("ILS", "₪", 2),
    ("PHP", "₱", 2),
    ("VND", "₫", 0),
];

fn grouped_number(out: &mut String, int: &[u8], frac: &[u8], minimum: usize) {
    for (i, &d) in int.iter().enumerate() {
        if int.len() >= minimum && i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(char::from(d));
    }
    if !frac.is_empty() {
        out.push('.');
        out.push_str(core::str::from_utf8(frac).unwrap());
    }
}

/// `formatNumber(n, "decimal" | "currency" | "percent")` (LLP 1116 D8):
/// `Intl.NumberFormat("en-US")` with `{}`, `{ style: "currency", currency }`
/// or `{ style: "percent" }`, from the value's shortest decimal digits as
/// ICU reads them ([`Decimal::rounded`]: `1.005` is `$1.01`, where `toFixed` says
/// `1.00`):
///
/// - `decimal` keeps at most three fraction digits, `currency` exactly the
///   code's, `percent` none after moving the point two places right.
///   Explicit digits override the decimal and percent defaults.
/// - the cut rounds half away from zero (`halfExpand`), and may carry into
///   a new integer digit (`999.9995` is `1,000`);
/// - the integer part is grouped by threes from four digits;
/// - a negative value, `-0` and one that rounds to zero included, is signed
///   before the symbol: `-0`, `-$5.00`, `-0%`;
/// - a non-finite value is `""`, as every format's is (D7).
///
/// `None` for a style or code the compiler would have refused.
fn styled(n: f64, style: &str, code: &str, digits: Option<usize>) -> Option<Value> {
    let (symbol, min, max, shift) = match style {
        "decimal" => match digits {
            Some(d) => ("", d, d, 0),
            None => ("", 0, 3, 0),
        },
        "percent" => ("", digits.unwrap_or(0), digits.unwrap_or(0), 2),
        "currency" => {
            let &(_, symbol, digits) = CURRENCIES.iter().find(|c| c.0 == code)?;
            (symbol, digits as usize, digits as usize, 0)
        }
        _ => return None,
    };
    if !n.is_finite() {
        return Some(Value::str(""));
    }
    let mut decimal = Decimal::EMPTY;
    let (int, frac) = decimal.rounded(n, shift, min, max);
    let mut out = String::with_capacity(int.len() * 4 / 3 + frac.len() + 8);
    if n.is_sign_negative() {
        out.push('-');
    }
    out.push_str(symbol);
    if symbol.ends_with(|c: char| c.is_ascii_alphabetic()) {
        out.push('\u{a0}');
    }
    grouped_number(&mut out, int, frac, 4);
    if style == "percent" {
        out.push('%');
    }
    Some(Value::str(&out))
}

/// A digits argument the compiler admitted (a whole-number literal up to
/// `max`); `None` for any other, as for a style it would have refused.
fn digits(d: f64, max: u32) -> Option<u32> {
    ((0.0..=f64::from(max)).contains(&d) && f64::from(d as u32) == d).then_some(d as u32)
}

/// JavaScript's `Number.prototype.toFixed(digits)` (ECMA-262 §21.1.3.3), on
/// the exact binary value: the integer `n` nearest `|x| × 10^digits`, the
/// larger of two (a tie away from zero), so `1.005` at 2 is `1.00`; the
/// sign of any `x < 0` (`-0.001` is `-0.00`, `-0` is `0.00`); `|x| ≥ 10^21`
/// as `toString` prints it. A non-finite `x` is `""` (D7), where JavaScript
/// prints `NaN` or `Infinity`.
fn to_fixed(x: f64, digits: u32) -> Value {
    if !x.is_finite() {
        return Value::str("");
    }
    if x.abs() >= 1e21 {
        return Value::str(&exact_num::js(x));
    }
    let x = if x == 0.0 { 0.0 } else { x };
    let mut out = format!("{}", exact_num::Fixed(x, digits as usize));
    // Fixed rounds ties to even. A normal magnitude is m × 2^(exp − 1075).
    // After scaling by 10^digits, exactly one remaining denominator bit
    // means a tie. Subnormals cannot tie at the supported 0 to 100 places.
    let bits = x.abs().to_bits();
    let exp = (bits >> 52) as u32;
    let m = (bits & ((1 << 52) - 1)) | (1 << 52);
    let zeros = m.trailing_zeros();
    // The odd numerator keeps its low two bits since 5^digits ≡ 1 mod 4.
    // A remainder of 1 means Fixed chose the lower, even neighbour. Its
    // final digit can increase by one without a carry.
    if exp + zeros + digits == 1074 && (m >> zeros) % 4 == 1 {
        let last = out.pop().unwrap();
        out.push(char::from(last as u8 + 1));
    }
    Value::str(&out)
}

/// `formatDecimal(units, digits)` (LLP 1102 §3.2): the integer `units` of a
/// smallest unit as a decimal with `digits` places, exactly; `-0` is `0`;
/// `""` for a count that is not an integer or not finite.
fn format_decimal(units: f64, digits: u32) -> Value {
    if !units.is_finite() || crate::float::trunc(units) != units {
        return Value::str("");
    }
    // Whole units are exact at zero places, even above the exponential notation threshold.
    let magnitude = format!("{}", exact_num::Fixed(units.abs(), 0));
    let mut out = String::new();
    if units < 0.0 {
        out.push('-');
    }
    push_places(&magnitude, digits, &mut out);
    Value::str(&out)
}

/// The digits of an integer `n` read as `n / 10^places`: at least one digit
/// before the point, `places` after it, no point for none.
fn push_places(digits: &str, places: u32, out: &mut String) {
    let places = places as usize;
    let pad = (places + 1).saturating_sub(digits.len());
    let padded: String = core::iter::repeat_n('0', pad)
        .chain(digits.chars())
        .collect();
    let (int, frac) = padded.split_at(padded.len() - places);
    out.push_str(int);
    if places > 0 {
        out.push('.');
        out.push_str(frac);
    }
}
