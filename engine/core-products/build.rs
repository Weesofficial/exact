use exact_core_link::{emit, emit_appkit, emit_uikit, emit_uikit_development};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[path = "tests/support/border_cases.rs"]
mod border_cases;
#[path = "tests/support/height_cases.rs"]
mod height_cases;
#[path = "tests/support/indexed_plans.rs"]
mod indexed_plans;
#[path = "tests/support/selection_cases.rs"]
mod selection_cases;

fn main() {
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let source = r##"component App:
  view:
    column flex=1:
      list listStyle="inset-grouped" height=220 testId="form":
        section:
          row testId="item":
            text "Name"
        section background-color="transparent":
          row testId="bare":
            text "Profile"
      list listStyle="inset-grouped" height=220 background-color="light-dark(#f2f2f7, #000000)" testId="custom":
        section:
          row:
            text "Setting"
      view background-color="light-dark(#ffffff, #1c1c1e)" border-radius=26 width=80 height=40 testId="authored"
"##;
    let form = contract::compile(source).unwrap();
    let theme = r##"theme:
  grouped-background = "#abcdee"
  secondary-grouped-background = "#c8102e"

"##;
    let themed = contract::compile(&format!("{theme}{source}")).unwrap();
    fs::write(output.join("apple-themed.plan"), themed.encode()).unwrap();
    fs::write(output.join("apple-form.plan"), form.encode()).unwrap();
    let mac = |plan| emit_appkit(plan, false, false, false, false);
    for (name, links) in [
        ("themed", mac(&themed)),
        ("mac", mac(&form)),
        ("ios", emit_uikit(&form, false, false, false, false)),
    ] {
        fs::write(output.join(format!("apple-form-{name}.rs")), links.unwrap()).unwrap();
    }

    indexed_plans::write(&output);

    let engine = "../core-engine/tests/fixtures";
    let link = "../core-link/tests/fixtures";
    let plan = "../core-plan/tests/fixtures";
    let sources = [
        ("hello", "../../apps/hello", "app"),
        ("opacity-only", engine, "opacity-only"),
        ("line-clamp", link, "line-clamp"),
        ("colour", link, "colour"),
        ("box-math", "fixtures", "box-math"),
        ("row-math", "fixtures", "row-math"),
        ("live-font", "fixtures", "live-font"),
        ("grouped-button", "fixtures", "grouped-button"),
        ("list", "fixtures", "list-product"),
        ("display-fill", plan, "display-length-fill"),
        ("display-nested", plan, "display-length-nested"),
        ("route", "fixtures", "route-product"),
    ];
    let fixtures = sources.into_iter().map(|(name, dir, stem)| {
        let path = format!("{dir}/{stem}.contract");
        println!("cargo:rerun-if-changed={path}");
        let source = fs::read_to_string(path).unwrap();
        let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{name}: {e}"));
        (name, plan)
    });
    let write = |name: &str, variant: &str, plan: exact_plan::Plan, native: bool| {
        let links = match (name, native) {
            ("box-math" | "row-math", _) => exact_core_link::emit_android(&plan),
            ("live-font", _) => emit_uikit_development(&plan, false, false, true, false),
            (_, true) => emit_uikit(&plan, false, false, true, false),
            _ => emit(&plan),
        }
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        fs::write(output.join(format!("{name}.{variant}.rs")), links).unwrap();
        if variant != "without" {
            fs::write(output.join(format!("{name}.plan")), plan.encode()).unwrap();
        }
    };
    for (name, plan) in fixtures.chain(selection_cases::length_aliases(&output)) {
        let native = matches!(
            name,
            "line-clamp" | "grouped-button" | "direct" | "alias" | "override"
        );
        write(name, "links", plan, native);
    }
    let tokens = Path::new("fixtures/number-tokens");
    println!("cargo:rerun-if-changed={}", tokens.display());
    let tokens = contract::compile_path(&tokens.join("app.contract")).unwrap();
    let android = exact_core_link::emit_android(&tokens).unwrap();
    fs::write(output.join("number-tokens.android.rs"), android).unwrap();
    write("number-tokens", "links", tokens, true);
    for (name, plan) in border_cases::products() {
        let links = exact_core_link::emit_android(&plan).unwrap_or_else(|e| panic!("{name}: {e}"));
        fs::write(output.join(format!("{name}.links.rs")), links).unwrap();
    }
    for (cases, native) in [
        (selection_cases::CASES, false),
        (height_cases::HEIGHTS, false),
        (selection_cases::UIKIT, true),
    ] {
        for &(name, source, fragment, replacement) in cases {
            let without = source.replace(fragment, replacement);
            for (variant, source) in [("with", source), ("without", without.as_str())] {
                let plan = selection_cases::compile(&output, name, variant, source);
                if name == "mounted-leading" && variant == "with" {
                    write(name, "uikit", plan.clone(), true);
                }
                write(name, variant, plan, native);
            }
        }
    }
}
