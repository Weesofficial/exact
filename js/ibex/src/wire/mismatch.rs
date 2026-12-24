//! Say which value of a reply does not have its declared shape. Nothing here runs for a
//! reply that fits. The text names types and never quotes the returned value.
use super::{CellHeader, CellKind, JsValue, ReplyDecodeErr, Vm};
use std::fmt;

#[derive(Debug)]
pub(crate) struct Mismatch {
    /// Field names and list indexes leading to the value, as in `rows[1].price`.
    path: String,
    detail: String,
}

/// A longer path keeps its inner end. Field names have no limit of their own.
const PATH_BYTES: usize = 256;

impl Mismatch {
    pub(super) fn new(detail: impl Into<String>) -> Self {
        Self {
            path: String::new(),
            detail: detail.into(),
        }
    }

    fn within(mut self, step: &str) -> Self {
        if self.path.starts_with('…') {
            return self;
        }
        if !self.path.is_empty() && !self.path.starts_with('[') {
            self.path.insert(0, '.');
        }
        let fits = self.path.len() + step.len() <= PATH_BYTES;
        self.path.insert_str(0, if fits { step } else { "…" });
        self
    }
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.path.is_empty() {
            write!(f, "{}: ", self.path)?;
        }
        f.write_str(&self.detail)
    }
}

impl From<Mismatch> for ReplyDecodeErr {
    fn from(mismatch: Mismatch) -> Self {
        Self::Shape(mismatch)
    }
}

impl ReplyDecodeErr {
    pub(super) fn in_field(self, name: &str) -> Self {
        match self {
            Self::Shape(mismatch) => mismatch.within(name).into(),
            fault => fault,
        }
    }

    pub(super) fn in_item(self, index: usize) -> Self {
        match self {
            Self::Shape(mismatch) => mismatch.within(&format!("[{index}]")).into(),
            fault => fault,
        }
    }
}

pub(super) fn expected(vm: &Vm, declared: &str, got: JsValue) -> ReplyDecodeErr {
    Mismatch::new(format!("expected {declared}, got {}", kind(vm, got))).into()
}

fn kind(vm: &Vm, val: JsValue) -> &'static str {
    match val.as_f64() {
        Some(n) if n.is_finite() => return "a number",
        Some(n) if n.is_nan() => return "the non-finite number NaN",
        Some(n) if n > 0.0 => return "the non-finite number Infinity",
        Some(_) => return "the non-finite number -Infinity",
        None => {}
    }
    if val.is_undefined() {
        return "undefined";
    } else if val.is_null() {
        return "null";
    } else if val.is_bool() {
        return "a bool";
    } else if val.is_string() {
        return "a string";
    } else if val.is_bigint() {
        return "a bigint";
    } else if val.is_symbol() {
        return "a symbol";
    }
    let header = val
        .as_ptr()
        .map(|ptr| unsafe { *(vm.heap.ptr_to_raw(ptr) as *const CellHeader) });
    match header.and_then(|header| header.kind()) {
        Some(CellKind::Array) => "an array",
        Some(CellKind::Closure | CellKind::NativeFn) => "a function",
        Some(CellKind::Promise) => "a Promise",
        Some(CellKind::Map) => "a Map",
        Some(CellKind::Set) => "a Set",
        Some(CellKind::ArrayBuffer) => "an ArrayBuffer",
        Some(CellKind::TypedArray) => "a typed array",
        Some(CellKind::Object | CellKind::Proxy) => "an object",
        _ => "a built-in object",
    }
}
