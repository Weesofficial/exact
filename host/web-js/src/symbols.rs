//! The symbol tables symbols.js draws a bound source from (LLP 1011; LLP
//! 1121 D10): each entry `name: [path, flags]` (bit 0 = filled, bit 1 = mirror
//! in RTL), and an icon's `[path, flags, viewBox, file]` (a path drawn, or a
//! file the page shows), with a fifth `1` for an icon filled even-odd (stage 14 C2).

use exact_plan::Plan;

/// One entry, as JavaScript; an even-odd icon's carries a fifth `1`.
fn entry(
    name: &str,
    path: &str,
    filled: bool,
    mirror: bool,
    view_box: &str,
    file: &str,
    even_odd: bool,
) -> String {
    let j = |s: &str| serde_json::to_string(s).unwrap();
    let flags = u8::from(filled) | (u8::from(mirror) << 1);
    match (view_box, file) {
        ("", "") => format!("{}:[{},{}]", j(name), j(path), flags),
        _ => format!(
            "{}:[{},{},{},{}{}]",
            j(name),
            j(path),
            flags,
            j(view_box),
            j(file),
            if even_odd { ",1" } else { "" }
        ),
    }
}

/// A role's entries: by its name, and (`sf`) by its Apple name as an SF
/// Symbol, which draws the role where no SF Symbol is.
fn role(name: &str, sf: bool) -> Vec<String> {
    let Some((apple, path, filled, mirror)) = exact_kernel::generated::symbol(name) else {
        return Vec::new();
    };
    let mut out = vec![entry(name, path, filled, mirror, "", "", false)];
    if sf && !apple.is_empty() {
        out.push(entry(
            &format!("sf/{apple}"),
            path,
            filled,
            mirror,
            "",
            "",
            false,
        ));
    }
    out
}

/// The plan's table: its icon tokens, by name and by SF Symbol (those come
/// first, as an icon's `sf` does before a role's Apple name), and, when a
/// source is bound, each role the plan's strings name.
pub(crate) fn table(plan: &Plan, bound: bool) -> String {
    let s = |id: u32| plan.strings.get(id as usize).unwrap_or("");
    let mut out: Vec<String> = Vec::new();
    for i in &plan.icons {
        // The row through its one reader, which strips an even-odd icon's
        // marker into its rule (stage 14 C2); a row it can't read is no entry.
        let Some(icon) = exact_runner::icon_of(plan, i) else {
            continue;
        };
        let (path, file) = match icon.path {
            "" => ("", icon.svg),
            path => (path, ""),
        };
        out.push(entry(
            s(i.name.0),
            path,
            true,
            false,
            icon.view_box,
            file,
            icon.even_odd,
        ));
        if !icon.sf.is_empty() {
            out.push(entry(
                &format!("sf/{}", icon.sf),
                path,
                true,
                false,
                icon.view_box,
                file,
                icon.even_odd,
            ));
        }
    }
    if bound {
        for text in &plan.strings {
            out.extend(role(text.strip_prefix("symbol:").unwrap_or(text), false));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    out.retain(|e| seen.insert(e.split(':').next().unwrap_or("").to_string()));
    format!("{{{}}}", out.join(","))
}

/// Whether a string is a symbol's or an app file's source, or starts one.
pub(crate) fn named(text: &str) -> bool {
    text.starts_with("symbol:") || text.starts_with("app:/")
}

/// What one image asks of the page's image modules (rows.rs `image_piece`).
pub(crate) struct Piece {
    /// Its source is bound.
    pub bound: bool,
    /// Its written source is a symbol or an `app:/` file.
    pub start: bool,
    /// It is a tinted raster, or its bound source can be one's
    /// (image-pass.js `template`).
    pub tinted: bool,
    /// Its bound source's own code holds a string that is or starts a
    /// symbol's or an app file's source.
    pub names: bool,
}

/// What image-pass.js needs to know of the plan's sheet. The build says it,
/// so that a page reads no rule of its sheets as it starts (GitHub #2652).
pub(crate) struct Sheet {
    /// The classes whose rule declares `--exact-tint`, spaced: a picture of
    /// one is tinted (image-pass.js `tinted`).
    tinted: String,
    /// A selector for every picture a rule can fit by its box, which is a
    /// rule whose `--exact-tint-size` is a `var()` (css.rs writes it for
    /// `scale-down`): its class, or the `data-exact-media` id of a
    /// breakpoint's rule (image-pass.js `unfit`).
    boxed: String,
}

impl Sheet {
    pub(crate) fn new(classes: &[String], media: &crate::media::Table) -> Sheet {
        let declares = |css: &str, name: &str, value: &str| {
            css.split(';')
                .filter_map(|d| d.strip_prefix(name))
                .any(|v| v.contains(value))
        };
        let of = |name: &'static str, value: &'static str| {
            (classes.iter().enumerate())
                .filter(move |(_, css)| declares(css, name, value))
                .map(|(at, _)| at + 1)
        };
        let boxed = move |css: &str| declares(css, "--exact-tint-size:", "var(");
        Sheet {
            tinted: of("--exact-tint:", "")
                .map(|n| format!("c{n}"))
                .collect::<Vec<_>>()
                .join(" "),
            boxed: of("--exact-tint-size:", "var(")
                .map(|n| format!(".c{n}"))
                .chain(
                    media
                        .ids(boxed)
                        .map(|id| format!("[data-exact-media=\"{id}\"]")),
                )
                .collect::<Vec<_>>()
                .join(","),
        }
    }

    /// `rasters`' arguments (image-pass.js): the two, less what is empty at the end.
    fn arguments(&self) -> String {
        let text = |s: &str| serde_json::to_string(s).unwrap();
        match (self.tinted.as_str(), self.boxed.as_str()) {
            ("", "") => String::new(),
            (tinted, "") => text(tinted),
            (tinted, boxed) => format!("{},{}", text(tinted), text(boxed)),
        }
    }
}

/// What the plan's images ask together.
#[derive(Default)]
pub(crate) struct Use {
    any: bool,
    bound: bool,
    start: bool,
    tinted: bool,
    names: bool,
}

impl Use {
    pub(crate) fn image(&mut self, piece: Option<Piece>) {
        if let Some(piece) = piece {
            self.any = true;
            self.bound |= piece.bound;
            self.start |= piece.start;
            self.tinted |= piece.tinted;
            self.names |= piece.names;
        }
    }

    /// The modules the app imports and their call in the app's body. A link
    /// module comes first: symbols.js reads the runtime's objects off the
    /// link as it starts (symbols-link.js). image-pass.js reads them where it
    /// uses them (image-link.js).
    ///
    /// A plan with an image whose written source is a symbol or an `app:/`
    /// file links symbols.js. One that only binds sources links
    /// image-source.js, which runs symbols.js as a chunk when a source first
    /// names a symbol or a file. The app exports that module's `first`, the
    /// wait a first render began, which the entry makes `exact.ready`
    /// (build.mjs). The module's table holds the plan's own roles where the
    /// plan can name a symbol itself: a bound source's code starts one, the
    /// plan has an icon token, or a string anywhere is a whole one, which a
    /// source may read. A string that only starts one elsewhere is the
    /// tint's own test of its source (contract/lower/src/symbols/ink.rs). A
    /// tinted raster's template is image-pass.js's, alone or handed to
    /// image-source.js for the files a bound source names. Whichever module
    /// starts the pass is told what `sheet` holds: symbols.js only the
    /// tinted classes, since its pass reads every tinted raster.
    pub(crate) fn link(&self, plan: &Plan, sheet: &Sheet) -> Option<(String, String)> {
        const SYMBOLS_LINK: &str = "import\"./symbols-link.js\";";
        const PASS_LINK: &str = "import\"./image-link.js\";";
        const SOURCE: &str = "import{sources as $sources}from\"./image-source.js\";export{first}from\"./image-source.js\";";
        const PASS: &str = "import{rasters as $rasters}from\"./image-pass.js\";";
        let whole = |s: &str| named(s) && s != "symbol:" && s != "app:/";
        let named = self.names || !plan.icons.is_empty() || plan.strings.iter().any(whole);
        let rasters = match self.tinted {
            true => format!("$rasters({})", sheet.arguments()),
            false => String::new(),
        };
        let rasters = rasters.as_str();
        match (self.any, self.start, self.bound) {
            (false, ..) => None,
            (true, true, _) => Some((
                format!("{SYMBOLS_LINK}import{{symbols as $symbols}}from\"./symbols.js\";"),
                match sheet.tinted.as_str() {
                    "" => format!("$symbols({});", table(plan, self.bound)),
                    tinted => format!(
                        "$symbols({},{});",
                        table(plan, self.bound),
                        serde_json::to_string(tinted).unwrap()
                    ),
                },
            )),
            (true, false, true) => {
                let table = table(plan, named);
                let arguments = match (rasters, table.as_str()) {
                    (_, "{}") => rasters.to_string(),
                    ("", _) => format!("null,{table}"),
                    _ => format!("{rasters},{table}"),
                };
                Some((
                    format!(
                        "{SYMBOLS_LINK}{SOURCE}{}",
                        if self.tinted { PASS } else { "" }
                    ),
                    format!("$sources({arguments});"),
                ))
            }
            (true, false, false) => Some((format!("{PASS_LINK}{PASS}"), format!("{rasters};"))),
        }
    }
}

/// Every role, which symbols.js loads when a bound source names one the
/// plan's strings don't (`symbol-roles.js`).
pub(crate) fn every() -> String {
    let roles: Vec<String> = exact_kernel::generated::SYMBOL_ROLES
        .iter()
        .flat_map(|r| role(r, true))
        .collect();
    format!("export default {{{}}};", roles.join(","))
}

pub(crate) fn path_in_source(attrs: &mut Vec<(String, String)>) {
    if attrs
        .iter()
        .any(|(k, v)| k == "data-symbol-source" && v.starts_with("symbol:icon|"))
    {
        attrs.retain(|(k, _)| k != "data-symbol-path");
    }
}

#[cfg(test)]
mod tests {
    use super::table;

    /// Stage 14 C2: an even-odd icon's row is read through
    /// `exact_kernel::Icon`: its entry's path without the marker and a fifth
    /// `1`; a nonzero icon's entry is as before; a row with a rule no reader
    /// knows is no entry.
    #[test]
    fn an_even_odd_icons_entry_carries_its_rule() {
        let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
        b.icon(
            "icon.ring",
            "ring",
            "0 0 24 24",
            "evenodd:M2 2H22V22H2Z M8 8H16V16H8Z",
            "icons/ring.svg",
        );
        b.icon("icon.sq", "", "0 0 24 24", "M2 2H22V22H2Z", "icons/sq.svg");
        b.icon(
            "icon.odd",
            "",
            "0 0 24 24",
            "winding:M0 0h1Z",
            "icons/odd.svg",
        );
        let t = table(&b.finish().unwrap(), false);
        assert!(
            t.contains(r#""icon.ring":["M2 2H22V22H2Z M8 8H16V16H8Z",1,"0 0 24 24","",1]"#),
            "{t}"
        );
        assert!(
            t.contains(r#""sf/ring":["M2 2H22V22H2Z M8 8H16V16H8Z",1,"0 0 24 24","",1]"#),
            "{t}"
        );
        assert!(
            t.contains(r#""icon.sq":["M2 2H22V22H2Z",1,"0 0 24 24",""]"#),
            "{t}"
        );
        assert!(!t.contains("icon.odd") && !t.contains("evenodd:"), "{t}");
    }

    /// Which modules a plan links for its images, and their call.
    #[test]
    fn a_plan_links_symbols_only_for_a_written_symbol() {
        const HEAD: &str =
            "component App\n  state s = \"a\"\n  state on = false\n  view\n    column\n";
        const SOURCE: &str = "(on ? `assets/${s}.png` : \"assets/a.png\")";
        // In the order the app imports them: a link module is first.
        const MODULES: [&str; 5] = [
            "symbols-link",
            "image-link",
            "symbols",
            "image-source",
            "image-pass",
        ];
        let linked = |node: &str| {
            let plan = contract::compile(&format!("{HEAD}      {node}\n")).unwrap();
            let js = crate::emit::emit(&plan, false, false).unwrap().js;
            let mut modules: Vec<(usize, &str)> = MODULES
                .into_iter()
                .filter_map(|m| Some((js.find(&format!("\"./{m}.js\";"))?, m)))
                .collect();
            modules.sort_unstable();
            let modules: Vec<&str> = modules.into_iter().map(|(_, m)| m).collect();
            let call = ["$symbols(", "$sources(", "$rasters("]
                .into_iter()
                .find_map(|f| js.find(f))
                .map(|at| js[at..].split(';').next().unwrap().to_string());
            (
                modules.join(" "),
                call.unwrap_or_default(),
                js.contains("export{first}from\"./image-source.js\";"),
            )
        };
        let share = exact_kernel::generated::symbol("share").unwrap().1;
        let table = format!("{{\"share\":[{share:?},0]}}");
        for (node, modules, call, first) in [
            ("image \"assets/a.png\" width=16 height=16".to_string(), "", String::new(), false),
            (format!("image {SOURCE} width=16 height=16"), "symbols-link image-source", "$sources()".into(), true),
            // The plan names a symbol or a file, whose role is in the table.
            ("image (on ? \"symbol:share\" : \"assets/a.png\") width=16 height=16".into(), "symbols-link image-source", format!("$sources(null,{table})"), true),
            (format!("image {SOURCE} width=16 height=16 alt=(on ? \"app:/data/a.png\" : \"\")"), "symbols-link image-source", "$sources()".into(), true),
            ("image `symbol:${s}` width=16 height=16".into(), "symbols-link image-source", "$sources()".into(), true),
            // A bound source on a picture with a tint is a template from its first raster.
            (format!("image {SOURCE} width=16 height=16 -exact-tint-color=\"#FF0000\""), "symbols-link image-source image-pass", "$sources($rasters())".into(), true),
            (format!("image {SOURCE} width=16 height=16 -exact-tint-color=(on ? \"#FF0000\" : \"#00FF00\")"), "symbols-link image-source image-pass", "$sources($rasters())".into(), true),
            ("image (on ? \"symbol:share\" : \"assets/a.png\") width=16 height=16 -exact-tint-color=\"#FF0000\"".into(), "symbols-link image-source image-pass", format!("$sources($rasters(),{table})"), true),
            // The pass is told the sheet's tinted classes, and which pictures a rule can fit by their box. (A bound
            // source's tint, above, is a row of its own style: its ink follows what the source is.)
            ("image \"assets/a.png\" width=16 height=16 -exact-tint-color=\"#FF0000\"".into(), "image-link image-pass", "$rasters(\"c2\")".into(), false),
            ("image \"assets/a.png\" width=16 height=16 object-fit=\"scale-down\" -exact-tint-color=\"#FF0000\"".into(), "image-link image-pass", "$rasters(\"c2\",\".c2\")".into(), false),
            ("image \"assets/a.png\" width=16 height=16 -exact-tint-color=\"#FF0000\"\n        @media (min-width: 600px)\n          object-fit=\"scale-down\"".into(), "image-link image-pass", "$rasters(\"c2\",\"[data-exact-media=\\\"1\\\"]\")".into(), false),
            ("image \"symbol:share\" width=16 height=16".into(), "symbols-link symbols", "$symbols({})".into(), false),
            ("image \"symbol:share\" width=16 height=16\n      image \"assets/a.png\" width=16 height=16 -exact-tint-color=\"#FF0000\"".into(), "symbols-link symbols", "$symbols({},\"c3\")".into(), false),
        ] {
            assert_eq!(linked(&node), (modules.to_string(), call, first), "{node}");
        }
        // An icon token is a symbol a bound source may name: the table holds it.
        let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
        b.icon("icon.sq", "", "0 0 24 24", "M2 2H22V22H2Z", "icons/sq.svg");
        let mut images = super::Use::default();
        images.image(Some(super::Piece {
            bound: true,
            start: false,
            tinted: false,
            names: false,
        }));
        let sheet = super::Sheet::new(&[], &Default::default());
        let (imports, call) = images.link(&b.finish().unwrap(), &sheet).unwrap();
        assert!(imports.contains("./image-source.js"), "{imports}");
        assert!(call.starts_with("$sources(null,{\"icon.sq\":"), "{call}");
    }

    #[test]
    fn symbol_tables_encode_mirror_bit_for_directional_web_roles() {
        let all = super::every();
        let back = exact_kernel::generated::symbol("back").unwrap();
        let send = exact_kernel::generated::symbol("send").unwrap();
        let star_fill = exact_kernel::generated::symbol("star-fill").unwrap();
        assert!(all.contains(&format!("\"back\":[{:?},2]", back.1)), "{all}");
        assert!(
            all.contains(&format!("\"sf/chevron.backward\":[{:?},2]", back.1)),
            "{all}"
        );
        assert!(all.contains(&format!("\"send\":[{:?},0]", send.1)), "{all}");
        assert!(
            all.contains(&format!("\"star-fill\":[{:?},1]", star_fill.1)),
            "{all}"
        );
    }
}
