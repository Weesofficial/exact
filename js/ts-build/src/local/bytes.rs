//! The plan's portable wire type for bytes is a padded standard base64
//! string, and an absent option is null. Generate conversions only at fields
//! whose declared type needs one. The bridge gives a host that takes arrays
//! the bytes themselves.

use exact_module_schema::{FieldDecl, ModuleSchema, OperationDecl, TypeRef};
use std::collections::BTreeSet;
use std::fmt::Write;

pub(super) struct Conversions {
    shapes: BTreeSet<String>,
    /// The shapes that hold bytes.
    carriers: BTreeSet<String>,
    needed: bool,
    /// Bytes cross as text.
    text: bool,
}

impl Conversions {
    pub(super) fn new(schema: &ModuleSchema, text: bool) -> Self {
        Self {
            shapes: closure(schema, |f, shapes| f.optional || holds(&f.ty, shapes, text)),
            carriers: closure(schema, |f, shapes| holds(&f.ty, shapes, text)),
            text,
            needed: false,
        }
    }

    /// Whether a call of the operation has bytes that cross as text.
    pub(super) fn carries(&self, op: &OperationDecl) -> bool {
        let types = op.args.iter().map(|f| &f.ty).chain([&op.result]);
        types
            .into_iter()
            .any(|t| holds(t, &self.carriers, self.text))
    }

    fn field(&self, f: &FieldDecl) -> bool {
        f.optional || self.converts(&f.ty)
    }

    fn converts(&self, t: &TypeRef) -> bool {
        holds(t, &self.shapes, self.text)
    }

    pub(super) fn emit(&self, schema: &ModuleSchema, text: &mut String) {
        if !self.needed {
            return;
        }
        for shape in schema
            .shapes
            .iter()
            .filter(|s| self.shapes.contains(&s.name))
        {
            for direction in ["encode", "decode"] {
                let body = self.record(&shape.fields, "v", direction);
                writeln!(
                    text,
                    "function ${direction}Shape{}(v:any):any {{ return {body}; }}",
                    shape.name
                )
                .unwrap();
            }
        }
    }

    pub(super) fn args(&mut self, args: &[FieldDecl]) -> String {
        if args.is_empty() {
            return "{}".to_owned();
        }
        if !args.iter().any(|f| self.field(f)) {
            return "options".to_owned();
        }
        self.needed = true;
        self.record(args, "options", "encode")
    }

    pub(super) fn reply(&mut self, t: &TypeRef, call: String) -> String {
        if !self.converts(t) {
            return call;
        }
        let value = self.value(t);
        format!("{call}.then((value:any)=>({value}))")
    }

    /// The expression that decodes `value`, which has the type `t`.
    pub(super) fn value(&mut self, t: &TypeRef) -> String {
        if !self.converts(t) {
            return "value".to_owned();
        }
        self.needed = true;
        self.expression(t, "value", "decode")
    }

    fn record(&self, fields: &[FieldDecl], value: &str, dir: &str) -> String {
        let members = fields
            .iter()
            .filter(|f| self.field(f))
            .map(|f| {
                let field = &f.name;
                let v = format!("{value}.{field}");
                let ty = present(f);
                let held = self.converts(ty).then(|| self.expression(ty, &v, dir));
                // TypeScript leaves an option out. The wire always names it.
                let absent = if dir == "encode" { "null" } else { "undefined" };
                match held {
                    Some(held) if f.optional => format!("{field}:{v}==null?{absent}:{held}"),
                    None => format!("{field}:{v}??{absent}"),
                    Some(held) => format!("{field}:{held}"),
                }
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{...{value},{members}}}")
    }

    fn expression(&self, t: &TypeRef, v: &str, dir: &str) -> String {
        match t {
            TypeRef::Bytes { .. } => format!("${dir}Bytes({v})"),
            TypeRef::Option { inner } => {
                format!("{v}==null?null:{}", self.expression(inner, v, dir))
            }
            TypeRef::List { item, .. } => format!(
                "{v}.map((item:any)=>({}))",
                self.expression(item, "item", dir)
            ),
            TypeRef::Named { name } => format!("${dir}Shape{name}({v})"),
            _ => v.to_owned(),
        }
    }
}

/// The shapes with a field that `wanted` admits, given the shapes found so far.
fn closure(
    schema: &ModuleSchema,
    wanted: impl Fn(&FieldDecl, &BTreeSet<String>) -> bool,
) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    loop {
        let count = found.len();
        for s in &schema.shapes {
            if s.fields.iter().any(|f| wanted(f, &found)) {
                found.insert(s.name.clone());
            }
        }
        if count == found.len() {
            return found;
        }
    }
}

fn holds(t: &TypeRef, shapes: &BTreeSet<String>, bytes: bool) -> bool {
    match t {
        TypeRef::Bytes { .. } => bytes,
        TypeRef::Option { inner } => holds(inner, shapes, bytes),
        TypeRef::List { item, .. } => holds(item, shapes, bytes),
        TypeRef::Named { name } => shapes.contains(name),
        _ => false,
    }
}

/// The type of a field that has a value.
pub(super) fn present(f: &FieldDecl) -> &TypeRef {
    match &f.ty {
        TypeRef::Option { inner } if f.optional => inner,
        ty => ty,
    }
}
