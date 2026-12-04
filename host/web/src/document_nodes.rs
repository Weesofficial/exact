//! The build's node table (`.gen/nodes.json`, written by `host/web-js`
//! `node_table.rs`): what the JavaScript runtime gives each plan node's
//! element when it builds it. A document written with it carries the same
//! class and marks, so adopting it writes neither (LLP 1048.000 D6).

use super::NodeTables;
use exact_plan::Plan;
use std::collections::HashMap;

/// One plan node's element as the runtime builds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NodeMarks {
    /// Its static class `c<n>`; 0 for none.
    pub class: u32,
    /// Its static `data-` attributes.
    pub attrs: Vec<(String, String)>,
    /// What the runtime writes beside a bound style row, by the row and in the runtime's order: a mark
    /// (`data-exact-top-width`), a bound z-index's attribute (`data-exact-zi`), or the property a bound font
    /// size keeps a text style's fill in (`--exact-style-line-height`). The flag says that fill is conditional
    /// on the control's shell (`css::text_style::SHELL_LEADING`), which the runtime decides from the node's
    /// literal rows.
    pub bound: Vec<(u16, String, bool)>,
    /// Whether the runtime writes the element's `id` from a binding.
    pub id: bool,
}

/// A plan as a short text: the hash, by the document digest's function, of
/// its encoding without what a bake writes into its resource rows: the
/// answers it compiled (`Plan::without_compiled_values`) and the mark of a
/// row whose source read the store (`reader`). A node table gives each
/// node, by its index, the class and marks the compiler made from that
/// plan's rows, so it is another plan's when this differs: an edit that
/// changes only a style can number the classes anew. What a bake writes is
/// left out because the compiler makes no class or mark from it
/// (`host/web-js/src/node_table.rs` tests it), so a site built from the
/// plan before its bake renders the baked plan, and the reverse.
pub fn plan_digest(plan: &Plan) -> String {
    let mut plan = plan.without_compiled_values();
    for row in &mut plan.resources {
        row.reader = false;
    }
    super::super::digest(&plan.encode(), "", "", "")
}

/// [`plan_digest`] of `plan` without the app it names; `None` for a plan that names none.
pub fn unnamed_digest(plan: &Plan) -> Option<String> {
    (!plan.app_id.is_empty()).then(|| {
        let mut plan = plan.clone();
        plan.app_id.clear();
        plan_digest(&plan)
    })
}

/// A node's declared `z-index` as the paint pass keeps it (paint.js: `data-exact-zi`, and a paint summary's):
/// clamped to ±`paint_order::Z_MAX`, whether or not it applies to the box, and `None` for `auto`.
pub(crate) fn z_index(style: &exact_kernel::StyleProps) -> Option<i32> {
    use exact_kernel::paint_order::Z_MAX;
    let declared = style.mask.has(exact_kernel::StyleId::ZIndex);
    style
        .z_index
        .filter(|_| declared)
        .map(|z| z.clamp(-Z_MAX, Z_MAX))
}

impl NodeTables {
    /// The table `.gen/nodes.json` holds, without its media asset hashes;
    /// `None` when the text is not one.
    pub fn parse(json: &[u8]) -> Option<NodeTables> {
        let table: serde_json::Value = serde_json::from_slice(json).ok()?;
        let media = table
            .get("media")?
            .as_object()?
            .iter()
            .map(|(node, id)| Some((node.parse().ok()?, usize::try_from(id.as_u64()?).ok()?)))
            .collect::<Option<HashMap<u32, usize>>>()?;
        let nodes = table
            .get("nodes")?
            .as_object()?
            .iter()
            .map(|(node, marks)| {
                let attrs = marks
                    .get("attrs")?
                    .as_array()?
                    .iter()
                    .map(|pair| {
                        Some((pair.get(0)?.as_str()?.into(), pair.get(1)?.as_str()?.into()))
                    })
                    .collect::<Option<Vec<(String, String)>>>()?;
                let class = u32::try_from(marks.get("class")?.as_u64()?).ok()?;
                let bound = match marks.get("bound") {
                    Some(bound) => bound
                        .as_array()?
                        .iter()
                        .map(|entry| {
                            let row = u16::try_from(entry.get(0)?.as_u64()?).ok()?;
                            let shell = entry.get(2).and_then(|shell| shell.as_bool());
                            Some((row, entry.get(1)?.as_str()?.into(), shell == Some(true)))
                        })
                        .collect::<Option<Vec<(u16, String, bool)>>>()?,
                    None => Vec::new(),
                };
                let marks = NodeMarks {
                    class,
                    attrs,
                    bound,
                    id: marks.get("id").and_then(|id| id.as_bool()) == Some(true),
                };
                Some((node.parse().ok()?, marks))
            })
            .collect::<Option<HashMap<u32, NodeMarks>>>()?;
        Some(NodeTables {
            media,
            nodes,
            sites: table.get("sites")?.as_bool()?,
            plan: table.get("plan")?.as_str()?.into(),
            unnamed: table
                .get("unnamed")
                .and_then(|digest| Some(digest.as_str()?.into())),
            media_assets: HashMap::new(),
        })
    }

    /// Whether the table was built from `plan`, or from `plan` before or after a bake named it: a plan compiled
    /// with no `app.json` names no app, and its bake names it after its data source (`contract::bake`), which
    /// is the directory's derived id or `app.ts`'s `appId`. Two plans that each name an app are one only when
    /// they name the same.
    pub fn of(&self, plan: &Plan) -> bool {
        let own = plan_digest(plan);
        self.plan == own
            || match plan.app_id.is_empty() {
                true => self.unnamed.as_deref() == Some(&own),
                false => unnamed_digest(plan).as_deref() == Some(&self.plan),
            }
    }

    /// Adds to `attrs`, the attributes of the element written for plan
    /// node `site`, the class and marks the runtime gives that element
    /// and the document did not write. An authored `class` stays the
    /// element's only one, as the runtime leaves it, and a link's
    /// `data-view` is the document's to write, after these.
    pub fn mark(&self, site: u32, attrs: &mut Vec<(String, Option<String>)>) {
        let has =
            |attrs: &[(String, Option<String>)], name: &str| attrs.iter().any(|(n, _)| n == name);
        // A development build's elements name their plan node (LLP 1012.001.000 D6).
        if self.sites {
            attrs.push(("data-site".into(), Some(site.to_string())));
        }
        let Some(marks) = self.nodes.get(&site) else {
            return;
        };
        if marks.class != 0 && !has(attrs, "class") {
            attrs.push(("class".into(), Some(format!("c{}", marks.class))));
        }
        for (name, value) in &marks.attrs {
            if name != "data-view" && !has(attrs, name) {
                attrs.push((name.clone(), Some(value.clone())));
            }
        }
    }

    /// Whether the element of plan node `site` has an `id` its author bound. The JavaScript runtime gives that
    /// element the id's value (tree.js `P`), where a literal `id` of an SVG element is a DOM id of the
    /// template's ([`NodeTables::view`]) beside `data-exact-id`, the name its author wrote (host/web-js
    /// `rows.rs` `exact_id`), and the runtime's template names a reference's target among the literal ids
    /// alone. So the document writes a bound id as it is held, and a reference (`url(#…)`, `href="#…"`) that no
    /// literal id answers as its author wrote it. Two bound ids that hold one value are two elements of one DOM
    /// id, as in the runtime.
    pub fn binds_id(&self, site: exact_plan::NodesId) -> bool {
        self.nodes.get(&site.0).is_some_and(|marks| marks.id)
    }

    /// The view a document for the JavaScript runtime names the DOM id of plan node `site`'s element for: the one
    /// the runtime's template holds for that node (host/web-js `style.rs` `static_tree`). The element's literal
    /// `id` and each reference to it are then what the runtime's `h` attributes and static class say, and
    /// adopting them writes neither. The elements a `for` makes of one node share that DOM id, as they do in the
    /// runtime, and a reference in any of them reaches the first in the document.
    pub fn view(site: exact_plan::NodesId) -> exact_kernel::ViewId {
        site.0 + 1
    }

    /// [`NodeTables::mark`], and then what the runtime writes on the element beside its bound style rows
    /// (host/web-js `rows.rs` `style_row`), as `node` holds them. A mark is there while its row is declared,
    /// a clear included, and `data-exact-hidden` while the display is `none`; rows that share a mark share
    /// one answer, which is there while any of them says so. A bound font size adds to `style` the property
    /// its text style's fill is kept in, and a filled row that holds nothing is written as that property. A
    /// bound `z-index` is `data-exact-zi` with its integer ([`z_index`]), which paint.js reads.
    pub fn write(
        &self,
        site: u32,
        node: &exact_kernel::NodeFacts<'_>,
        attrs: &mut Vec<(String, Option<String>)>,
        style: &mut String,
    ) {
        use exact_kernel::StyleId;
        self.mark(site, attrs);
        let bound = self.nodes.get(&site).map_or(&[][..], |marks| &marks.bound);
        let says = |row: u16| match StyleId::from_bit(u32::from(row)) {
            Some(StyleId::Display) => node.style.display == exact_kernel::Display::None,
            Some(id) => node.style.written.has(id),
            None => false,
        };
        for (at, (_, name, shell)) in bound.iter().enumerate() {
            if let Some(filled) = name.strip_prefix("--exact-style-") {
                let Some((id, value)) = crate::css::text_style::bound_fill(node, filled, *shell)
                else {
                    continue;
                };
                if !node.style.mask.has(id) && !node.style.written.has(id) {
                    // The document's own declaration of the row is its fill, said directly.
                    let own = match style.starts_with(&format!("{filled}:")) {
                        true => Some(0),
                        false => style.find(&format!(";{filled}:")).map(|at| at + 1),
                    };
                    if let Some(own) = own {
                        let end = style[own..]
                            .find(';')
                            .map_or(style.len(), |end| own + end + 1);
                        style.replace_range(own..end, "");
                    }
                    style.push_str(&format!("{filled}:var({name});"));
                }
                style.push_str(&format!("{name}:{value};"));
            } else if name == "data-exact-zi" {
                attrs.retain(|(n, _)| n != name);
                if let Some(z) = z_index(node.style) {
                    attrs.push((name.clone(), Some(z.to_string())));
                }
            } else if !bound[..at].iter().any(|(_, earlier, _)| earlier == name) {
                attrs.retain(|(n, _)| n != name);
                if bound.iter().any(|(row, n, _)| n == name && says(*row)) {
                    attrs.push((name.clone(), None));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_parses_and_marks_what_the_document_left_out() {
        let table = NodeTables::parse(
            br#"{"plan":"00","sites":true,"media":{"4":2},"nodes":{"4":{"class":7,"attrs":[["data-exact-f","2050"],["data-testid","built"],["data-view",""]]}}}"#,
        )
        .unwrap();
        assert_eq!(table.media.get(&4), Some(&2));
        // The table's `data-view` is a link's own, which the document writes once with the view's id.
        let mut attrs = vec![("data-testid".into(), Some("live".into()))];
        table.mark(4, &mut attrs);
        let text = |attrs: &[(String, Option<String>)]| {
            attrs
                .iter()
                .map(|(name, value)| format!("{name}={}", value.as_deref().unwrap_or("")))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            text(&attrs),
            "data-testid=live data-site=4 class=c7 data-exact-f=2050"
        );
        // An authored class is the element's own, and a node the table lacks gets only its site.
        let mut authored = vec![("class".into(), Some("mine".into()))];
        table.mark(4, &mut authored);
        assert_eq!(
            text(&authored),
            "class=mine data-site=4 data-exact-f=2050 data-testid=built"
        );
        let mut other = Vec::new();
        table.mark(5, &mut other);
        assert_eq!(text(&other), "data-site=5");
        assert!(NodeTables::parse(br#"{"media":{}}"#).is_none());
    }
}
