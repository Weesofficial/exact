//! @ref LLP 1121 D10 (stage 6 F) — icon tokens at build: each icon's SVG read
//! as one shape under its viewBox, a source per target the app ships, a
//! literal `symbol:icon.…` written as the source form hosts read, the
//! plan's `icons` table for a computed source, and `symbol:sf/…` naming the
//! role whose Apple name it is or the icon whose `sf` it is.

use crate::scratch::Scratch;
use crate::source::boxed;
use std::path::PathBuf;

/// The template subset (`contract_lower`'s `icons::TEMPLATE`).
const TEMPLATE: &str = "filled `<path>`s in one opaque colour under the `<svg>`'s viewBox, all by one `fill-rule` (nonzero or evenodd), with no stroke, transform, opacity or other element";

const REPLY: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" height="24" viewBox="0 -960 960 960" width="24"><path d="M760-200v-160H200Z"/></svg>"#;
const TWO: &str =
    r#"<svg viewBox="0 0 24 24"><path fill="red" d="M0 0h1"/><path fill="blue" d="M2 2h1"/></svg>"#;

fn app(name: &str, targets: &str, design: &str, view: &str) -> Scratch {
    let dir = Scratch::adopt(
        std::env::temp_dir().join(format!("exact2-icons-{name}-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("assets/icons")).unwrap();
    std::fs::write(dir.join("assets/icons/reply.svg"), REPLY).unwrap();
    std::fs::write(dir.join("assets/icons/two.svg"), TWO).unwrap();
    std::fs::write(dir.join("app.json"), format!("{{\"app\": {{\"id\": \"dev.test.icons\", \"name\": \"Icons\"}}, \"host\": {{{targets}}}}}")).unwrap();
    std::fs::write(
        dir.join("app.forma"),
        format!("forma t\n\ntheme\n  ink = #000000\n\nicons\n{design}"),
    )
    .unwrap();
    std::fs::write(dir.join("app.contract"), view).unwrap();
    dir.at("app.contract")
}

fn view(source: &str) -> String {
    format!("component App\n  view\n    image \"{source}\"\n")
}

#[test]
fn apple_builds_a_multicolour_icon_without_an_sf_fallback() {
    let path = app(
        "apple-multicolour",
        "\"ios\": {}, \"macos\": {}, \"tvos\": {}",
        "  icon.two = icon(svg \"icons/two.svg\")\n",
        "component App\n  view\n    button appearance=\"auto\" buttonStyle=\"bordered\"\n      image \"symbol:icon.two\" -exact-symbol-rendering=\"multicolor\"\n      text \"Colours\"\n",
    );
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(plan
        .strings
        .iter()
        .any(|s| s == "symbol:icon||0 0 24 24||icons/two.svg"));
    let _ = std::fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn a_literal_icon_is_written_as_its_source_form() {
    let path = app(
        "literal",
        "\"ios\": {}, \"web\": {}",
        "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n  icon.unused = icon(sf \"star\", svg \"icons/reply.svg\")\n",
        &view("symbol:icon.reply"),
    );
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    let form = "symbol:icon|bubble.left|0 -960 960 960|M760-200v-160H200Z|icons/reply.svg";
    assert!(plan.strings.iter().any(|s| s == form), "{:?}", plan.strings);
    // The table keeps what a literal named, not the rest.
    assert_eq!(plan.icons.len(), 1);
}

#[test]
fn independently_declared_icons_with_identical_sources_are_refused() {
    for (name, targets, first, second) in [
        (
            "duplicate-svg",
            "\"ios\": {}, \"web\": {}",
            "icon(svg \"icons/reply.svg\")",
            "icon(svg \"icons/reply.svg\")",
        ),
        (
            "duplicate-sources",
            "\"ios\": {}, \"web\": {}",
            "icon(sf \"bubble.left\", svg \"icons/reply.svg\")",
            "icon(svg \"icons/reply.svg\", material \"chat_bubble\", sf \"bubble.left\")",
        ),
        (
            "duplicate-sf",
            "\"ios\": {}",
            "icon(sf \"bubble.left\")",
            "icon(sf \"bubble.left\")",
        ),
    ] {
        let design = format!("  icon.reply = {first}\n  icon.respond = {second}\n");
        let path = app(name, targets, &design, &view("symbol:icon.respond"));
        let Err(errors) = contract::compile_path_all(&path, false) else {
            panic!("{name}: independently declared duplicate sources compiled");
        };
        assert_eq!(errors.len(), 1, "{name}: {errors:?}");
        let error = &errors[0];
        assert_eq!(error.id, "forma-icon-duplicate", "{name}: {error:?}");
        assert_eq!(error.span.line, 8, "{name}: {error:?}");
        assert!(
            error.message.contains("`icon.reply`")
                && error.message.contains("`icon.respond`")
                && error.message.contains("icon.respond = icon.reply"),
            "{name}: {error:?}"
        );
    }
    let path = app(
        "duplicate-after-alias",
        "\"ios\": {}, \"web\": {}",
        "  icon.alias = icon.reply\n  icon.reply = icon(svg \"icons/reply.svg\")\n  icon.respond = icon(svg \"icons/reply.svg\")\n",
        &view("symbol:icon.alias"),
    );
    let error = contract::compile_path(&path).unwrap_err();
    assert_eq!(error.id, "forma-icon-duplicate", "{error:?}");
    assert_eq!(error.span.line, 9, "{error:?}");
    assert_eq!(
        error.message,
        "`icon.reply` and `icon.respond` have identical icon sources: alias one to the other (`icon.respond = icon.reply`)"
    );
}

#[test]
fn icons_with_different_platform_sources_build() {
    for (name, first, second) in [
        (
            "different-sf",
            "icon(sf \"bubble.left\", svg \"icons/reply.svg\")",
            "icon(sf \"bubble.right\", svg \"icons/reply.svg\")",
        ),
        (
            "different-svg",
            "icon(sf \"bubble.left\", svg \"icons/reply.svg\")",
            "icon(sf \"bubble.left\", svg \"icons/respond.svg\")",
        ),
        (
            "different-svg-only",
            "icon(svg \"icons/reply.svg\")",
            "icon(svg \"icons/respond.svg\")",
        ),
        (
            "different-apple-source",
            "icon(sf \"bubble.left\", svg \"icons/reply.svg\")",
            "icon(svg \"icons/reply.svg\")",
        ),
    ] {
        let design = format!("  icon.reply = {first}\n  icon.respond = {second}\n");
        let path = app(
            name,
            "\"ios\": {}, \"web\": {}",
            &design,
            "component App\n  view\n    column\n      image \"symbol:icon.reply\"\n      image \"symbol:icon.respond\"\n",
        );
        std::fs::write(
            path.parent().unwrap().join("assets/icons/respond.svg"),
            REPLY.replace("M760", "M740"),
        )
        .unwrap();
        let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(plan.icons.len(), 2, "{name}");
    }
}

#[test]
fn icon_alias_chains_build_in_either_declaration_order() {
    let owner = "  icon.reply = icon(svg \"icons/reply.svg\")\n";
    let aliases = "  icon.respond = icon.answer\n  icon.answer = icon.reply\n";
    for (name, design) in [
        ("aliases-first", format!("{aliases}{owner}")),
        ("aliases-last", format!("{owner}{aliases}")),
    ] {
        let path = app(
            name,
            "\"ios\": {}, \"web\": {}",
            &design,
            "component App\n  state icon = \"icon.respond\"\n  view\n    image `symbol:${icon}`\n",
        );
        let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert_eq!(plan.icons.len(), 3, "{name}");
    }
}

#[cfg(unix)]
#[test]
fn icon_svg_sources_are_relative_to_their_package() {
    let path = app(
        "duplicate-package-paths",
        "\"ios\": {}, \"web\": {}",
        "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n",
        "use Card from \"@acme/reading\"\ncomponent App\n  view\n    column\n      image \"symbol:icon.reply\"\n      Card()\n",
    );
    let root = path.parent().unwrap();
    let design = "forma reading\n\nicons\n  reading.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n";
    super::forma_package_params::package(
        root,
        "reading",
        "component Card\n  view\n    image \"symbol:reading.reply\"\n",
        design,
    );
    let package = root.join("node_modules/@acme/reading");
    std::fs::create_dir_all(package.join("assets/icons")).unwrap();
    std::fs::write(
        package.join("assets/icons/reply.svg"),
        REPLY.replace("M760", "M740"),
    )
    .unwrap();
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(plan.icons.len(), 2);

    let design_file = package.join("reading.forma");
    std::fs::write(
        &design_file,
        format!("{design}  reading.respond = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n"),
    )
    .unwrap();
    let error = contract::compile_path(&path).unwrap_err();
    assert_eq!(error.id, "forma-icon-duplicate", "{error:?}");
    assert_eq!(error.span.line, 5, "{error:?}");
    let reported = error.file.as_deref().map(|f| f.canonicalize().unwrap());
    assert_eq!(reported, Some(design_file.canonicalize().unwrap()));
    assert!(
        error.message.contains("reading.respond = reading.reply"),
        "{error:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_shared_svg_across_roots_requires_an_alias() {
    let path = app(
        "shared-svg",
        "\"ios\": {}, \"web\": {}",
        "  icon.reply = icon(svg \"icons/reply.svg\")\n",
        "use Card from \"@acme/reading\"\ncomponent App\n  view\n    column\n      image \"symbol:icon.reply\"\n      Card()\n",
    );
    let root = path.parent().unwrap();
    super::forma_package_params::package(
        root,
        "reading",
        "component Card\n  view\n    image \"symbol:reading.reply\"\n",
        "forma reading\n\nicons\n  reading.reply = icon(svg \"icons/reply.svg\")\n",
    );
    let asset = root.join("node_modules/@acme/reading/assets/icons/reply.svg");
    std::fs::create_dir_all(asset.parent().unwrap()).unwrap();
    std::fs::write(&asset, REPLY).unwrap();
    let link = root.join("assets/icons/reply.svg");
    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&asset, &link).unwrap();

    let error = contract::compile_path(&path).unwrap_err();
    assert_eq!(error.id, "forma-icon-duplicate", "{error:?}");
    assert!(
        error.message.contains("`icon.reply`") && error.message.contains("`reading.reply`"),
        "{error:?}"
    );
    std::fs::write(
        root.join("app.forma"),
        "forma t\n\nicons\n  icon.reply = reading.reply\n",
    )
    .unwrap();
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(plan.icons.len(), 2);
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn icon_duplicates_across_roots_compare_the_emitted_form() {
    let path = app(
        "package-source-forms",
        "\"ios\": {}, \"web\": {}",
        "",
        "use Card from \"@acme/reading\"\nuse Note from \"@acme/writing\"\ncomponent App\n  view\n    column\n      Card()\n      Note()\n",
    );
    let root = path.parent().unwrap();
    for (ns, component) in [("reading", "Card"), ("writing", "Note")] {
        super::forma_package_params::package(
            root,
            ns,
            &format!("component {component}\n  view\n    image \"symbol:{ns}.reply\"\n"),
            &format!("forma {ns}\n\nicons\n  {ns}.reply = icon(svg \"icons/reply.svg\")\n"),
        );
        let assets = root.join(format!("node_modules/@acme/{ns}/assets/icons"));
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("reply.svg"), REPLY).unwrap();
        std::fs::write(assets.join("respond.svg"), REPLY).unwrap();
    }
    let second = root.join("node_modules/@acme/writing");
    for (case, svg, source, duplicate) in [
        (
            "same bytes",
            REPLY.to_string(),
            "svg \"icons/reply.svg\"",
            true,
        ),
        (
            "same template",
            REPLY.replace("<path ", "<path fill=\"#f00\" "),
            "svg \"icons/reply.svg\"",
            true,
        ),
        (
            "path",
            REPLY.replace("M760", "M740"),
            "svg \"icons/reply.svg\"",
            false,
        ),
        (
            "viewBox",
            REPLY.replace("960 960", "480 480"),
            "svg \"icons/reply.svg\"",
            false,
        ),
        (
            "fill rule",
            REPLY.replace("<path ", "<path fill-rule=\"evenodd\" "),
            "svg \"icons/reply.svg\"",
            false,
        ),
        (
            "sf",
            REPLY.to_string(),
            "sf \"bubble.left\", svg \"icons/reply.svg\"",
            false,
        ),
        (
            "relative filename",
            REPLY.to_string(),
            "svg \"icons/respond.svg\"",
            false,
        ),
    ] {
        std::fs::write(second.join("assets/icons/reply.svg"), svg).unwrap();
        std::fs::write(
            second.join("writing.forma"),
            format!("forma writing\n\nicons\n  writing.reply = icon({source})\n"),
        )
        .unwrap();
        let result = contract::compile_path(&path);
        if duplicate {
            let error = result.unwrap_err();
            assert_eq!(error.id, "forma-icon-duplicate", "{case}: {error:?}");
            assert!(
                error.message.contains("`reading.reply`")
                    && error.message.contains("`writing.reply`")
                    && error.message.contains("writing.reply = reading.reply"),
                "{case}: {error:?}"
            );
        } else {
            let plan = result.unwrap_or_else(|e| panic!("{case}: {e:?}"));
            assert_eq!(plan.icons.len(), 2, "{case}");
            assert_ne!(
                exact_runner::icon_of(&plan, &plan.icons[0]),
                exact_runner::icon_of(&plan, &plan.icons[1]),
                "{case}"
            );
        }
    }
    std::fs::write(
        root.join("app.forma"),
        "forma t\n\nicons\n  writing.reply = reading.reply\n",
    )
    .unwrap();
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(plan.icons.len(), 2);
    assert_eq!(
        exact_runner::icon_of(&plan, &plan.icons[0]),
        exact_runner::icon_of(&plan, &plan.icons[1]),
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_shipped_target_without_a_source_is_refused() {
    let path = app(
        "missing",
        "\"ios\": {}, \"web\": {}",
        "  icon.share = icon(sf \"square.and.arrow.up.circle\")\n",
        &view("symbol:icon.share"),
    );
    let e = contract::compile_path(&path).unwrap_err();
    assert_eq!(e.id, "forma-icon-missing", "{e:?}");
    // It names both forms that build: an SVG, or (the euxy port, Apple-only with none) a bare SF Symbol.
    assert_eq!(
        e.message,
        format!("icon.share has no source for web, which draws an icon only from an `svg` source: add `svg \"icons/share.svg\"`, with `assets/icons/share.svg` drawn as {TEMPLATE} (a Material Symbols SVG is). With no SVG for it, declare no icon and write `symbol:sf/square.and.arrow.up.circle` where it is used: Apple draws it, and the web draws it blank, which the build says in one warning"),
    );
    let path = app(
        "missing-linux",
        "\"ios\": {}, \"linux\": {}, \"web\": {}",
        "  icon.share = icon(sf \"square.and.arrow.up.circle\")\n",
        &view("symbol:icon.share"),
    );
    let Err(all) = contract::compile_path_all(&path, false) else {
        panic!("compiled")
    };
    assert!(
        all.iter().any(|e| e.message.contains("linux and the web draw it blank, with a warning at each use. Not shipping linux? `bun exact.mjs update --without linux` removes it")),
        "{all:?}"
    );
    // An SF Symbol that is a role's Apple name is that role, drawn everywhere: no "blank" advice.
    let path = app(
        "missing-role",
        "\"ios\": {}, \"web\": {}",
        "  icon.play = icon(sf \"play.fill\")\n",
        &view("symbol:icon.play"),
    );
    let e = contract::compile_path(&path).unwrap_err();
    assert!(
        e.message.ends_with("declare no icon and write `symbol:play-fill`, the role Apple draws as `play.fill`, which every host draws")
            && !e.message.contains("blank"),
        "{e:?}"
    );
    let advised = app(
        "advised-role",
        "\"ios\": {}, \"web\": {}",
        "",
        &view("symbol:play-fill"),
    );
    contract::compile_path(&advised).unwrap_or_else(|e| panic!("{e:?}"));
    // Windows still requires a template.
    let design = "  icon.two = icon(svg \"icons/two.svg\")\n";
    let path = app(
        "colours",
        "\"windows\": {}, \"web\": {}",
        design,
        &view("symbol:icon.two"),
    );
    let e = contract::compile_path(&path).unwrap_err();
    assert_eq!(e.id, "forma-icon-svg", "{e:?}");
    assert!(
        e.message.contains("windows") && e.message.contains("more than one colour"),
        "{e:?}"
    );
    // Apple draws a template's path too (stage 9 A): an SVG alone is a
    // source there; a file of more than one colour becomes a raster asset.
    let svg_only = "  icon.svg = icon(svg \"icons/reply.svg\")\n";
    let path = app("apple", "\"ios\": {}", svg_only, &view("symbol:icon.svg"));
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        plan.strings.iter().any(|s| s.starts_with("symbol:icon||")),
        "an svg-only icon, no sf"
    );
    let two = "  icon.two = icon(svg \"icons/two.svg\")\n";
    let path = app("apple-two", "\"ios\": {}", two, &view("symbol:icon.two"));
    contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    // A watch draws only the SF Symbol yet: a one-colour SVG alone is no source there, said so.
    let path = app(
        "watch",
        "\"watchos\": {}",
        svg_only,
        &view("symbol:icon.svg"),
    );
    let e = contract::compile_path(&path).unwrap_err();
    assert_eq!(e.id, "forma-icon-missing", "{e:?}");
    assert!(
        e.message
            .contains("a watch draws an icon only as an SF Symbol"),
        "{e:?}"
    );
    let path = app(
        "watch-two",
        "\"watchos\": {}",
        two,
        &view("symbol:icon.two"),
    );
    let error = contract::compile_path(&path).unwrap_err();
    assert_eq!(error.id, "forma-icon-missing");
    assert!(error
        .message
        .contains("a watch draws an icon only as an SF Symbol"));
    let path = app("web-only", "\"web\": {}", design, &view("symbol:icon.two"));
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        plan.strings
            .iter()
            .any(|s| s == "symbol:icon||0 0 24 24||icons/two.svg"),
        "{:?}",
        plan.strings
    );
}

#[test]
fn an_sf_name_draws_its_role_or_its_icon_and_says_so() {
    let design = "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n";
    let view = "component App\n  view\n    column\n      image \"symbol:sf/chevron.backward\"\n      image \"symbol:sf/bubble.left\"\n      image \"symbol:sf/flag.2.crossed\"\n";
    let path = app("sf", "\"ios\": {}, \"web\": {}", design, view);
    let (plan, warnings) = contract::compile_path_all_warned(&path, false);
    let (plan, _) = plan.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        plan.strings.iter().any(|s| s == "symbol:back"),
        "{:?}",
        plan.strings
    );
    assert!(
        plan.strings
            .iter()
            .any(|s| s.starts_with("symbol:icon|bubble.left|")),
        "{:?}",
        plan.strings
    );
    let said: Vec<(&str, &str)> = warnings
        .iter()
        .map(|w| (w.id.as_str(), w.message.as_str()))
        .collect();
    assert!(
        said.contains(&(
            "lower-symbol-alias",
            "symbol `sf/chevron.backward` is the role `back`: write `symbol:back`"
        )),
        "{said:?}"
    );
    assert!(
        said.contains(&(
            "lower-symbol-alias",
            "symbol `sf/bubble.left` is the icon `icon.reply`: write `symbol:icon.reply`"
        )),
        "{said:?}"
    );
    assert!(
        said.iter().any(|(id, m)| *id == "lower-symbol-platform"
            && m.contains("sf/flag.2.crossed")
            && m.contains("web")),
        "{said:?}"
    );
}

#[test]
fn a_computed_source_keeps_every_icon_and_the_runner_resolves_it() {
    let design = "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n  icon.flag = icon(sf \"flag\", svg \"icons/reply.svg\")\n";
    let view =
        "component App\n  state name = \"bubble.left\"\n  view\n    image `symbol:sf/${name}`\n";
    let path = app("computed", "\"ios\": {}, \"web\": {}", design, view);
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(plan.icons.len(), 2);
    let source = |text: &str| {
        exact_runner::bridge::icon_source(
            &plan,
            exact_kernel::PropId::ImageSource,
            exact_kernel::PropValue::Str(text.into()),
        )
    };
    let form = "symbol:icon|bubble.left|0 -960 960 960|M760-200v-160H200Z|icons/reply.svg";
    assert_eq!(
        source("symbol:sf/bubble.left"),
        exact_kernel::PropValue::Str(form.into())
    );
    assert_eq!(
        source("symbol:icon.reply"),
        exact_kernel::PropValue::Str(form.into())
    );
    assert_eq!(
        source("symbol:back"),
        exact_kernel::PropValue::Str("symbol:back".into())
    );
}

/// Review round 1: a native button takes an icon token; a template that
/// starts with other text keeps no icon; `deploy.binaries` ships a target;
/// the source graph names each icon's SVG, so a watcher rebuilds on its edit.
#[test]
fn a_button_a_url_template_binaries_and_the_graph() {
    let design = "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n";
    let view = "component App\n  state id = \"1\"\n  view\n    column\n      button appearance=\"auto\" aria-label=\"Reply\"\n        image \"symbol:icon.reply\"\n      image `https://example.com/${id}.png`\n";
    let path = app("button", "\"ios\": {}", design, view);
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(plan.icons.len(), 1, "named by the button's literal only");
    let graph = contract::source_graph(&path);
    assert!(
        graph
            .sources
            .iter()
            .any(|s| s.path.ends_with("assets/icons/reply.svg")),
        "{:?}",
        graph.sources.iter().map(|s| &s.path).collect::<Vec<_>>()
    );
    let dir = path.parent().unwrap();
    // One not there yet is looked for, so making it rebuilds.
    std::fs::rename(dir.join("assets/icons/reply.svg"), dir.join("reply.svg")).unwrap();
    let graph = contract::source_graph(&path);
    assert!(
        graph
            .consulted
            .iter()
            .any(|p| p.ends_with("assets/icons/reply.svg")),
        "{:?}",
        graph.consulted
    );
    std::fs::write(
        dir.join("app.json"),
        "{\"app\": {\"id\": \"dev.test.icons\", \"name\": \"Icons\"}, \"host\": {\"ios\": {}}, \"deploy\": {\"binaries\": {\"linux\": \"manual\"}}}",
    )
    .unwrap();
    std::fs::write(
        dir.join("app.forma"),
        "forma t\n\ntheme\n  ink = #000000\n\nicons\n  icon.sf = icon(sf \"star\")\n",
    )
    .unwrap();
    std::fs::write(
        &path,
        "component App\n  view\n    image \"symbol:icon.sf\"\n",
    )
    .unwrap();
    let e = contract::compile_path(&path).unwrap_err();
    assert!(e.message.contains("no source for linux"), "{e:?}");
}

/// theme2's ruling: an app's target crate (`web/`, `linux/`, `android/`) is
/// a target it ships.
#[test]
fn a_target_crate_is_a_shipped_target() {
    let path = app(
        "crate",
        "\"ios\": {}",
        "  icon.sf = icon(sf \"star\")\n",
        &view("symbol:icon.sf"),
    );
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir.join("web")).unwrap();
    std::fs::write(dir.join("web/Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
    let e = contract::compile_path(&path).unwrap_err();
    assert!(e.message.contains("no source for web"), "{e:?}");
}

/// A template of literals alone (a component's argument, inlined) is the
/// literal it folds to: `symbol:sf/${symbol}` with `symbol="bubble.left"`
/// is the icon, on every host, the JS target's literal rows included.
#[test]
fn a_template_of_literals_is_its_literal() {
    let design = "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n";
    let view = "component App\n  view\n    Row(symbol=\"bubble.left\")\n\ncomponent Row\n  props\n    symbol: string\n  view\n    image `symbol:sf/${symbol}`\n";
    let path = app("template", "\"ios\": {}, \"web\": {}", design, view);
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        plan.strings
            .iter()
            .any(|s| s.starts_with("symbol:icon|bubble.left|")),
        "{:?}",
        plan.strings
    );
}
/// An app `exact new` made ships Linux by its `linux/` crate and
/// `deploy.store.linux`: the warning names both, the role by the same name,
/// the SVG the Linux host draws, and the one step that stops shipping Linux
/// (the euxy port spent 20 minutes finding them).
#[test]
fn the_platform_warning_names_what_ships_and_how_to_stop() {
    let view = "component App\n  view\n    column\n      image \"symbol:sf/pencil\"\n      image \"symbol:sf/flag.2.crossed\"\n";
    let path = app(
        "ships",
        "\"ios\": {}, \"web\": {}}, \"deploy\": {\"store\": {\"ios\": \"0\", \"linux\": \"0\"}",
        "",
        view,
    );
    let root = path.parent().unwrap();
    std::fs::create_dir_all(root.join("linux")).unwrap();
    std::fs::write(root.join("linux/Cargo.toml"), "").unwrap();
    let (plan, warnings) = contract::compile_path_all_warned(&path, false);
    plan.unwrap_or_else(|e| panic!("{e:?}"));
    let said: Vec<&str> = warnings
        .iter()
        .filter(|w| w.id == "lower-symbol-platform")
        .map(|w| w.message.as_str())
        .collect();
    let [pencil, flag] = said[..] else {
        panic!("{said:?}")
    };
    for part in [
        "linux (the `linux/` crate, app.json `deploy.store.linux`)",
        "web (app.json `host.web`)",
        "The role `pencil` draws on every host (Apple's `pencil.line`): write `symbol:pencil`",
        "filled `<path>`s in one opaque colour",
        "`bun exact.mjs update --without linux`",
    ] {
        assert!(pencil.contains(part), "{part}: {pencil}");
    }
    // The advice is said once a build; a later use is a line.
    assert_eq!(
        flag,
        "symbol `sf/flag.2.crossed` is blank on linux and web too: declare `icon.flag-2-crossed` as the first `lower-symbol-platform` warning shows, and write `symbol:icon.flag-2-crossed`"
    );
}

/// The euxy port's forty SF Symbols printed forty paragraphs and filled the
/// cap, so the warnings after them were not printed: the later uses are a
/// line each, and a later warning still prints. The group is outside the
/// cap, the advice its lines point at too, after a full cap of warnings.
#[test]
fn later_platform_symbols_are_a_line_each_outside_the_cap() {
    let uses: String = (0..contract_lower::MAX_WARNINGS + 5)
        .map(|i| format!("      image \"symbol:sf/flag.{i}\"\n"))
        .collect();
    let view = format!("component App\n  view\n    column\n{uses}      image \"symbol:sf/pencil\"\n      image \"symbol:gearshape\"\n");
    let aliases: String = (0..contract_lower::MAX_WARNINGS)
        .map(|_| "      image \"symbol:gearshape\"\n")
        .collect();
    let late = view.replace("    column\n", &format!("    column\n{aliases}"));
    let path = app("repeats", "\"ios\": {}, \"web\": {}", "", &view);
    let (plan, warnings) = contract::compile_path_all_warned(&path, false);
    plan.unwrap_or_else(|e| panic!("{e:?}"));
    let platform: Vec<&str> = warnings
        .iter()
        .filter(|w| w.id == "lower-symbol-platform")
        .map(|w| w.message.as_str())
        .collect();
    assert_eq!(
        platform.len(),
        contract_lower::MAX_WARNINGS + 6,
        "{platform:?}"
    );
    assert!(
        platform[0].contains("in app.forma's `icons`"),
        "{}",
        platform[0]
    );
    assert!(
        platform[1..].iter().all(|m| !m.contains("app.forma")),
        "{platform:?}"
    );
    assert_eq!(
        platform.last().copied(),
        Some("symbol `sf/pencil` is blank on web too: write `symbol:pencil`, the role, which draws on every host")
    );
    assert!(
        warnings.iter().any(|w| w.id == "lower-symbol-alias"),
        "{warnings:?}"
    );
    let path = app("repeats-late", "\"ios\": {}, \"web\": {}", "", &late);
    let (plan, warnings) = contract::compile_path_all_warned(&path, false);
    plan.unwrap_or_else(|e| panic!("{e:?}"));
    let advice = warnings
        .iter()
        .filter(|w| w.id == "lower-symbol-platform")
        .find(|w| w.message.contains("in app.forma's `icons`"));
    let line = 4 + contract_lower::MAX_WARNINGS as u32;
    assert_eq!(advice.map(|w| w.span.line), Some(line), "{warnings:?}");
}

/// Review round 1: a nested template of literals folds too, and a template
/// of literals is linted as its literal.
#[test]
fn a_nested_literal_template_folds_and_lints() {
    let design = "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n";
    let view = "component App\n  view\n    column\n      image `${`symbol:icon.reply`}`\n      Row(symbol=\"flag.2.crossed\")\n\ncomponent Row\n  props\n    symbol: string\n  view\n    image `symbol:sf/${symbol}`\n";
    let path = app("nested", "\"ios\": {}, \"web\": {}", design, view);
    let (plan, warnings) = contract::compile_path_all_warned(&path, false);
    let (plan, _) = plan.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        plan.strings
            .iter()
            .any(|s| s.starts_with("symbol:icon|bubble.left|")),
        "{:?}",
        plan.strings
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.id == "lower-symbol-platform" && w.message.contains("flag.2.crossed")),
        "{warnings:?}"
    );
}

/// A refused icon's uses say nothing more: its own error is the one
/// (x2-perf4's stage 6 gate).
#[test]
fn a_refused_icons_uses_are_not_refused_again() {
    let design = "  icon.gone = icon(sf \"star\", svg \"icons/gone.svg\")\n";
    let view = "component App\n  view\n    column\n      image \"symbol:icon.gone\"\n      image \"symbol:icon.gone\"\n";
    let path = app("refused", "\"ios\": {}, \"web\": {}", design, view);
    let Err(errors) = contract::compile_path_all(&path, false) else {
        panic!("the missing SVG is refused");
    };
    let ids: Vec<&str> = errors.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["forma-icon-svg"], "{errors:?}");
}

/// Stage 9 A2: a grouped row led by an svg-only icon is a standard cell
/// whose symbol is "" and whose icon is its token form, which Apple draws
/// as the cell's template image; an `sf` icon's row names its symbol and
/// carries no icon.
#[test]
fn a_grouped_row_carries_an_svg_only_icon() {
    struct NoData;
    impl exact_runner::DataSource for NoData {
        fn query(
            &mut self,
            source: &str,
            _: &[exact_runner::Value],
        ) -> Result<exact_runner::Value, exact_runner::DataError> {
            Err(exact_runner::DataError::UnknownSource(source.into()))
        }
    }
    let path = app(
        "grouped",
        "\"ios\": {}",
        "  icon.svg = icon(svg \"icons/reply.svg\")\n  icon.sf = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n  icon.two = icon(svg \"icons/two.svg\")\n",
        "component App\n  action go\n  view\n    column testId=\"root\" width=402 height=874\n      list appearance=\"auto\" testId=\"list\" flex=1\n        section\n          button press=go\n            image \"symbol:icon.svg\"\n            text \"Reply\"\n          button press=go\n            image \"symbol:icon.sf\"\n            text \"Answer\"\n          button press=go\n            image \"symbol:icon.two\" -exact-symbol-rendering=\"multicolor\"\n            text \"Colours\"\n",
    );
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    let plan = contract::bake(plan, boxed(NoData)).unwrap();
    let mut r = exact_runner::Runner::boot(
        plan,
        boxed(NoData),
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let k = r.kernel_mut();
    let root = k.node_by_key(k.find_by_test_id("root")[0]).unwrap().id;
    k.compute_layout(root, exact_kernel::Offer::definite(402.0, 874.0))
        .unwrap();
    let k = r.kernel();
    let list = k.node_by_key(k.find_by_test_id("list")[0]).unwrap().id;
    let rows = &k.grouped_list(list).unwrap().sections[0].rows;
    assert!(!rows[0].custom, "{:?}", rows[0]);
    assert_eq!(rows[0].symbol.as_deref(), Some(""));
    assert_eq!(
        rows[0].icon.as_deref(),
        Some("icon||0 -960 960 960|M760-200v-160H200Z|icons/reply.svg")
    );
    assert_eq!(rows[0].title.as_deref(), Some("Reply"));
    assert_eq!(rows[1].symbol.as_deref(), Some("bubble.left"));
    assert_eq!(rows[1].icon, None);
    assert!(!rows[2].custom);
    assert_eq!(
        rows[2].icon.as_deref(),
        Some("icon||0 0 24 24||icons/two.svg")
    );
    assert!(rows[2].icon_multicolor);
}

/// A design icon naming another builds in an app with params, an icon
/// param's default naming the alias too (beside `forma_cli`'s test of an
/// app without params, theme2 22:12).
#[test]
fn an_icon_alias_builds_beside_params() {
    let design =
        "  icon.house = icon(sf \"house\", svg \"icons/reply.svg\")\n  icon.home = icon.house\n";
    let view = "component App\n  params\n    glyph: icon = \"icon.home\"\n    gap: length = \"4px\"  range=\"0..40\"\n  view\n    column  gap=\"param.gap\"\n      image \"symbol:icon.home\"\n      image \"symbol:param.glyph\"\n";
    let path = app("alias-params", "\"ios\": {}, \"web\": {}", design, view);
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    let form = "symbol:icon|house|0 -960 960 960|M760-200v-160H200Z|icons/reply.svg";
    assert!(plan.strings.iter().any(|s| s == form), "{:?}", plan.strings);
}

/// A build's warnings come in rank order (`contract::warning_rank`): what
/// changes the native app first, symbols only the web draws blank last, and
/// as text those are one line, which `--json` lists each of. The euxy port's
/// header warning was one of 43, behind 21 of them and 13 aliases.
#[test]
fn warnings_that_change_the_native_app_come_first_and_web_only_symbols_are_one_line() {
    let view = "component App\n  state n = 0\n  action go\n    n = n + 1\n  view\n    column\n      image \"symbol:sf/flag.one\"\n      image \"symbol:gearshape\"\n      image \"symbol:sf/flag.two\"\n      button press=go\n        image \"symbol:add\"\n";
    let path = app("ranked", "\"ios\": {}, \"web\": {}", "", view);
    let (plan, warnings) = contract::compile_path_all_warned(&path, false);
    plan.unwrap_or_else(|e| panic!("{e:?}"));
    let ids: Vec<&str> = warnings.iter().map(|w| w.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "lower-button-unlabelled",
            "lower-symbol-alias",
            "lower-symbol-platform",
            "lower-symbol-platform"
        ],
        "{warnings:#?}"
    );
    assert!(warnings[2..].iter().all(contract::web_only));
    let run = |json: bool| {
        let mut args = vec!["build", path.to_str().unwrap()];
        if json {
            args.push("--json");
        }
        std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(&args)
            .output()
            .unwrap()
    };
    let json: serde_json::Value = serde_json::from_slice(&run(true).stdout).unwrap();
    let listed: Vec<&str> = json
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["id"].as_str().unwrap())
        .collect();
    assert_eq!(listed, ids);
    let text = String::from_utf8(run(false).stderr).unwrap();
    let said: Vec<&str> = text.lines().filter(|l| l.contains(" warning [")).collect();
    assert_eq!(said.len(), 3, "{text}");
    assert!(said[0].contains("[lower-button-unlabelled]"), "{text}");
    assert!(
        said[2].ends_with("warning [lower-symbol-platform] 2 SF Symbol uses draw blank on the web, here first: an icon token or a role draws on every host (`contract build --json` says each, and how)"),
        "{text}"
    );
    // With Linux shipped too, a blank symbol is a native host's, said each.
    let path = app(
        "ranked-linux",
        "\"ios\": {}, \"web\": {}, \"linux\": {}",
        "",
        view,
    );
    let (_, warnings) = contract::compile_path_all_warned(&path, false);
    assert!(!warnings.iter().any(contract::web_only), "{warnings:#?}");
}

/// `contract forma check` and `eval` read a design's icon SVGs under its
/// app's `assets/`, as its build does, whatever directory they are run from
/// and however the design is named: a design with no params is admitted by
/// compiling a copy, which sees the app's own assets.
#[test]
fn the_forma_verbs_read_icon_svgs_under_the_apps_assets() {
    let path = app(
        "verbs",
        "\"ios\": {}, \"web\": {}",
        "  icon.reply = icon(sf \"bubble.left\", svg \"icons/reply.svg\")\n",
        &view("symbol:icon.reply"),
    );
    let dir = path.parent().unwrap();
    for (cwd, design) in [
        (std::env::temp_dir(), dir.join("app.forma")),
        (dir.to_path_buf(), PathBuf::from("app.forma")),
        (dir.to_path_buf(), PathBuf::from(".")),
    ] {
        for verb in ["check", "eval"] {
            let out = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
                .args(["forma", verb])
                .arg(&design)
                .current_dir(&cwd)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stderr);
            assert!(
                out.status.success(),
                "{verb} {} from {}: {said}",
                design.display(),
                cwd.display()
            );
            assert!(!said.contains("forma-icon-svg"), "{said}");
        }
    }
    // A design app.json names in another directory: the app's assets, not
    // the design's directory's.
    std::fs::create_dir_all(dir.join("design")).unwrap();
    std::fs::rename(dir.join("app.forma"), dir.join("design/theme.forma")).unwrap();
    let manifest = std::fs::read_to_string(dir.join("app.json")).unwrap();
    std::fs::write(
        dir.join("app.json"),
        manifest.replacen('{', "{\"forma\": \"design/theme.forma\", ", 1),
    )
    .unwrap();
    for input in [
        dir.to_path_buf(),
        dir.join("app.contract"),
        dir.join("design/theme.forma"),
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["forma", "check"])
            .arg(&input)
            .current_dir(std::env::temp_dir())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}: {}",
            input.display(),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    std::fs::rename(dir.join("design/theme.forma"), dir.join("app.forma")).unwrap();
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    // The SVG is the app's still, its bytes as they were (copied, never
    // moved or linked).
    assert_eq!(
        std::fs::read_to_string(dir.join("assets/icons/reply.svg")).unwrap(),
        REPLY
    );
    // A read-only SVG two icons share is read once into the copy.
    let svg = dir.join("assets/icons/reply.svg");
    let mut perms = std::fs::metadata(&svg).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&svg, perms.clone()).unwrap();
    let design = std::fs::read_to_string(dir.join("app.forma")).unwrap();
    std::fs::write(
        dir.join("app.forma"),
        format!("{design}  icon.again = icon(sf \"star\", svg \"icons/reply.svg\")\n"),
    )
    .unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
        .args(["forma", "check"])
        .arg(dir.join("app.forma"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    std::fs::write(dir.join("app.forma"), design).unwrap();
    #[allow(clippy::permissions_set_readonly_false)]
    perms.set_readonly(false);
    std::fs::set_permissions(&svg, perms).unwrap();
    // An SVG the app lacks is still refused.
    std::fs::remove_file(dir.join("assets/icons/reply.svg")).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_contract"))
        .args(["forma", "eval"])
        .arg(dir.join("app.forma"))
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("forma-icon-svg"));
    let _ = std::fs::remove_dir_all(dir);
}

/// Stage 14 C2: an SVG whose paths fill even-odd is a template; its plan row
/// and its literal source form carry `evenodd:` before the path (the kernel
/// reads it back as the icon's rule); a nonzero icon's row and form are as
/// before; an SVG that mixes rules becomes a raster asset on iOS.
#[test]
fn an_even_odd_icon_carries_its_rule_in_the_row_and_the_form() {
    let path = app(
        "evenodd",
        "\"ios\": {}, \"web\": {}, \"linux\": {}",
        "  icon.ring = icon(svg \"icons/ring.svg\")\n  icon.reply = icon(svg \"icons/reply.svg\")\n",
        "component App\n  view\n    column\n      image \"symbol:icon.ring\"\n      image \"symbol:icon.reply\"\n",
    );
    let dir = path.parent().unwrap();
    std::fs::write(
        dir.join("assets/icons/ring.svg"),
        r#"<svg viewBox="0 0 24 24"><g fill-rule="evenodd"><path d="M2 2H22V22H2Z M8 8H16V16H8Z"/><path d="M0 0h1v1H0Z"/></g></svg>"#,
    )
    .unwrap();
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    let form =
        "symbol:icon||0 0 24 24|evenodd:M2 2H22V22H2Z M8 8H16V16H8Z;M0 0h1v1H0Z|icons/ring.svg";
    assert!(plan.strings.iter().any(|s| s == form), "{:?}", plan.strings);
    let row = |name: &str| {
        plan.icons
            .iter()
            .find(|i| plan.str(i.name) == name)
            .unwrap()
    };
    let ring = row("icon.ring");
    let icon = exact_runner::icon_of(&plan, ring).unwrap();
    assert_eq!(
        (icon.path, icon.even_odd),
        ("M2 2H22V22H2Z M8 8H16V16H8Z;M0 0h1v1H0Z", true)
    );
    assert!(
        exact_kernel::symbol_path(&form["symbol:".len()..])
            .unwrap()
            .even_odd
    );
    let reply = "symbol:icon||0 -960 960 960|M760-200v-160H200Z|icons/reply.svg";
    assert!(
        plan.strings.iter().any(|s| s == reply),
        "a nonzero icon's form is as before: {:?}",
        plan.strings
    );
    let nonzero = row("icon.reply");
    let icon = exact_runner::icon_of(&plan, nonzero).unwrap();
    assert_eq!((icon.path, icon.even_odd), ("M760-200v-160H200Z", false));
    // Rules mixed across the paths: no template, so iOS draws the file.
    std::fs::write(
        dir.join("assets/icons/ring.svg"),
        r#"<svg viewBox="0 0 24 24"><path fill-rule="evenodd" d="M2 2H22V22H2Z M8 8H16V16H8Z"/><path d="M0 0h1v1H0Z"/></svg>"#,
    )
    .unwrap();
    let plan = contract::compile_path(&path).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(plan
        .strings
        .iter()
        .any(|s| s == "symbol:icon||0 0 24 24||icons/ring.svg"));
    let _ = std::fs::remove_dir_all(dir);
}

/// An Illustrator export is no template. The web and Linux draw the file;
/// a host that needs a template still refuses it with the fix named.
#[test]
fn a_style_block_is_no_template_but_the_web_and_linux_draw_the_file() {
    const AI: &str = r#"<svg viewBox="0 0 24 24"><defs><style>.cls-1{fill:#000}</style></defs><path class="cls-1" d="M2 2H22V22H2Z"/></svg>"#;
    let web = app(
        "style-web",
        "\"web\": {}",
        "  icon.ai = icon(svg \"icons/ai.svg\")\n",
        &view("symbol:icon.ai"),
    );
    std::fs::write(web.parent().unwrap().join("assets/icons/ai.svg"), AI).unwrap();
    let plan = contract::compile_path(&web).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        plan.strings
            .iter()
            .any(|s| s == "symbol:icon||0 0 24 24||icons/ai.svg"),
        "the web draws the file: {:?}",
        plan.strings
    );
    let linux = app(
        "style-linux",
        "\"web\": {}, \"linux\": {}",
        "  icon.ai = icon(svg \"icons/ai.svg\")\n",
        &view("symbol:icon.ai"),
    );
    std::fs::write(linux.parent().unwrap().join("assets/icons/ai.svg"), AI).unwrap();
    let plan = contract::compile_path(&linux).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        plan.strings
            .iter()
            .any(|s| s == "symbol:icon||0 0 24 24||icons/ai.svg"),
        "Linux draws the file: {:?}",
        plan.strings
    );
    let ios = app(
        "style-ios",
        "\"ios\": {}, \"web\": {}",
        "  icon.ai = icon(svg \"icons/ai.svg\")\n",
        &view("symbol:icon.ai"),
    );
    std::fs::write(ios.parent().unwrap().join("assets/icons/ai.svg"), AI).unwrap();
    contract::compile_path(&ios).unwrap_or_else(|e| panic!("{e:?}"));
    for p in [web, linux, ios] {
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }
}

/// A row's disclosure is drawn as its role (LLP 1084.000 D1), so a marked
/// `sf/chevron.right` is no use of the SF name: the blank-glyph warning comes
/// for an unmarked use of the same source whichever is inlined first, and none
/// comes for a marked use alone. The image's other warnings come once for its
/// source either way.
#[test]
fn a_marked_chevron_leaves_the_platform_warning_to_an_unmarked_use() {
    let warned = |name: &str, view: &str| {
        let path = app(name, "\"ios\": {}, \"web\": {}", "", view);
        let (plan, warnings) = contract::compile_path_all_warned(&path, false);
        plan.unwrap_or_else(|e| panic!("{e:?}"));
        let count = |id: &str| warnings.iter().filter(|w| w.id == id).count();
        let level = count("lower-level-without-heading");
        assert_eq!(level, 1, "{name}: {warnings:?}");
        count("lower-symbol-platform")
    };
    let chevron = "component Chevron\n  view\n    image \"symbol:sf/chevron.right\" aria-level=2\n";
    let row = "      list\n        row\n          text \"A\"\n          Chevron()\n";
    let row_first = format!("component App\n  view\n    column\n{row}      Chevron()\n\n{chevron}");
    let outside_first =
        format!("component App\n  view\n    column\n      Chevron()\n{row}\n{chevron}");
    let marked_only = format!("component App\n  view\n    column\n{row}\n{chevron}");
    assert_eq!(warned("disclosure-row-first", &row_first), 1);
    assert_eq!(warned("disclosure-outside-first", &outside_first), 1);
    assert_eq!(warned("disclosure-marked", &marked_only), 0);
}

/// A marked chevron keeps its alias warning, which names the spelling its
/// author wrote; and an image says each literal source it is given once, so a
/// component's image given `sf/chevron.right` in a row, then `star`, then
/// `sf/chevron.right` outside every row warns for the last, a template given
/// `star`, then `sf/chevron.right`, warns for the second, and an acceptance on
/// one arm of a choice leaves the other arm's warning.
#[test]
fn a_marked_alias_is_said_and_each_source_once() {
    let warned = |name: &str, view: &str| {
        let path = app(name, "\"ios\": {}, \"web\": {}", "", view);
        let (plan, warnings) = contract::compile_path_all_warned(&path, false);
        plan.unwrap_or_else(|e| panic!("{e:?}"));
        let count = |id: &str| warnings.iter().filter(|w| w.id == id).count();
        (count("lower-symbol-alias"), count("lower-symbol-platform"))
    };
    let marked = "component App\n  view\n    column\n      list\n        row\n          text \"A\"\n          image \"symbol:navigate-next\"\n";
    assert_eq!(warned("marked-alias", marked), (1, 0));
    let icon = "component Icon\n  props\n    source: string\n  view\n    image source\n";
    let uses = format!("component App\n  view\n    column\n      list\n        row\n          text \"A\"\n          Icon(source=\"symbol:sf/chevron.right\")\n      Icon(source=\"symbol:star\")\n      Icon(source=\"symbol:sf/chevron.right\")\n\n{icon}");
    assert_eq!(warned("component-sources", &uses), (0, 1));
    let glyph = "component Glyph\n  props\n    name: string\n  view\n    image `symbol:${name}`\n";
    let templated = format!("component App\n  view\n    column\n      Glyph(name=\"star\")\n      Glyph(name=\"sf/chevron.right\")\n\n{glyph}");
    assert_eq!(warned("templated-sources", &templated), (0, 1));
    // An acceptance on one arm leaves the other arm's warning, though both fold to one source
    let arms = "component App\n  state on = false\n  view\n    image (on ?\n      // exact-accept lower-symbol-platform\n      \"symbol:sf/chevron.right\" :\n      `symbol:sf/${\"chevron.right\"}`)\n";
    let path = app("accepted-arm", "\"ios\": {}, \"web\": {}", "", arms);
    let (plan, warnings) = contract::compile_path_all_warned(&path, false);
    plan.unwrap_or_else(|e| panic!("{e:?}"));
    let lines: Vec<u32> = warnings
        .iter()
        .filter(|w| w.id == "lower-symbol-platform")
        .map(|w| w.span.line)
        .collect();
    assert_eq!(lines, [7], "{warnings:?}");
}
