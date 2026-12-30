//! Typed GTK child bindings for local Linux modules (LLP 1231.000 D29).
use super::*;
use crate::local::{linux_access, LinuxAccess};
use crate::{ViewDecl, ViewReplayPolicy};

pub(super) const HOST: service::Host = service::Host {
    name: "Linux",
    bytes: false,
    nested: true,
};
/// A view's command takes scalars.
const COMMAND: service::Host = service::Host {
    nested: false,
    ..HOST
};

#[derive(Default)]
struct Commands {
    /// The variants of `Command`, and an arguments record for each command that answers.
    types: String,
    methods: String,
    dispatch: String,
}

/// The type of an answer, named from inside the module of its view.
fn answer_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Option { inner } => format!("Option<{}>", answer_type(inner)),
        TypeRef::List { item, .. } => format!("Vec<{}>", answer_type(item)),
        TypeRef::Named { .. } | TypeRef::Id { .. } => format!("super::{}", rust_type(ty, false)),
        _ => rust_type(ty, false),
    }
}

/// A command that answers has a method of its own. The others share `command`.
fn commands(view: &ViewDecl) -> Result<Commands, String> {
    if view.commands.is_empty() {
        return Ok(Commands::default());
    }
    let mut out = Commands::default();
    let mut variants = String::new();
    let mut cases = String::new();
    for cmd in &view.commands {
        let name = &cmd.name;
        if cmd.replay != ViewReplayPolicy::Once {
            return Err(format!("Linux view command {name} requires once"));
        }
        let mut fields = String::new();
        for field in &cmd.args {
            if field.name == "target" {
                return Err("view commands reserve target for the view id".into());
            }
            let visible = if cmd.answers() { "pub " } else { "" };
            let ty = rust_type(&field.ty, false);
            writeln!(fields, "{visible}{}: {ty},", snake_ident(&field.name)).unwrap();
        }
        let count = cmd.args.len();
        write!(cases, "{name:?} if fields.len() == {count} => ").unwrap();
        if cmd.answers() {
            service::check(HOST, name, &cmd.result)?;
            let method = snake_ident(name);
            let args = rust_args(name);
            let answer = answer_type(&cmd.result);
            writeln!(out.types, "pub struct {args} {{ {fields} }}").unwrap();
            writeln!(
                out.methods,
                "fn {method}(&mut self, args: {args}) -> Result<{answer}, String>;"
            )
            .unwrap();
            writeln!(
                cases,
                "super::Json::from(Implementation::{method}(self, {args} {{"
            )
            .unwrap();
            service::fields(COMMAND, &[], &mut cases, name, &cmd.args)?;
            cases.push_str("})?),\n");
        } else {
            let variant = rust_command(name);
            writeln!(variants, "{variant} {{ {fields} }},").unwrap();
            writeln!(cases, "{{ self.command(Command::{variant} {{").unwrap();
            service::fields(COMMAND, &[], &mut cases, name, &cmd.args)?;
            cases.push_str("}); super::Json::Null },\n");
        }
    }
    if !variants.is_empty() {
        writeln!(out.types, "pub enum Command {{ {variants} }}").unwrap();
        out.methods
            .push_str("fn command(&mut self, command: Command);\n");
    }
    out.dispatch = format!(
        r#"fn dispatch(&mut self, name: &str, fields: &super::_Fields) -> Result<super::Json, String> {{
            Ok(match name {{
                {cases}
                _ => return Err("invalid Linux view command".into()),
            }})
        }}"#
    );
    Ok(out)
}

pub(super) fn emit(schema: &ModuleSchema, out: &mut String) -> Result<(), String> {
    let mut registry = String::new();
    for view in &schema.views {
        if !view.grants.is_empty() {
            return Err(format!("Linux view {} cannot use grants", view.name));
        }
        let Commands {
            types,
            methods: handlers,
            dispatch,
        } = commands(view)?;
        let tag = crate::local::view_tag(&schema.package_id, &view.name);
        let module = snake_slug(&view.name);
        let class = pascal_slug(&view.name);
        writeln!(registry, "({tag:?}, {module}::open),").unwrap();
        let mut fields = String::new();
        let mut values = String::new();
        for field in &view.props {
            let ty = match field.ty {
                TypeRef::Id { .. }
                | TypeRef::String { .. }
                | TypeRef::Bool
                | TypeRef::Float { .. } => rust_type(&field.ty, false),
                _ => return Err(format!("unsupported Linux view property {}", field.name)),
            };
            if field.optional {
                return Err(format!(
                    "optional Linux view property {} is unsupported",
                    field.name
                ));
            }
            let key = snake_case(&field.name);
            let (name, label) = rust_field(&field.name, &key);
            writeln!(fields, "pub {name}: {ty},").unwrap();
            let value = format!(
                r#"props.get({:?}).ok_or("missing {label}")?.parse().map_err(|_| "invalid {label}")?"#,
                field.name
            );
            match field.ty {
                TypeRef::Id { .. } => writeln!(values, "{name}: {ty}({value}),"),
                _ => writeln!(values, "{name}: {value},"),
            }
            .unwrap();
        }
        let mut methods = String::new();
        if linux_access(schema)? == LinuxAccess::Camera {
            methods.push_str(
                r#"
        pub fn camera(&self, mode: exact_linux::desktop::camera::Mode,
            mut receive: impl FnMut(Self, exact_linux::desktop::camera::Update) + 'static
        ) -> exact_linux::desktop::camera::Stream {
            self.0.camera(mode, move |events, update| receive(Self(events), update))
        }"#,
            );
        }
        for event in &view.events {
            let (arg, payload) = match event.payload {
                TypeRef::Unit => (String::new(), "None"),
                TypeRef::Id { .. }
                | TypeRef::String { .. }
                | TypeRef::Bool
                | TypeRef::Float { .. } => {
                    let ty = rust_type(&event.payload, false);
                    (format!(", value: {ty}"), "Some(value.into())")
                }
                _ => return Err(format!("unsupported Linux view event {}", event.name)),
            };
            writeln!(
                methods,
                "pub fn {}(&self{arg}) {{ self.0.emit({:?}, {payload}) }}",
                rust_event(&event.name),
                event.name
            )
            .unwrap();
        }
        let ids: BTreeSet<_> = view_types(view)
            .filter_map(|ty| match ty {
                TypeRef::Id { entity } => Some(entity),
                _ => None,
            })
            .collect();
        let ids: String = (ids.into_iter())
            .map(|entity| {
                format!(
                    "\n    #[allow(unused_imports)]\n    use super::{};",
                    id_type(entity)
                )
            })
            .collect();
        writeln!(
            out,
            r#"pub mod {module} {{{ids}
    use exact_linux::desktop::views::{{self, gtk}};
    use super::super::implementation::{class};
    pub struct Props {{
        {fields}
    }}
    #[derive(Clone)]
    pub struct Events(views::Events);
    impl Events {{
        pub fn session(&self) -> &str {{ self.0.session() }}
        {methods}
    }}
    {types}
    pub trait Implementation {{
        fn new(events: Events) -> Self;
        fn widget(&self) -> gtk::Widget;
        fn update(&mut self, props: Props);
        {handlers}
    }}
    impl views::View for {class} {{
        {dispatch}
        fn child(&self) -> gtk::Widget {{ self.widget() }}
        fn apply(&mut self, props: &views::Props) -> Result<(), String> {{
            self.update(Props {{ {values} }});
            Ok(())
        }}
    }}
    pub(super) fn open(events: views::Events) -> Box<dyn views::View> {{
        Box::new({class}::new(Events(events)))
    }}
}}"#
        )
        .unwrap();
    }
    writeln!(
        out,
        "const VIEWS: &[(&str,exact_linux::desktop::views::Factory)] = &[{registry}];"
    )
    .unwrap();
    Ok(())
}

pub(super) fn operations(
    schema: &ModuleSchema,
    streams: &[StreamDecl],
    out: &mut String,
) -> Result<(), String> {
    let access = linux_access(schema)?;
    let effect = match access {
        LinuxAccess::Plain => "Editor",
        LinuxAccess::ClipboardWrite => "WriteText",
        LinuxAccess::Camera => "RequestCamera",
    };
    let (pool, main): (Vec<_>, Vec<_>) = schema
        .operations
        .iter()
        .partition(|op| op.affinity == ExecutionAffinity::Pool);
    service::operations(HOST, &schema.enums, &pool, streams, &[], false, out)?;
    let presenter = if main.is_empty() {
        "None"
    } else {
        writeln!(out, "pub use exact_linux::desktop::editor::{effect};").unwrap();
        out.push_str("\nuse super::implementation::Presenter;\npub trait Presentations {\n");
        for op in &main {
            signature(out, op, access)?;
        }
        let fields = service::fields_parameter(&main);
        writeln!(out, "}}\nfn present(session:&str,method:&str,{fields}:&_Fields) -> Result<exact_linux::desktop::editor::Action,String> {{\nmatch method {{").unwrap();
        for op in main {
            service::arguments(HOST, &schema.enums, out, op)?;
            writeln!(
                out,
                "}}; args.validate()?; Presenter::{}(session,args).map({effect}::encode) }}",
                snake_ident(&op.name)
            )
            .unwrap();
        }
        out.push_str("_=>Err(\"unknown Linux presentation\".into()),\n}\n}\n");
        "Some(present)"
    };
    writeln!(out,"pub const UI: exact_linux::desktop::views::Bindings = exact_linux::desktop::views::Bindings {{ package: {:?}, views: VIEWS, present: {presenter} }};",schema.package_id).unwrap();
    Ok(())
}

fn signature(out: &mut String, op: &OperationDecl, access: LinuxAccess) -> Result<(), String> {
    let result = service::result(HOST, op)?;
    let result = match access {
        LinuxAccess::Plain => format!("Editor<{result}>"),
        LinuxAccess::ClipboardWrite => "WriteText".into(),
        LinuxAccess::Camera => format!("RequestCamera<{result}>"),
    };
    writeln!(
        out,
        "fn {}(session: &str, args: {}) -> Result<{result}, String>;",
        snake_ident(&op.name),
        rust_args(&op.name)
    )
    .unwrap();
    Ok(())
}
