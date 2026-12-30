//! The Rust interface of a provider that a session's worker runs, for every host that links one.
use super::*;

/// The host in a refusal, and whether its calls carry bytes, and optional arguments and lists.
#[derive(Clone, Copy)]
pub(super) struct Host {
    pub name: &'static str,
    pub bytes: bool,
    pub nested: bool,
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl Host {
    /// Whether a provider can answer with `ty`, or have it in a record.
    fn carries(self, ty: &TypeRef) -> bool {
        match innermost(ty) {
            TypeRef::Bytes { .. } => self.bytes,
            TypeRef::Bool
            | TypeRef::Id { .. }
            | TypeRef::String { .. }
            | TypeRef::Float { .. }
            | TypeRef::Named { .. } => true,
            _ => false,
        }
    }

    /// The expression that reads an argument of type `ty` from the JSON value `v`.
    fn read(self, enums: &[EnumDecl], ty: &TypeRef) -> Option<String> {
        Some(match ty {
            TypeRef::Bool => "v.as_bool()".into(),
            TypeRef::Float { .. } => "v.as_f64()".into(),
            TypeRef::Id { entity } => {
                format!("v.as_str().map(|id| {}(id.to_owned()))", id_type(entity))
            }
            TypeRef::String { .. } => "v.as_str().map(str::to_owned)".into(),
            TypeRef::Named { name } if enums.iter().any(|e| e.name == *name) => {
                format!("{}::from_json(v)", rust(name))
            }
            TypeRef::Bytes { .. } if self.bytes => "v.to_bytes()".into(),
            TypeRef::Option { inner } if self.nested => {
                let inner = self.read(enums, inner)?;
                format!("if v.is_null() {{ Some(None) }} else {{ {inner}.map(Some) }}")
            }
            TypeRef::List { item, .. } if self.nested => {
                let item = self.read(enums, item)?;
                format!("v.as_array().and_then(|v| v.iter().map(|v| {item}).collect())")
            }
            _ => return None,
        })
    }

    /// The types to use instead of one that a refusal names.
    fn scalars(self) -> &'static str {
        match self.bytes {
            true => "bool, number, string, bytes",
            false => "bool, number, string",
        }
    }
}

fn innermost(ty: &TypeRef) -> &TypeRef {
    nested(ty).last().unwrap_or(ty)
}

/// Read and write a choice as its wire string.
pub(super) fn choices(out: &mut String, e: &EnumDecl) {
    let ty = rust(&e.name);
    let (mut read, mut write) = (String::new(), String::new());
    for member in &e.members {
        let case = rust_case(member);
        writeln!(read, "{member:?} => Some({ty}::{case}),").unwrap();
        writeln!(write, "{ty}::{case} => {member:?},").unwrap();
    }
    writeln!(
        out,
        "impl {ty} {{\n#[allow(dead_code)]\nfn from_json(v: &Json) -> ::std::option::Option<Self> {{ match v.as_str()? {{ {read}_ => None }} }}\n}}
impl ::std::convert::From<{ty}> for Json {{ fn from(choice: {ty}) -> Self {{ match choice {{ {write} }}.to_owned().into() }} }}\n"
    )
    .unwrap();
}

/// Emit `Operations` for the provider to implement, and the adapter that calls it.
pub(super) fn operations(
    host: Host,
    enums: &[EnumDecl],
    operations: &[&OperationDecl],
    streams: &[StreamDecl],
    programs: &[&str],
    images: bool,
    out: &mut String,
) -> Result<(), String> {
    let streams: BTreeSet<_> = streams.iter().map(|stream| &stream.name).collect();
    if operations.is_empty() {
        out.push_str("#[derive(Default)] pub(super) struct Provider;\n");
    } else {
        out.push_str("pub(super) use super::implementation::Provider;\n");
    }
    out.push_str("pub trait Operations: Send {\n");
    if images {
        out.push_str("const IMAGE_DECODER: Option<picture::ImageDecoder> = None;\n");
    }
    for op in operations {
        let (name, args) = (snake_ident(&op.name), rust_args(&op.name));
        let value = result(host, op)?;
        let (sender, reply) = match streams.contains(&op.name) {
            true => (format!(", sender: Sender<{value}>"), "()"),
            false => (String::new(), &*value),
        };
        writeln!(
            out,
            "fn {name}(&mut self, context: &Context, args: {args}{sender}) -> Result<{reply}, String>;"
        )
        .unwrap();
    }
    let context = if operations.is_empty() {
        "_"
    } else {
        "context"
    };
    let fields = fields_parameter(operations);
    writeln!(out, "}}\nimpl Service for Provider {{\nfn invoke(&mut self, {context}:&Context, method:&str, {fields}:&_Fields) -> Result<Json,String> {{\nmatch method {{").unwrap();
    for op in operations {
        arguments(host, enums, out, op)?;
        out.push_str("}; args.validate()?; ");
        if !programs.is_empty() {
            writeln!(out, r#"if !{programs:?}.contains(&args.command.as_str()) {{ return Err(format!("process.run does not grant {{}}",args.command)); }}"#).unwrap();
        }
        let sender = match streams.contains(&op.name) {
            true => ",context.sender()?",
            false => "",
        };
        let name = snake_ident(&op.name);
        writeln!(
            out,
            "Operations::{name}(self,context,args{sender}).map(Json::from) }}"
        )
        .unwrap();
    }
    out.push_str("_=>Err(\"unknown module method\".into()),\n}\n}\n}\n");
    Ok(())
}

/// Refuse an answer that `host` cannot carry. [`results`] checks the fields of a record.
pub(super) fn check(host: Host, operation: &str, result: &TypeRef) -> Result<(), String> {
    if host.carries(result) {
        return Ok(());
    }
    Err(format!(
        "unsupported {host} operation {operation}. Return a scalar or a record, also optional or in a list"
    ))
}

/// The Rust type that an operation answers with.
pub(super) fn result(host: Host, op: &OperationDecl) -> Result<String, String> {
    if op.result != TypeRef::Unit {
        check(host, &op.name, &op.result)?;
    }
    if !op.grants.is_empty() {
        return Err(format!(
            "unsupported {host} operation {}. Require its grants for the whole module",
            op.name
        ));
    }
    Ok(rust_type(&op.result, false))
}

/// Turn each named result into the record that the session checks.
pub(super) fn results(host: Host, schema: &ModuleSchema, out: &mut String) -> Result<(), String> {
    let mut emitted = BTreeSet::new();
    let mut types: Vec<_> = schema
        .operations
        .iter()
        .map(|op| (&op.result, &op.name))
        .collect();
    let commands = schema.views.iter().flat_map(|view| &view.commands);
    types.extend(commands.map(|command| (&command.result, &command.name)));
    let mut next = 0;
    while let Some(&(ty, operation)) = types.get(next) {
        next += 1;
        let TypeRef::Named { name } = innermost(ty) else {
            continue;
        };
        if schema.enums.iter().any(|e| e.name == *name) || !emitted.insert(name) {
            continue;
        }
        let shape = schema
            .shapes
            .iter()
            .find(|s| s.name == *name)
            .ok_or_else(|| format!("unsupported {host} result {name}"))?;
        let ty = rust(name);
        // A nested record can have the name of a trait. The 2015 edition needs std here.
        writeln!(
            out,
            "impl ::std::convert::From<{ty}> for Json {{ fn from(reply: {ty}) -> Self {{"
        )
        .unwrap();
        out.push_str("Json::Object(::std::iter::FromIterator::from_iter([\n");
        for f in &shape.fields {
            if !host.carries(&f.ty) {
                return Err(format!(
                    "unsupported {host} result field {name}.{} for {}. Use {}, Id<T> or record fields, also optional or in lists",
                    f.name, operation, host.scalars()
                ));
            }
            types.push((&f.ty, operation));
            writeln!(
                out,
                "({:?}.into(), Json::from(reply.{})),",
                f.name,
                snake_ident(&f.name)
            )
            .unwrap();
        }
        out.push_str("]))\n} }\n");
    }
    Ok(())
}

/// The name of the `&Fields` parameter whose fields the arms of [`arguments`] read.
pub(super) fn fields_parameter(operations: &[&OperationDecl]) -> &'static str {
    match operations.iter().any(|op| !op.args.is_empty()) {
        true => "fields",
        false => "_",
    }
}

/// Begin the arm that reads one operation's arguments.
pub(super) fn arguments(
    host: Host,
    enums: &[EnumDecl],
    out: &mut String,
    op: &OperationDecl,
) -> Result<(), String> {
    writeln!(
        out,
        "{:?} => {{ let args = {} {{",
        op.name,
        rust_args(&op.name)
    )
    .unwrap();
    fields(host, enums, out, &op.name, &op.args)
}

pub(super) fn fields(
    host: Host,
    enums: &[EnumDecl],
    out: &mut String,
    operation: &str,
    args: &[FieldDecl],
) -> Result<(), String> {
    for field in args {
        let Some(read) = host.read(enums, &field.ty) else {
            let nested = match host.nested {
                true => ", also optional or in a list",
                false => "",
            };
            return Err(format!(
                "unsupported {host} argument {}.{}. Use {} or Id<T>{nested}",
                operation,
                field.name,
                host.scalars()
            ));
        };
        if field.optional {
            return Err(format!(
                "optional {host} argument {}.{} is unsupported. Make it required",
                operation, field.name
            ));
        }
        writeln!(
            out,
            "{}: fields.get({:?}).and_then(|v| {}).ok_or(\"invalid module field\")?,",
            snake_ident(&field.name),
            field.name,
            read
        )
        .unwrap();
    }

    Ok(())
}
