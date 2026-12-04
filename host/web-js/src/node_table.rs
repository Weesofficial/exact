//! The build's node table (`.gen/nodes.json`): what the runtime gives each plan node's element when it builds it, for
//! a renderer that writes the element without running the runtime (`host/render`, through `exact_web::document`
//! `NodeTables`). Its served element then has the class and marks adoption would have written (LLP 1048.000 D6).

use exact_plan::Plan;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct Table(
    BTreeMap<u32, serde_json::Value>,
    BTreeMap<u32, Vec<(u16, String, bool)>>,
    BTreeSet<u32>,
);

impl Table {
    /// Node `node`'s runtime writes `name` beside its bound style row `row`: a mark, a bound z-index's
    /// `data-exact-zi`, or the property a bound font size keeps a text style's fill in, `shell` where that fill
    /// is conditional on the control's shell. In the order the runtime's bindings run.
    pub(crate) fn bind(&mut self, node: u32, row: u16, name: &str, shell: bool) {
        let bound = self.1.entry(node).or_default();
        if !bound.iter().any(|(r, n, _)| *r == row && n == name) {
            bound.push((row, name.into(), shell));
        }
    }

    /// Node `node`'s runtime writes `prop` from a binding. The table keeps it of an `id` alone.
    pub(crate) fn prop(&mut self, node: u32, prop: exact_kernel::PropId) {
        if prop == exact_kernel::PropId::Id {
            self.2.insert(node);
        }
    }

    /// Node `node`'s static class (`"0"` for none) and the `data-` attributes of its element.
    pub(crate) fn record(&mut self, node: u32, class: &str, attrs: &[(String, String)]) {
        let marks: Vec<_> = attrs
            .iter()
            .filter(|(name, _)| name.starts_with("data-"))
            .collect();
        let class: u32 = class.parse().unwrap_or(0);
        if class != 0 || !marks.is_empty() {
            self.0
                .insert(node, serde_json::json!({ "class": class, "attrs": marks }));
        }
    }

    /// The table with each node's `data-exact-media` id; `sites` says a development build's elements name their plan
    /// node. `plan` is the plan it was built from, which a reader checks against its own, and `unnamed` that plan
    /// without the app it names, which a reader whose plan names none checks.
    pub(crate) fn json(&self, plan: &Plan, media: &BTreeMap<u32, usize>, sites: bool) -> String {
        let mut nodes = self.0.clone();
        let mut entry = |node: u32, key: &str, value: serde_json::Value| {
            nodes
                .entry(node)
                .or_insert_with(|| serde_json::json!({ "class": 0, "attrs": [] }))[key] = value;
        };
        for (node, bound) in &self.1 {
            entry(*node, "bound", serde_json::json!(bound));
        }
        for node in &self.2 {
            entry(*node, "id", true.into());
        }
        let mut table = serde_json::json!({
            "plan": exact_web::document::plan_digest(plan),
            "sites": sites,
            "media": media,
            "nodes": nodes,
        });
        if let Some(unnamed) = exact_web::document::unnamed_digest(plan) {
            table["unnamed"] = unnamed.into();
        }
        table.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    /// A node's entry holds what `h` gives its element: the class of its static rows and its `data-` attributes, the
    /// look set among them; a development build says its elements name their nodes; a node with neither a class nor a
    /// mark has no entry.
    #[test]
    fn the_table_holds_each_nodes_class_and_marks() {
        let plan = contract::compile(
            "component App\n  action go\n  view\n    column overflow-y=\"auto\" height=300 press=go testId=\"scroller\"\n      :hover\n        opacity = 0.5\n      text \"x\"\n",
        )
        .unwrap();
        let out = crate::emit::emit(&plan, false, false).unwrap();
        let table: serde_json::Value = serde_json::from_str(&out.nodes).unwrap();
        assert_eq!(table["plan"], exact_web::document::plan_digest(&plan));
        assert_eq!(table["sites"], false);
        let column = &table["nodes"]["0"];
        let class = column["class"].as_u64().unwrap();
        assert!(out.css.contains(&format!(".c{class}{{")), "{}", out.css);
        let attrs = column["attrs"].as_array().unwrap();
        let attr = |name: &str| {
            attrs
                .iter()
                .find(|pair| pair[0] == name)
                .map(|pair| pair[1].as_str().unwrap())
        };
        assert_eq!(attr("data-exact-looks"), Some("1"), "{column}");
        assert_eq!(attr("data-testid"), Some("scroller"), "{column}");
        assert!(
            attr("tabindex").is_none(),
            "only `data-` attributes: {column}"
        );
        let dev = crate::emit::emit(&plan, true, false).unwrap();
        let dev: serde_json::Value = serde_json::from_str(&dev.nodes).unwrap();
        assert_eq!(dev["sites"], true, "{dev}");
    }

    /// `source`'s first page as the render host writes it with the build's table, from a kernel and from the
    /// tree a render without one holds, and as the wasm runtime's document has it, which is written with none.
    fn served(source: &str) -> (String, String) {
        use exact_web::document::{project_for_js_with, project_tree, NodeTables, Writing};
        let plan = contract::compile(source).unwrap();
        let out = crate::emit::emit(&plan, false, false).unwrap();
        let tables = NodeTables::parse(out.nodes.as_bytes()).unwrap();
        exact_web::link(exact_web_capabilities::ALL);
        let (mut host, _) =
            exact_web::Host::boot(&plan.encode(), (), Default::default(), "/").unwrap();
        let root = project_for_js_with(host.runner(), Some(&tables))
            .unwrap()
            .root;
        // A page the tree cannot hold is rendered with a kernel.
        if let Ok(tree) = host.runner_mut().document_tree() {
            let writing = Writing {
                js_target: true,
                tables: Some(&tables),
                ..Default::default()
            };
            let (free, _) = project_tree(&tree, host.runner(), writing).unwrap();
            assert_eq!(free.root, root);
        }
        (root, host.document().unwrap().root)
    }

    /// The render host's element carries what the runtime writes beside a bound row, so adopting it writes none:
    /// the mark of a declared row, the sizing mark of an image while one of its bound rows holds a value or a
    /// literal row sizes it, and the property a bound font size keeps its text style's fill in while the filled
    /// row is bound as well. A row that holds nothing brings no mark.
    #[test]
    fn a_served_element_carries_what_the_runtime_writes_beside_its_bound_rows() {
        let (root, bare) = served(
            "component App\n  state size = \"-exact-title1\"\n  state lead = 2\n  state edge = 1\n  state ar = 2\n  state on = false\n  view\n    column\n      text \"a\" font-size=size line-height=lead\n      column border-top-width=edge border-top-style=\"solid\" border-bottom-width=(on ? 1 : none)\n        text \"c\"\n      image \"assets/x.png\" width=32 aspect-ratio=ar flex-grow=(on ? 1 : none)\n      image \"symbol:star\" aspect-ratio=1 flex-grow=(on ? 1 : none)\n",
        );
        for (written, times) in [
            ("--exact-style-line-height:var(--exact-said-line-height,", 1),
            (" data-exact-top-width ", 1),
            (" data-symbol-sized ", 2),
            ("data-exact-bottom-width", 0),
        ] {
            assert_eq!(root.matches(written).count(), times, "{written}: {root}");
        }
        // Without the table the document has none of them, as the wasm runtime's has not.
        assert!(
            !bare.contains("--exact-style-") && !bare.contains("data-exact-top-width"),
            "{bare}"
        );
    }

    /// A bound `z-index` is served as the runtime writes it for the paint pass (`data-exact-zi`): the integer the
    /// node holds, clamped as the paint summary's, whether or not it applies to the box. `auto` and a value the
    /// row does not take are no attribute.
    #[test]
    fn a_served_element_carries_its_bound_z_index() {
        let (root, bare) = served(
            "component App\n  state layer = 20\n  state top = 2147483647\n  state flat = \"auto\"\n  state far = 3000000000\n  view\n    column\n      view position=\"relative\" z-index=layer testId=\"layered\"\n      view position=\"relative\" z-index=top testId=\"top\"\n      view position=\"relative\" z-index=flat testId=\"flat\"\n      view position=\"relative\" z-index=far testId=\"far\"\n      view\n        view z-index=layer testId=\"unapplied\"\n",
        );
        let z = |id: &str| {
            let at = root.find(&format!(" data-testid=\"{id}\"")).unwrap();
            let tag = &root[root[..at].rfind('<').unwrap()..at + root[at..].find('>').unwrap()];
            let z = tag.split_once(" data-exact-zi=\"")?.1;
            Some(z[..z.find('"')?].to_string())
        };
        let served: Vec<_> = ["layered", "top", "flat", "far", "unapplied"]
            .map(z)
            .into_iter()
            .map(|z| z.unwrap_or_default())
            .collect();
        assert_eq!(served, ["20", "2147483645", "", "", "20"], "{root}");
        assert!(!bare.contains("data-exact-zi"), "{bare}");
    }

    /// A row that waits to adopt is decided by its served paint summary, which says that a bound row makes it
    /// stack. A `z-index` beside that row does not stand for it: it applies only to a positioned node or a flex
    /// or grid item, which the runtime decides from the summary's other facts.
    #[test]
    fn a_served_summary_says_a_bound_row_stacks_beside_a_z_index() {
        let (root, _) = served(
            "component App\n  state fade = 0.5\n  view\n    view\n      view opacity=fade z-index=1\n        view position=\"absolute\" z-index=-1 width=10 height=10\n",
        );
        let bits = root
            .split("data-exact-paint=\"[")
            .filter_map(|summary| summary.split_once(','))
            .find(|(_, z)| z.starts_with("&quot;1&quot;]"))
            .and_then(|(bits, _)| bits.parse::<u32>().ok());
        assert_eq!(bits.map(|bits| bits & 2), Some(2), "{root}");
    }

    /// And that a bound `position` takes it out of flow, which with its `wrap-flow` makes it the exclusion the
    /// paragraph beside it stacks for (paint.js `excludes`).
    #[test]
    fn a_served_summary_says_a_bound_position_is_out_of_flow() {
        let (root, _) = served(
            "component App\n  state pos = \"absolute\"\n  view\n    view\n      view position=pos wrap-flow=\"both\" width=10 height=10\n      text \"beside\"\n",
        );
        let summaries: Vec<u32> = root
            .split("data-exact-paint=\"[")
            .filter_map(|summary| summary.split_once(',')?.0.parse().ok())
            .collect();
        assert!(summaries.iter().any(|bits| bits & 1537 == 1537), "{root}");
    }

    /// An SVG element's bound `id` is served as the runtime writes it, its value, and a paint or an `href` that
    /// names it as its author wrote it. A literal `id` stays the element's own, and a reference to it that one.
    #[test]
    fn a_served_svg_element_has_its_bound_id_and_a_reference_names_it() {
        let (root, bare) = served(
            "component App\n  state gid = \"shade\"\n  view\n    svg viewBox=\"0 0 24 24\"\n      defs\n        linearGradient id=gid\n          stop offset=0 stop-color=\"#000000\"\n        linearGradient id=\"again\" href=\"#shade\"\n      path d=\"M0 0H24V24H0Z\" fill=\"url(#shade)\"\n      path d=\"M0 0H24V24H0Z\" fill=\"url(#again)\"\n",
        );
        let again = root.split(" data-exact-id=\"again\"").next().unwrap();
        let again = &again[again.rfind(" id=\"").unwrap() + 5..again.len() - 1];
        assert!(again.starts_with('x'), "{root}");
        for written in [" id=\"shade\"", " href=\"#shade\"", "fill:url(#shade)"] {
            assert_eq!(root.matches(written).count(), 1, "{written}: {root}");
        }
        assert!(root.contains(&format!("fill:url(#{again})")), "{root}");
        // The wasm runtime's document names every element by its DOM id.
        assert!(
            !bare.contains("shade") && bare.contains("fill:url(#x"),
            "{bare}"
        );
        // An SVG that is itself named by a bound id is an instance's target under that name.
        let (root, _) = served(
            "component App\n  state name = \"icon\"\n  view\n    column\n      svg id=name viewBox=\"0 0 24 24\"\n        path d=\"M0 0H24V24H0Z\"\n      svg viewBox=\"0 0 24 24\"\n        use href=\"#icon\"\n",
        );
        assert!(
            root.contains(" id=\"icon\"") && root.contains(" href=\"#icon\""),
            "{root}"
        );
    }

    /// A literal SVG `id` is served under the DOM id the runtime's template names its plan node by, which the
    /// node's static class and `href` name too, however many views come before the element: a keyed list's rows,
    /// and the earlier copies of what a list repeats. The wasm runtime's document names each element for its view.
    #[test]
    fn a_served_literal_svg_id_is_the_templates() {
        let source = "component App\n  state items = [\"a\", \"b\"]\n  view\n    column\n      for t in items key=t\n        text t\n      for t in items key=t\n        svg viewBox=\"0 0 24 24\"\n          defs\n            linearGradient id=\"fade\"\n              stop offset=0 stop-color=\"#000000\"\n            linearGradient id=\"again\" href=\"#fade\"\n          path d=\"M0 0H24V24H0Z\" fill=\"url(#fade)\" stroke=\"url(#again)\"\n";
        let css = crate::emit::emit(&contract::compile(source).unwrap(), false, false)
            .unwrap()
            .css;
        let (root, bare) = served(source);
        let ids = |html: &str, name: &str| -> Vec<String> {
            html.split(&format!(" data-exact-id=\"{name}\""))
                .filter_map(|before| {
                    let tag = &before[before.rfind('<')?..];
                    let id = &tag[tag.find(" id=\"")? + 5..];
                    Some(id[..id.find('"')?].to_string())
                })
                .collect()
        };
        let (fade, again) = (ids(&root, "fade"), ids(&root, "again"));
        assert_eq!((fade.len(), again.len()), (2, 2), "{root}");
        assert!(fade[0] == fade[1] && again[0] == again[1], "{root}");
        for class in [
            format!("fill:url(#{});", fade[0]),
            format!("stroke:url(#{});", again[0]),
        ] {
            assert!(css.contains(&class), "{class}: {css}");
            assert_eq!(root.matches(&class).count(), 2, "{class}: {root}");
        }
        assert_eq!(
            root.matches(&format!(" href=\"#{}\"", fade[0])).count(),
            2,
            "{root}"
        );
        let views: BTreeSet<&str> = bare
            .split(" id=\"x")
            .skip(1)
            .filter_map(|id| id.split('"').next())
            .collect();
        assert_eq!(views.len(), 4, "{bare}");
    }

    /// The runtime's template names a reference's target among the literal ids alone, so a bound `id` that holds
    /// a literal one's name takes no reference from it, however near: the paint and the `href` are the literal's.
    #[test]
    fn a_reference_names_a_literal_id_before_a_bound_one_of_its_value() {
        let (root, _) = served(
            "component App\n  state gid = \"shade\"\n  view\n    svg viewBox=\"0 0 24 24\"\n      defs\n        linearGradient id=\"shade\"\n          stop offset=0 stop-color=\"#000000\"\n      g\n        linearGradient id=gid\n          stop offset=0 stop-color=\"#ffffff\"\n        linearGradient id=\"again\" href=\"#shade\"\n        path d=\"M0 0H24V24H0Z\" fill=\"url(#shade)\"\n",
        );
        let literal = root.split(" data-exact-id=\"shade\"").next().unwrap();
        let literal = &literal[literal.rfind(" id=\"").unwrap() + 5..literal.len() - 1];
        assert!(
            literal.starts_with('x') && root.contains(" id=\"shade\""),
            "{root}"
        );
        for written in [
            format!(" href=\"#{literal}\""),
            format!("fill:url(#{literal})"),
        ] {
            assert_eq!(root.matches(&written).count(), 1, "{written}: {root}");
        }
    }

    /// A bound font size's fill is conditional on what the runtime's template is: on the shell's leading for a
    /// `select` whose bound `multiple` makes it a list, as for one that is none. And a filled row that is bound
    /// and holds nothing is written as the property the fill is kept in, which the runtime's binding writes.
    #[test]
    fn a_served_fill_is_the_templates_and_an_unheld_row_names_it() {
        let (root, _) = served(
            "component App\n  state many = true\n  state size = \"-exact-title1\"\n  state lead = 2\n  state on = false\n  view\n    column\n      select multiple=many font-size=size line-height=lead\n        option \"A\" value=\"a\"\n      text \"t\" font-size=size line-height=(on ? 2 : none)\n      text \"u\" font-size=lead font-weight=(on ? 600 : none)\n",
        );
        for written in [
            "--exact-style-line-height:var(--exact-shell-line-height,",
            "line-height:var(--exact-style-line-height);--exact-style-line-height:var(--exact-said-line-height,",
            "font-weight:var(--exact-style-font-weight);--exact-style-font-weight:initial;",
        ] {
            assert_eq!(root.matches(written).count(), 1, "{written}: {root}");
        }
        assert!(
            !root.contains(";line-height:var(--exact-said-line-height,"),
            "{root}"
        );
    }

    /// A table is its plan's alone. An edit that only styles a node keeps every node where it was and numbers the
    /// classes anew, so the table from before it would put another element's class on each: it is not the edited
    /// plan's, nor is a table that marks nothing. A plan read back from its bytes, as a render host has it, is the
    /// same plan.
    #[test]
    fn a_table_from_before_a_style_edit_is_not_the_edited_plans() {
        let source = "component App\n  view\n    column\n      text \"a\"\n      text \"b\" color=\"#aa0000\"\n";
        let plan = contract::compile(source).unwrap();
        let edited =
            contract::compile(&source.replace("\"a\"", "\"a\" color=\"#0000aa\"")).unwrap();
        let table = |plan: &exact_plan::Plan| crate::emit::emit(plan, false, false).unwrap().nodes;
        let class = |nodes: &str| {
            serde_json::from_str::<serde_json::Value>(nodes).unwrap()["nodes"]["2"]["class"].clone()
        };
        assert_ne!(class(&table(&plan)), class(&table(&edited)));
        let before = exact_web::document::NodeTables::parse(table(&plan).as_bytes()).unwrap();
        assert!(before.of(&plan));
        assert!(before.of(&exact_plan::Plan::decode(&plan.encode()).unwrap()));
        assert!(!before.of(&edited));
        let nothing = br#"{"plan":"","sites":false,"media":{},"nodes":{}}"#;
        assert!(!exact_web::document::NodeTables::parse(nothing)
            .unwrap()
            .of(&plan));
    }

    /// A bake writes the answers its sources settled on into the plan's resource rows, and marks a row whose source
    /// read the store a reader (`set_resource_reader`; the test marks one). The compiler reads them only for the
    /// page's script (a resource's first value, the Markdown it prepares, a reader's constructor), never for a
    /// class or a mark, so the table of the plan before the bake is the baked plan's, byte for byte.
    #[test]
    fn a_table_is_also_its_plans_with_a_bakes_answers() {
        use exact_plan::Value;
        struct Hello;
        impl exact_runner::DataSource for Hello {
            fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, exact_runner::DataError> {
                Ok(Value::Record(vec![Value::str("**Hello**")].into()))
            }
        }
        let plan = contract::compile(
            "shape Greeting\n  text: string\n\ncomponent App\n  resource greeting = hello() as shape Greeting else empty()\n  view\n    column padding=8\n      text greeting.text color=\"#aa0000\"\n      text greeting.text markup=\"markdown\" testId=\"body\"\n",
        )
        .unwrap();
        let mut baked = contract::bake(plan.clone(), Hello).unwrap();
        assert!(baked.resources.iter().any(|row| row.initial.len > 0));
        baked.resources[0].reader = true;
        let out = |plan: &exact_plan::Plan| crate::emit::emit(plan, false, false).unwrap();
        for answered in ["Hello", "$reader("] {
            assert!(out(&baked).js.contains(answered) && !out(&plan).js.contains(answered));
        }
        assert_eq!(out(&baked).nodes, out(&plan).nodes);
        let table = exact_web::document::NodeTables::parse(out(&plan).nodes.as_bytes()).unwrap();
        assert!(table.of(&baked));
    }

    /// An app with no `app.json` compiles to a plan that names no app, which is the plan a web build makes its table
    /// from. A bake names it after its data source (`contract::bake`): here the manifest's derived id, as
    /// `exact-js-bake` passes it. The table is the baked plan's as well, and another source's plan is still not.
    /// A build may also take the baked plan (`build.mjs --plan`), and its table is the unnamed plan's.
    #[test]
    fn a_table_is_also_its_plans_with_the_name_a_bake_gives_an_unnamed_app() {
        use exact_plan::Value;
        struct Named(String);
        impl exact_runner::DataSource for Named {
            fn app_id(&self) -> &str {
                &self.0
            }
            fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, exact_runner::DataError> {
                Ok(Value::str(""))
            }
        }
        let dir = std::env::temp_dir().join(format!("exact-web-js-unnamed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let compiled = |source: &str| {
            std::fs::write(dir.join("app.contract"), source).unwrap();
            contract::compile_path_all(&dir.join("app.contract"), false)
                .unwrap()
                .0
        };
        let plan = compiled("component App\n  view\n    column padding=8\n      text \"a\"\n");
        let other = compiled("component App\n  view\n    column padding=9\n      text \"a\"\n");
        let id = contract::Manifest::read(&dir).unwrap().id;
        std::fs::remove_dir_all(&dir).unwrap();
        let baked = contract::bake(plan.clone(), Named(id.clone())).unwrap();
        assert!(plan.app_id.is_empty() && !id.is_empty() && baked.app_id == id);
        let nodes = crate::emit::emit(&plan, false, false).unwrap().nodes;
        let table = exact_web::document::NodeTables::parse(nodes.as_bytes()).unwrap();
        assert!(table.of(&baked));
        let other = contract::bake(other, Named(id)).unwrap();
        assert!(!table.of(&other));
        // And a table made from the baked plan is the unnamed plan's, and not another source's.
        let nodes = |plan| crate::emit::emit(plan, false, false).unwrap().nodes;
        let table = |plan| exact_web::document::NodeTables::parse(nodes(plan).as_bytes()).unwrap();
        assert!(table(&baked).of(&plan));
        assert!(!table(&other).of(&plan));
    }
}
