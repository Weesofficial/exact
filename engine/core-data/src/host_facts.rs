//! Synchronous host-owned fact resources (`exactTime`, `exactDelivery`, `exactActivities`,
//! and `exactSurface(name)`). Linked via `SourceLinks::with_host_facts()` so products that
//! declare none pay zero bytes.
use super::{viewport::project_record, *};
use alloc::borrow::Cow;
use exact_core_eval::native_props::json_string;
use exact_plan::{page::Page, Opcode, ResourcesRow, StrId};

const MAX_JSON_DEPTH: usize = 32;

/// Maximum surface record payload accepted on the host boundary (16 MiB, matching `MAX_HOST_WORK_BYTES`).
pub const MAX_SURFACE_BYTES: usize = 16 * 1024 * 1024;

fn is_surface(plan: &Plan, row: &ResourcesRow, name: &str) -> bool {
    row.each.len == 0
        && plan.str(row.source) == "exactSurface"
        && surface_name(plan, row) == Some(name)
}

/// Whether `plan` declares at least one `exactSurface(name)` resource reading `name`.
pub fn plan_reads_surface(plan: &Plan, name: &str) -> bool {
    plan.resources.iter().any(|row| is_surface(plan, row, name))
}

/// Validate a surface JSON payload against every `exactSurface(name)` resource in `plan`.
/// Refuses oversize payloads, malformed JSON, duplicate JSON object keys, and schema mismatches.
pub fn validate_surface_record(plan: &Plan, name: &str, text: &str) -> bool {
    if text.len() > MAX_SURFACE_BYTES {
        return false;
    }
    let mut last_ty = None;
    for row in &plan.resources {
        if is_surface(plan, row, name) && last_ty != Some(row.ty) {
            if plan.type_(row.ty).kind != TypeKind::Record
                || JsonReader::run(plan, Some(row.ty), text, None, false).is_none()
            {
                return false;
            }
            last_ty = Some(row.ty);
        }
    }
    last_ty.is_some() || JsonReader::run(plan, None, text, None, false).is_some()
}

/// Wire order for the generated Swift check status and the Contract projection.
pub const DELIVERY_CHECK_STATES: [&str; 5] = ["idle", "checking", "current", "selected", "failed"];

/// Only the installed binary can supply these fields across bundle updates.
pub fn reads_bundle_version(plan: &Plan) -> bool {
    plan.resources.iter().any(|row| {
        plan.str(row.source) == "exactDelivery"
            && ["version", "buildNumber"]
                .iter()
                .any(|name| plan.field_index(row.ty, name).is_some())
    })
}

/// Host-supplied delivery metadata observed by `exactDelivery()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryFacts {
    pub stream: String,
    pub seq: u64,
    pub embedded_seq: u64,
    pub staged: bool,
    /// Only a host with a known binary flavor can supply this fact (LLP 1172.014 E8).
    pub production: Option<bool>,
    pub check_status: u8,
    pub sunset: String,
    pub interpreted: Vec<String>,
    pub compatibility_id: String,
    pub version: String,
    pub build_number: String,
}

impl Default for DeliveryFacts {
    fn default() -> Self {
        Self {
            stream: "embedded".into(),
            seq: 0,
            embedded_seq: 0,
            staged: false,
            production: cfg!(target_os = "ios").then_some(!cfg!(exact_ios_development)),
            check_status: 0,
            sunset: String::new(),
            interpreted: Vec::new(),
            compatibility_id: String::new(),
            version: String::new(),
            build_number: String::new(),
        }
    }
}

/// Host-supplied wall time, locale/place, delivery, activities, and surface records.
#[derive(Clone, Debug, PartialEq)]
pub struct HostFacts {
    pub epoch_at_zero: f64,
    pub utc_offset: f64,
    pub locale: String,
    pub format_locale: String,
    /// Device preferences in order. Hosts with one language supply only `locale`.
    #[cfg(any(not(exact_core_product), exact_localized))]
    pub preferred_languages: Vec<String>,
    pub resolved_locale: String,
    pub time_zone: String,
    pub seed: f64,
    pub delivery: DeliveryFacts,
    pub activities_linked: bool,
    /// Only a subscribed host supplies this field. A baked page has focus.
    pub window_page: Option<Page>,
    /// Fixed before opening the route, including the root's initial tasks.
    #[cfg(any(exact_host_appkit, not(exact_core_product)))]
    pub window_name: Option<String>,
    pub activities_json: Option<String>,
    pub surfaces: BTreeMap<String, String>,
}

impl Default for HostFacts {
    fn default() -> Self {
        Self {
            epoch_at_zero: 0.0,
            utc_offset: 0.0,
            locale: "en-US".into(),
            format_locale: String::new(),
            #[cfg(any(not(exact_core_product), exact_localized))]
            preferred_languages: Vec::new(),
            resolved_locale: "en-US".into(),
            time_zone: "UTC".into(),
            seed: 0.0,
            delivery: DeliveryFacts::default(),
            activities_linked: false,
            window_page: None,
            #[cfg(any(exact_host_appkit, not(exact_core_product)))]
            window_name: None,
            activities_json: None,
            surfaces: BTreeMap::new(),
        }
    }
}

pub type Project = fn(&Plan, &ResourcesRow, &HostFacts) -> Option<Value>;

/// Whether `source` is a host-owned resource projected by [`project`].
pub fn is_host_resource(source: &str) -> bool {
    matches!(
        source,
        "exactTime" | "exactDelivery" | "exactActivities" | "exactSurface" | "exactPage"
    )
}

/// The sole string-literal argument of `exactSurface("name")`.
pub use literal_target as surface_name;

/// The sole string-literal argument of a host reader.
pub fn literal_target<'a>(plan: &'a Plan, row: &ResourcesRow) -> Option<&'a str> {
    if row.args.len != 1 {
        return None;
    }
    let code = plan.code_at(plan.arg(row.args.iter().next()?).expr);
    if code.len() != 6 || code[0] != Opcode::Str as u8 || code[5] != Opcode::Return as u8 {
        return None;
    }
    Some(plan.str(StrId(u32::from_le_bytes(code[1..5].try_into().ok()?))))
}

/// Project one host-owned resource row against `facts`.
pub fn project(plan: &Plan, row: &ResourcesRow, facts: &HostFacts) -> Option<Value> {
    if row.each.len != 0 {
        return None;
    }
    match plan.str(row.source) {
        "exactTime" if row.args.len == 0 => project_time(plan, row.ty, facts),
        "exactDelivery" if row.args.len == 0 => project_delivery(plan, row.ty, &facts.delivery),
        "exactActivities" if row.args.len == 0 => project_activities(plan, row.ty, facts),
        "exactSurface" => {
            let name = surface_name(plan, row)?;
            project_surface(plan, row.ty, facts.surfaces.get(name).map(String::as_str))
        }
        _ => None,
    }
}

fn project_time(plan: &Plan, ty: TypesId, facts: &HostFacts) -> Option<Value> {
    let format_locale = if facts.format_locale.is_empty() {
        &facts.locale
    } else {
        &facts.format_locale
    };
    project_record::<16>(plan, ty, |name, _| {
        Some(match name {
            "epochAtZero" => Value::Number(facts.epoch_at_zero),
            "utcOffset" => Value::Number(facts.utc_offset),
            "locale" => Value::str(&facts.locale),
            "formatLocale" => Value::str(format_locale),
            "resolvedLocale" => Value::str(&facts.resolved_locale),
            "timeZone" => Value::str(&facts.time_zone),
            "seed" => Value::Number(facts.seed),
            _ => return None,
        })
    })
}

/// Select only what changes when a live window goes into the background: a subscription,
/// or `live` sources, which stop asking there.
pub fn reads_window_visibility(plan: &Plan) -> bool {
    if plan.has_live_sources() {
        return true;
    }
    let visible = Page::default();
    let hidden = Page {
        hidden: true,
        has_focus: false,
        ..visible
    };
    plan.resources
        .iter()
        .any(|row| reads_window(plan, row, Some((visible, hidden))))
}

/// At link time select any window field. At delivery refresh only the rows
/// whose declared fields changed, without allocating the strings they project.
pub fn reads_window(plan: &Plan, row: &ResourcesRow, change: Option<(Page, Page)>) -> bool {
    plan.str(row.source) == exact_plan::page::SOURCE
        && plan
            .type_(row.ty)
            .fields
            .iter()
            .any(|i| match plan.str(plan.field(i).name) {
                "hasFocus" => change.is_none_or(|(a, b)| a.has_focus != b.has_focus),
                "visibilityState" => change.is_none_or(|(a, b)| a.hidden != b.hidden),
                "persisted" => change.is_none_or(|(a, b)| a.persisted != b.persisted),
                "restores" => change.is_none_or(|(a, b)| a.restores != b.restores),
                _ => false,
            })
}

pub fn project_with_page(plan: &Plan, row: &ResourcesRow, facts: &HostFacts) -> Option<Value> {
    if plan.str(row.source) != exact_plan::page::SOURCE {
        return project(plan, row, facts);
    }
    project_page(plan, row, facts)
}

/// Use the same host selection for the page fact and the share command.
pub const NATIVE_SHARE: bool = cfg!(all(
    not(exact_core_no_std),
    any(exact_host_appkit, target_os = "ios")
));

pub fn project_page(plan: &Plan, row: &ResourcesRow, facts: &HostFacts) -> Option<Value> {
    if plan.str(row.source) != exact_plan::page::SOURCE || row.args.len != 0 || row.each.len != 0 {
        return None;
    }
    let page = facts.window_page.unwrap_or_default();
    let window_name = if cfg!(exact_host_appkit) { "main" } else { "" };
    #[cfg(any(exact_host_appkit, not(exact_core_product)))]
    let window_name = facts.window_name.as_deref().unwrap_or(window_name);
    project_record::<16>(plan, row.ty, |name, _| {
        Some(match name {
            "name" => Value::str(window_name),
            "canShare" if NATIVE_SHARE => Value::Bool(true),
            "platform" => Value::str(
                plan.page_platform()
                    .unwrap_or(exact_plan::page::HOST_PLATFORM),
            ),
            _ => page.field(name)?,
        })
    })
}

pub const PRODUCTION: &str = "production";

fn project_delivery(plan: &Plan, ty: TypesId, d: &DeliveryFacts) -> Option<Value> {
    project_record::<16>(plan, ty, |name, _| {
        Some(match name {
            "stream" => Value::str(&d.stream),
            "seq" => Value::Number(d.seq as f64),
            "embeddedSeq" => Value::Number(d.embedded_seq as f64),
            "staged" => Value::Bool(d.staged),
            PRODUCTION => Value::Bool(d.production?),
            #[cfg(any(not(exact_core_product), exact_delivery_check))]
            "checkStatus" => Value::str(DELIVERY_CHECK_STATES.get(d.check_status as usize)?),
            "sunset" => Value::str(&d.sunset),
            "interpreted" => Value::list(d.interpreted.iter().map(|s| Value::str(s)).collect()),
            "compatibilityId" => Value::str(&d.compatibility_id),
            "version" => Value::str(&d.version),
            "buildNumber" => Value::str(&d.build_number),
            _ => return None,
        })
    })
}

fn project_activities(plan: &Plan, ty: TypesId, facts: &HostFacts) -> Option<Value> {
    let text = facts
        .activities_json
        .as_deref()
        .unwrap_or(r#"{"activities":[],"frequentPushesEnabled":false}"#);
    JsonReader::run(plan, Some(ty), text, Some(facts.activities_linked), true)
}

fn project_surface(plan: &Plan, ty: TypesId, text: Option<&str>) -> Option<Value> {
    if plan.type_(ty).kind != TypeKind::Record {
        return None;
    }
    match text {
        None => zero(plan, ty),
        Some(text) => JsonReader::run(plan, Some(ty), text, None, true),
    }
}

struct JsonReader<'a> {
    plan: &'a Plan,
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    /// Activity records require every field. Only the host supplies root linkage.
    linked: Option<bool>,
    build: bool,
    scratch: String,
    items: Vec<Value>,
}

impl<'a> JsonReader<'a> {
    fn run(
        plan: &'a Plan,
        ty: Option<TypesId>,
        text: &'a str,
        linked: Option<bool>,
        build: bool,
    ) -> Option<Value> {
        let mut r = Self {
            plan,
            text,
            bytes: text.as_bytes(),
            at: 0,
            linked,
            build,
            scratch: String::new(),
            items: Vec::new(),
        };
        r.ws();
        if r.peek()? != b'{' {
            return None;
        }
        let val = r.value(ty, 0, 0)?;
        r.ws();
        (r.at == r.bytes.len()).then_some(val)
    }
    fn ws(&mut self) {
        while self.at < self.bytes.len()
            && matches!(self.bytes[self.at], b' ' | b'\t' | b'\n' | b'\r')
        {
            self.at += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }
    fn lit(&mut self, s: &[u8]) -> Option<()> {
        self.bytes[self.at..]
            .starts_with(s)
            .then(|| self.at += s.len())
    }
    fn more(&mut self, close: u8) -> Option<bool> {
        self.ws();
        let b = self.peek()?;
        (b == b',' || b == close).then(|| {
            self.at += 1;
            b == b','
        })
    }
    fn keep(&self, f: impl FnOnce() -> Value) -> Value {
        if self.build {
            f()
        } else {
            Value::Unit
        }
    }
    fn value(
        &mut self,
        ty: Option<TypesId>,
        json_depth: usize,
        type_depth: usize,
    ) -> Option<Value> {
        if json_depth > MAX_JSON_DEPTH || type_depth > MAX_JSON_DEPTH {
            return None;
        }
        self.ws();
        let row = ty.map(|t| self.plan.type_(t));
        match (row.map(|r| r.kind), self.peek()?) {
            (Some(TypeKind::Option), b'n') => self.lit(b"null").map(|()| Value::NONE),
            (Some(TypeKind::Option), _) => self
                .value(Some(row?.elem?), json_depth, type_depth + 1)
                .map(|v| self.keep(|| Value::some(v))),
            (None | Some(TypeKind::Record), b'{') => self.object(ty, json_depth, type_depth),
            (None | Some(TypeKind::List), b'[') => self.array(ty, json_depth, type_depth),
            (Some(TypeKind::String), b'"') if self.build || !row?.fields.is_empty() => {
                let row = row?;
                let s = self.str_span::<true>()?.unwrap_or(&self.scratch);
                let ok = row.fields.is_empty()
                    || row
                        .fields
                        .iter()
                        .any(|f| self.plan.str(self.plan.field(f).name) == s);
                ok.then(|| self.keep(|| Value::str(s)))
            }
            (None | Some(TypeKind::String), b'"') => self.str_span::<false>().map(|_| Value::Unit),
            (None | Some(TypeKind::Number), b'-' | b'0'..=b'9') => self.number().map(Value::Number),
            (None | Some(TypeKind::Bool), b't') => self.lit(b"true").map(|()| Value::Bool(true)),
            (None | Some(TypeKind::Bool), b'f') => self.lit(b"false").map(|()| Value::Bool(false)),
            (None | Some(TypeKind::Unit), b'n') => self.lit(b"null").map(|()| Value::Unit),
            _ => None,
        }
    }
    fn array(
        &mut self,
        ty: Option<TypesId>,
        json_depth: usize,
        type_depth: usize,
    ) -> Option<Value> {
        let base = self.items.len();
        let elem = match ty {
            Some(t) => Some(self.plan.type_(t).elem?),
            None => None,
        };
        self.at += 1;
        self.ws();
        let mut count = 0usize;
        if self.peek() == Some(b']') {
            self.at += 1;
        } else {
            loop {
                let v = self.value(elem, json_depth + 1, type_depth + 1)?;
                count += 1;
                if self.build && ty.is_some() {
                    self.items.push(v);
                }
                if !self.more(b']')? {
                    break;
                }
            }
        }
        let Some(ty) = ty else {
            return Some(Value::Unit);
        };
        if self.plan.list_length_violation(ty, count).is_some() {
            return None;
        }
        Some(if self.build {
            Value::List(exact_plan::Items::from(self.items.drain(base..)))
        } else {
            Value::Unit
        })
    }
    fn object(
        &mut self,
        ty: Option<TypesId>,
        json_depth: usize,
        type_depth: usize,
    ) -> Option<Value> {
        let base = self.items.len();
        let fields = ty.map_or(&[][..], |t| {
            let range = self.plan.type_(t).fields;
            &self.plan.fields[range.start as usize..][..range.len as usize]
        });
        if self.build && !fields.is_empty() {
            self.items.resize(base + fields.len(), Value::Unit);
        }
        let mut hint = 0usize;
        let find_field = |key: &str, hint: &mut usize| -> Option<usize> {
            let pos = match fields.get(*hint) {
                Some(f) if self.plan.str(f.name) == key => *hint,
                _ => fields.iter().position(|f| self.plan.str(f.name) == key)?,
            };
            *hint = pos + 1;
            Some(pos)
        };
        let linked = self
            .linked
            .filter(|_| json_depth == 0)
            .and_then(|val| find_field("linked", &mut 0).map(|i| (i, val)));
        if let Some((i, val)) = linked {
            if self.plan.type_(fields[i].ty).kind != TypeKind::Bool {
                return None;
            }
            if self.build {
                self.items[base + i] = Value::Bool(val);
            }
        }
        // Keep up to eight borrowed keys outside the field mask before spilling.
        let mut mask = 0u64;
        let (mut small, mut small_len) = ([""; 8], 0usize);
        let mut extras = BTreeSet::new();
        let mut seen = usize::from(linked.is_some());
        self.at += 1;
        self.ws();
        if self.peek() == Some(b'}') {
            self.at += 1;
        } else {
            loop {
                self.ws();
                let span = self.str_span::<true>()?;
                self.ws();
                self.lit(b":")?;
                let matched = find_field(span.unwrap_or(&self.scratch), &mut hint);
                if let Some(i) = matched.filter(|&i| i < 64) {
                    if mask & (1u64 << i) != 0 {
                        return None;
                    }
                    mask |= 1u64 << i;
                } else if let Some(s) =
                    span.filter(|_| extras.is_empty() && small_len < small.len())
                {
                    if small[..small_len].contains(&s) {
                        return None;
                    }
                    small[small_len] = s;
                    small_len += 1;
                } else {
                    extras.extend(small[..small_len].iter().copied().map(Cow::Borrowed));
                    small_len = 0;
                    let k = span.map_or_else(|| Cow::Owned(self.scratch.clone()), Cow::Borrowed);
                    if !extras.insert(k) {
                        return None;
                    }
                }
                if let Some(i) = matched.filter(|&i| linked.is_none_or(|(slot, _)| slot != i)) {
                    seen += 1;
                    let value = self.value(Some(fields[i].ty), json_depth + 1, type_depth + 1)?;
                    if self.build {
                        self.items[base + i] = value;
                    }
                } else {
                    self.value(None, json_depth + 1, 0)?;
                }
                if !self.more(b'}')? {
                    break;
                }
            }
        }
        if seen < fields.len() && (self.linked.is_some() || type_depth == MAX_JSON_DEPTH) {
            return None;
        }
        if !self.build || ty.is_none() {
            return Some(Value::Unit);
        }
        if seen < fields.len() {
            for (i, field) in fields.iter().enumerate() {
                let set = if i < 64 {
                    mask & (1u64 << i) != 0
                } else {
                    let name = self.plan.str(field.name);
                    small[..small_len].contains(&name) || extras.contains(name)
                };
                if !set {
                    self.items[base + i] = zero(self.plan, field.ty)?;
                }
            }
        }
        Some(Value::Record(exact_plan::Items::from(
            self.items.drain(base..),
        )))
    }
    fn str_span<const COLLECT: bool>(&mut self) -> Option<Option<&'a str>> {
        json_string::<COLLECT>(self.text, &mut self.at, &mut self.scratch)
    }
    fn digits(&mut self) -> Option<()> {
        let s = self.at;
        while self.peek().is_some_and(|b| b.is_ascii_digit()) {
            self.at += 1;
        }
        (self.at > s).then_some(())
    }
    fn number(&mut self) -> Option<f64> {
        const POW10: [f64; 23] = [
            1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15,
            1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
        ];
        let start = self.at;
        let neg = self.peek() == Some(b'-');
        self.at += usize::from(neg);
        let (mut sig, mut digits) = (0u64, 0usize);
        let mut push = |c, skip_zero: bool| {
            if skip_zero && digits == 0 && c == b'0' {
                return;
            }
            if digits < 16 {
                sig = sig * 10 + u64::from(c - b'0');
            }
            digits += 1;
        };
        match self.peek()? {
            b'0' => self.at += 1,
            b'1'..=b'9' => {
                while let Some(c @ b'0'..=b'9') = self.peek() {
                    push(c, false);
                    self.at += 1;
                }
            }
            _ => return None,
        }
        let mut frac = 0usize;
        if self.peek() == Some(b'.') {
            self.at += 1;
            while let Some(c @ b'0'..=b'9') = self.peek() {
                push(c, true);
                frac += 1;
                self.at += 1;
            }
            if frac == 0 {
                return None;
            }
        }
        let has_exp = matches!(self.peek(), Some(b'e' | b'E'));
        if has_exp {
            self.at += 1;
            self.at += usize::from(matches!(self.peek(), Some(b'+' | b'-')));
            self.digits()?;
        }
        if !has_exp && digits <= 15 && frac < POW10.len() {
            let v = (sig as f64) / POW10[frac];
            return Some(if neg { -v } else { v });
        }
        let n = self.text[start..self.at].parse::<f64>().ok()?;
        n.is_finite().then_some(n)
    }
}

#[cfg(test)]
mod tests;
