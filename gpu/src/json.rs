//! Plan values as the batch carries them: numbers, strings, booleans,
//! `null` (unit or `none`), and lists — records arrive as positional lists.

use crate::Value;

/// Parse a JSON array of values, as a `surface` op's `values`.
pub fn parse_values(text: &str) -> Result<Vec<Value>, String> {
    let mut p = Parser {
        s: text.as_bytes(),
        i: 0,
    };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.s.len() {
        return Err(format!("trailing input at {}", p.i));
    }
    match v {
        Value::List(items) => Ok(items.to_vec()),
        other => Ok(vec![other]),
    }
}

pub(crate) fn parse_bindings(text: &str) -> Result<(Option<Vec<String>>, Vec<Value>), String> {
    let mut p = Parser {
        s: text.as_bytes(),
        i: 0,
    };
    p.ws();
    if p.s.get(p.i) == Some(&b'[') {
        let values = p.array(Parser::argument)?;
        p.ws();
        if p.i != p.s.len() {
            return Err("trailing input".into());
        }
        return Ok((None, values));
    }
    if p.s.get(p.i) != Some(&b'{') {
        return parse_values(text).map(|v| (None, v));
    }
    p.i += 1;
    p.ws();
    let mut names = Vec::new();
    let mut values = Vec::new();
    if p.s.get(p.i) != Some(&b'}') {
        loop {
            let name = p.value()?;
            let Some(name) = name.as_str() else {
                return Err("expected an argument name".into());
            };
            p.ws();
            if name.is_empty() {
                return Err("empty surface argument name".into());
            }
            if names.iter().any(|n| n == name) {
                return Err(format!("duplicate surface argument `{name}`"));
            }
            if p.s.get(p.i) != Some(&b':') {
                return Err(format!("{name}: expected :"));
            }
            p.i += 1;
            p.ws();
            let value = p.argument().map_err(|e| format!("{name}: {e}"))?;
            names.push(name.to_string());
            values.push(value);
            p.ws();
            match p.s.get(p.i) {
                Some(b',') => {
                    p.i += 1;
                    p.ws();
                }
                Some(b'}') => break,
                _ => return Err("expected , or }".into()),
            }
        }
    }
    p.i += 1;
    p.ws();
    if p.i != p.s.len() {
        return Err("trailing input".into());
    }
    Ok((Some(names), values))
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }

    fn array(
        &mut self,
        item: fn(&mut Self) -> Result<Value, String>,
    ) -> Result<Vec<Value>, String> {
        self.i += 1;
        let mut items = Vec::new();
        loop {
            self.ws();
            if self.s.get(self.i) == Some(&b']') {
                // Only an empty list closes here; after a comma, a value is due.
                if !items.is_empty() {
                    return Err(format!("trailing comma at {}", self.i));
                }
                self.i += 1;
                break;
            }
            items.push(item(self)?);
            self.ws();
            match self.s.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    break;
                }
                _ => return Err(format!("expected , or ] at {}", self.i)),
            }
        }
        Ok(items)
    }

    fn argument(&mut self) -> Result<Value, String> {
        if self.s.get(self.i) != Some(&b'{') {
            return self.value();
        }
        self.i += 1;
        self.ws();
        if self.value()?.as_str() != Some("color") {
            return Err("expected a colour argument".into());
        }
        self.ws();
        if self.s.get(self.i) != Some(&b':') {
            return Err("color: expected :".into());
        }
        self.i += 1;
        self.ws();
        let Value::List(rgba) = self.value()? else {
            return Err("color: expected RGBA".into());
        };
        self.ws();
        if self.s.get(self.i) != Some(&b'}') {
            return Err("color: expected }".into());
        }
        self.i += 1;
        let value = Value::Record(rgba);
        color(&value, "color").map_err(|e| e.0)?;
        Ok(value)
    }

    fn value(&mut self) -> Result<Value, String> {
        match self.s.get(self.i) {
            None => Err("unexpected end".into()),
            Some(b'[') => Ok(Value::list(self.array(Self::value)?)),
            Some(b'"') => {
                self.i += 1;
                let mut out = String::new();
                loop {
                    let Some(&c) = self.s.get(self.i) else {
                        return Err("unterminated string".into());
                    };
                    self.i += 1;
                    match c {
                        b'"' => break,
                        b'\\' => {
                            let Some(&e) = self.s.get(self.i) else {
                                return Err("bad escape".into());
                            };
                            self.i += 1;
                            match e {
                                b'"' => out.push('"'),
                                b'\\' => out.push('\\'),
                                b'/' => out.push('/'),
                                b'b' => out.push('\u{8}'),
                                b'f' => out.push('\u{c}'),
                                b'n' => out.push('\n'),
                                b'r' => out.push('\r'),
                                b't' => out.push('\t'),
                                b'u' => {
                                    let hex = self
                                        .s
                                        .get(self.i..self.i + 4)
                                        .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
                                        .ok_or("bad \\u")?;
                                    self.i += 4;
                                    let code = u32::from_str_radix(
                                        std::str::from_utf8(hex).map_err(|_| "bad \\u")?,
                                        16,
                                    )
                                    .map_err(|_| "bad \\u")?;
                                    let code = if (0xd800..=0xdbff).contains(&code) {
                                        if self.s.get(self.i..self.i + 2) != Some(b"\\u") {
                                            return Err("bad surrogate pair".into());
                                        }
                                        self.i += 2;
                                        let hex = self
                                            .s
                                            .get(self.i..self.i + 4)
                                            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
                                            .ok_or("bad surrogate pair")?;
                                        self.i += 4;
                                        let low = u32::from_str_radix(
                                            std::str::from_utf8(hex)
                                                .map_err(|_| "bad surrogate pair")?,
                                            16,
                                        )
                                        .map_err(|_| "bad surrogate pair")?;
                                        if !(0xdc00..=0xdfff).contains(&low) {
                                            return Err("bad surrogate pair".into());
                                        }
                                        0x10000 + ((code - 0xd800) << 10) + low - 0xdc00
                                    } else {
                                        code
                                    };
                                    out.push(char::from_u32(code).ok_or("bad Unicode scalar")?);
                                }
                                _ => return Err("bad escape".into()),
                            }
                        }
                        0..=31 => return Err("unescaped control character".into()),
                        _ => {
                            // Copy one UTF-8 sequence.
                            let start = self.i - 1;
                            let len = utf8_len(c);
                            let end = (start + len).min(self.s.len());
                            out.push_str(
                                std::str::from_utf8(&self.s[start..end])
                                    .map_err(|_| "bad utf-8")?,
                            );
                            self.i = end;
                        }
                    }
                }
                Ok(Value::str(&out))
            }
            Some(b't') if self.s[self.i..].starts_with(b"true") => {
                self.i += 4;
                Ok(Value::Bool(true))
            }
            Some(b'f') if self.s[self.i..].starts_with(b"false") => {
                self.i += 5;
                Ok(Value::Bool(false))
            }
            Some(b'n') if self.s[self.i..].starts_with(b"null") => {
                self.i += 4;
                Ok(Value::Unit)
            }
            Some(_) => {
                let start = self.i;
                while self.i < self.s.len()
                    && matches!(
                        self.s[self.i],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.i += 1;
                }
                let text = std::str::from_utf8(&self.s[start..self.i]).map_err(|_| "bad number")?;
                let digits = text.strip_prefix('-').unwrap_or(text);
                let mantissa = digits.split(['e', 'E']).next().unwrap_or("");
                let integer = mantissa.split('.').next().unwrap_or("");
                if integer.is_empty()
                    || !integer.bytes().all(|b| b.is_ascii_digit())
                    || (integer.len() > 1 && integer.starts_with('0'))
                    || mantissa.ends_with('.')
                {
                    return Err(format!("bad number `{text}`"));
                }
                text.parse::<f64>()
                    .map(Value::Number)
                    .map_err(|_| format!("bad number `{text}`"))
            }
        }
    }
}

fn utf8_len(first: u8) -> usize {
    match first {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}

/// A list's items, or an error naming the input.
pub fn list(v: &Value, what: &str) -> Result<Vec<Value>, crate::SurfaceError> {
    match v {
        Value::List(items) | Value::Record(items) => Ok(items.to_vec()),
        _ => Err(crate::SurfaceError(format!("{what}: expected a list"))),
    }
}

/// A number, or an error naming the input.
pub fn number(v: &Value, what: &str) -> Result<f64, crate::SurfaceError> {
    match v {
        Value::Number(n) => Ok(*n),
        _ => Err(crate::SurfaceError(format!("{what}: expected a number"))),
    }
}

/// A colour input's straight red, green, blue and alpha in extended linear sRGB.
pub fn color(v: &Value, what: &str) -> Result<[f32; 4], crate::SurfaceError> {
    color_components(v)
        .ok_or_else(|| crate::SurfaceError(format!("{what}: expected a colour input")))
}

pub(crate) fn color_components(v: &Value) -> Option<[f32; 4]> {
    if let Value::Record(fields) = v {
        if let [Value::Number(r), Value::Number(g), Value::Number(b), Value::Number(a)] =
            fields.as_ref()
        {
            let rgba = [*r as f32, *g as f32, *b as f32, *a as f32];
            if rgba.iter().all(|v| v.is_finite()) && (0.0..=1.0).contains(a) {
                return Some(rgba);
            }
        }
    }
    None
}

/// A string, or an error naming the input.
pub fn text(v: &Value, what: &str) -> Result<String, crate::SurfaceError> {
    v.as_str()
        .map(str::to_string)
        .ok_or_else(|| crate::SurfaceError(format!("{what}: expected a string")))
}

/// Parse a single device event; every refusal names the event or its field.
pub fn parse_input(text: &str) -> Result<crate::InputEvent, String> {
    use crate::{InputEvent, PointerKind, PointerPhase, SensorKind};
    let parse = || -> Result<_, String> {
        let mut p = Parser {
            s: text.as_bytes(),
            i: 0,
        };
        p.ws();
        if p.s.get(p.i) != Some(&b'{') {
            return Err("expected an object".into());
        }
        p.i += 1;
        p.ws();
        let mut fields = std::collections::HashMap::new();
        if p.s.get(p.i) != Some(&b'}') {
            loop {
                if p.s.get(p.i) != Some(&b'"') {
                    return Err("expected a field name".into());
                }
                let name = p.value()?;
                let name = name.as_str().expect("a quoted field name").to_string();
                p.ws();
                if p.s.get(p.i) != Some(&b':') {
                    return Err(format!("{name}: expected :"));
                }
                p.i += 1;
                p.ws();
                // A pad's buttons and axes and a sensor's values are the only lists.
                if matches!(p.s.get(p.i), Some(b'{'))
                    || (p.s.get(p.i) == Some(&b'[')
                        && !matches!(name.as_str(), "buttons" | "axes" | "values"))
                {
                    return Err(format!("{name}: expected a scalar"));
                }
                let value = p.value().map_err(|e| format!("{name}: {e}"))?;
                if fields.insert(name.to_string(), value).is_some() {
                    return Err(format!("{name}: duplicate field"));
                }
                p.ws();
                match p.s.get(p.i) {
                    Some(b',') => {
                        p.i += 1;
                        p.ws();
                    }
                    Some(b'}') => break,
                    _ => return Err("expected , or }".into()),
                }
            }
        }
        p.i += 1;
        p.ws();
        if p.i != p.s.len() {
            return Err("trailing input".into());
        }
        let string = |name: &str| match fields.get(name).and_then(Value::as_str) {
            Some(s) => Ok(s.to_string()),
            None => Err(format!("{name}: expected a string")),
        };
        let boolean = |name: &str| match fields.get(name) {
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(format!("{name}: expected a boolean")),
        };
        // A modifier a host does not send was not held.
        let held = |name: &str| match fields.get(name) {
            None => Ok(false),
            Some(_) => boolean(name),
        };
        let number = |name: &str| match fields.get(name) {
            Some(Value::Number(n)) if n.is_finite() => Ok(*n),
            _ => Err(format!("{name}: expected a finite number")),
        };
        let point = |name: &str| {
            let n = number(name)? as f32;
            if n.is_finite() {
                Ok(n)
            } else {
                Err(format!("{name}: outside point range"))
            }
        };
        let unsigned = |name: &str| {
            let n = number(name)?;
            if (0.0..=u32::MAX as f64).contains(&n) && n.fract() == 0.0 {
                Ok(n as u32)
            } else {
                Err(format!("{name}: expected a u32"))
            }
        };
        let values = |name: &str, low: f64, out: &mut [f32]| match fields.get(name) {
            Some(Value::List(items)) if items.len() == out.len() => {
                for (slot, item) in out.iter_mut().zip(items.iter()) {
                    match item {
                        Value::Number(n) if (low..=1.0).contains(n) => *slot = *n as f32,
                        _ => return Err(format!("{name}: expected numbers in [{low}, 1]")),
                    }
                }
                Ok(())
            }
            _ => Err(format!("{name}: expected {} numbers", out.len())),
        };
        let sensor = || {
            let name = string("sensor")?;
            SensorKind::from_name(&name).ok_or_else(|| format!("sensor: unknown `{name}`"))
        };
        let at_ms = number("at")?;
        Ok(match string("t")?.as_str() {
            "key" => InputEvent::Key {
                code: string("code")?,
                key: string("key")?,
                down: boolean("down")?,
                repeat: boolean("repeat")?,
                at_ms,
            },
            "pointer" => InputEvent::Pointer {
                id: unsigned("id")?,
                phase: match string("phase")?.as_str() {
                    "down" => PointerPhase::Down,
                    "move" => PointerPhase::Move,
                    "up" => PointerPhase::Up,
                    "cancel" => PointerPhase::Cancel,
                    other => return Err(format!("phase: unknown `{other}`")),
                },
                x: point("x")?,
                y: point("y")?,
                dx: point("dx")?,
                dy: point("dy")?,
                kind: match string("kind")?.as_str() {
                    "mouse" => PointerKind::Mouse,
                    "touch" => PointerKind::Touch,
                    "pen" => PointerKind::Pen,
                    other => return Err(format!("kind: unknown `{other}`")),
                },
                buttons: unsigned("buttons")?,
                shift_key: held("shiftKey")?,
                ctrl_key: held("ctrlKey")?,
                alt_key: held("altKey")?,
                meta_key: held("metaKey")?,
                at_ms,
            },
            "control" => InputEvent::Control {
                name: string("name")?,
                id: unsigned("id")?,
                phase: match string("phase")?.as_str() {
                    "down" => PointerPhase::Down,
                    "move" => PointerPhase::Move,
                    "up" => PointerPhase::Up,
                    "cancel" => PointerPhase::Cancel,
                    other => return Err(format!("phase: unknown `{other}`")),
                },
                x: point("x")?,
                y: point("y")?,
                at_ms,
            },
            "wheel" => InputEvent::Wheel {
                dx: point("dx")?,
                dy: point("dy")?,
                x: point("x")?,
                y: point("y")?,
                shift_key: held("shiftKey")?,
                ctrl_key: held("ctrlKey")?,
                alt_key: held("altKey")?,
                meta_key: held("metaKey")?,
                at_ms,
            },
            "pad" => {
                let (mut buttons, mut axes) = ([0f32; 17], [0f32; 4]);
                values("buttons", 0., &mut buttons)?;
                values("axes", -1., &mut axes)?;
                InputEvent::Pad {
                    index: unsigned("index")?,
                    connected: boolean("connected")?,
                    standard: boolean("standard")?,
                    buttons,
                    axes,
                    at_ms,
                }
            }
            "blur" => InputEvent::Blur { at_ms },
            "message" => InputEvent::Message {
                text: string("text")?,
                at_ms,
            },
            "sensor" => {
                let mut values = [0f32; 4];
                match fields.get("values") {
                    Some(Value::List(items)) if items.len() == 4 => {
                        for (slot, item) in values.iter_mut().zip(items.iter()) {
                            match item {
                                Value::Number(n) if (*n as f32).is_finite() => *slot = *n as f32,
                                _ => return Err("values: expected 4 finite numbers".into()),
                            }
                        }
                    }
                    _ => return Err("values: expected 4 finite numbers".into()),
                }
                InputEvent::Sensor {
                    sensor: sensor()?,
                    values,
                    dropped: match fields.contains_key("dropped") {
                        true => unsigned("dropped")?,
                        false => 0,
                    },
                    at_ms,
                }
            }
            "sensorEnded" => InputEvent::SensorEnded {
                sensor: sensor()?,
                at_ms,
            },
            other => return Err(format!("t: unknown `{other}`")),
        })
    };
    parse().map_err(|e| format!("input: {e}"))
}

/// Encode posted strings as a JSON array, preserving every character.
pub fn strings(values: &[String]) -> String {
    let mut out = String::from("[");
    for (i, value) in values.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        out.push('"');
        for c in value.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\0'..='\u{1f}' => {
                    use std::fmt::Write;
                    write!(out, "\\u{:04x}", c as u32).expect("string write");
                }
                _ => out.push(c),
            }
        }
        out.push('"');
    }
    out.push(']');
    out
}

#[cfg(test)]
mod color_tests {
    use super::*;

    #[test]
    fn only_a_tagged_argument_is_a_colour() {
        let (_, v) =
            parse_bindings(r#"[{"color":[1.2,-0.1,0,0.5]},[1,0,0,1],[[1,0,0,1]],"ink"]"#).unwrap();
        assert_eq!(color(&v[0], "ink").unwrap(), [1.2, -0.1, 0.0, 0.5]);
        for other in &v[1..] {
            assert!(color(other, "ink").is_err());
        }
        let (keys, v) =
            parse_bindings(r#"{"color":[1,0,0,1],"fill":{"color":[0,1,0,1]}}"#).unwrap();
        assert_eq!(keys.unwrap(), ["color", "fill"]);
        assert!(color(&v[0], "color").is_err());
        assert_eq!(color(&v[1], "fill").unwrap(), [0., 1., 0., 1.]);
        for bad in [
            r#"[{"color":[0,0,0,2]}]"#,
            r#"[{"color":[0,0,0]}]"#,
            r#"[{"color":[0,0,0,1],"extra":0}]"#,
        ] {
            assert!(parse_bindings(bad).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod grammar_tests {
    use super::*;

    /// A list ends at its last value, as an object does: JSON has no
    /// trailing comma.
    #[test]
    fn a_trailing_comma_in_a_list_is_refused() {
        assert_eq!(parse_values("[]").unwrap(), vec![]);
        assert_eq!(parse_values("[ 1 , 2 ]").unwrap().len(), 2);
        for bad in ["[1,]", "[1, ]", "[[1,],2]", "[,]"] {
            assert!(parse_values(bad).is_err(), "{bad}");
            assert!(parse_bindings(bad).is_err(), "{bad}");
        }
        assert!(parse_bindings(r#"{"a":[1,]}"#).is_err());
        let buttons = ["0"; 17].join(",");
        let pad = |list: &str| {
            format!(
                r#"{{"t":"pad","index":0,"connected":true,"standard":true,"buttons":[{list}],"axes":[0,0,0,0],"at":1}}"#
            )
        };
        assert!(parse_input(&pad(&buttons)).is_ok());
        assert!(parse_input(&pad(&format!("{buttons},"))).is_err());
    }
}

#[cfg(test)]
mod escape_tests {
    use super::*;

    /// `\u` takes exactly four hex digits, in a pair's low half too: a sign
    /// is not a digit, though `from_str_radix` reads one.
    #[test]
    fn a_unicode_escape_is_four_hex_digits() {
        assert_eq!(parse_values(r#"["\u0041"]"#).unwrap(), [Value::str("A")]);
        assert_eq!(
            parse_values(r#"["\ud83d\ude00"]"#).unwrap(),
            [Value::str("\u{1f600}")]
        );
        for bad in [
            r#"["\u+041"]"#,
            r#"["\u-041"]"#,
            r#"["\ud83d\u+e00"]"#,
            r#"["\u004"]"#,
        ] {
            assert!(parse_values(bad).is_err(), "{bad}");
        }
    }
}
