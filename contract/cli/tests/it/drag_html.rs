//! A drag's formatted text (LLP 1094.000 D19): the compiler admits only the
//! author's markup, with data as escaped text and CSS values, and the runner hands each host
//! its canonical form, its pictures admitted against the drag's files or
//! pictures, read again when they change.

use crate::source::{boxed, Source};
use exact_kernel::{Kernel, PropId};
use exact_plan::Value;
use exact_runner::page::Platform;
use exact_runner::{DataError, DataSource, Event, Runner};

struct Grants;

impl DataSource for Grants {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
    fn grants(&self) -> &str {
        "fs.read app:/data\n"
    }
}

/// A component whose node `card` carries `attrs`' `DataTransfer`, with places,
/// a count and a flag in scope.
fn source(data_transfer: &str) -> String {
    format!(
        r#"shape Place
  name: string
  photo: string

fn caption(p: Place): string = `<p><i>${{escapeHtml(p.name)}}</i></p>`
fn raw(p: Place): string = `<p>${{p.name}}</p>`

component App
  state places = [Place(name="Fuji & <Rainier>", photo="app:/data/fuji.jpg"), Place(name="Hood", photo="app:/data/hood.jpg")]
  state count = 2
  state name = "Fuji & <Rainier>"
  state withFiles = true
  state bold = true
  derive title = bold ? "<b>Peaks</b>" : "Peaks"
  derive label = name
  action toggle
    withFiles = not withFiles
  view
    column
      row testId="card" draggable=true dataTransfer={data_transfer}
        text "Peaks"
      button "Toggle" press=toggle testId="toggle"
"#
    )
}

fn compiled(data_transfer: &str) -> Result<(), (String, String)> {
    contract::compile(&source(data_transfer))
        .map(|_| ())
        .map_err(|e| (e.id, e.message))
}

fn boot(data_transfer: &str) -> Runner<Source> {
    let plan = contract::compile(&source(data_transfer)).unwrap();
    let plan = contract::bake(plan, boxed(Grants)).unwrap();
    Platform::Ios.boot(|| {
        Runner::boot(
            plan,
            boxed(Grants),
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap()
    })
}

fn view(r: &Runner<Source>, test_id: &str) -> u32 {
    let key = r.kernel().find_by_test_id(test_id)[0];
    r.kernel().node_by_key(key).unwrap().id
}

fn held(r: &Runner<Source>, prop: PropId) -> Option<String> {
    let key = r.kernel().find_by_test_id("card")[0];
    r.kernel()
        .node_by_key(key)
        .unwrap()
        .props
        .str(prop)
        .map(str::to_string)
}

fn refusals(r: &Runner<Source>) -> Vec<String> {
    r.journal()
        .filter_map(|l| l.find("drag: refused").map(|at| l[at..].to_string()))
        .collect()
}

#[test]
fn the_markup_is_the_authors_and_data_only_escaped_text_or_css_values() {
    for admitted in [
        r#"DataTransfer(text="Peaks", html="<p><b>Peaks</b> &amp; more</p>")"#,
        r#"DataTransfer(text="Peaks", html=`<p>${count} of ${escapeHtml(name)}</p>`)"#,
        r#"DataTransfer(text="Peaks", html=`${title}${places.map(p => `<p>${escapeHtml(p.name)}</p><img src="${escapeHtml(p.photo)}" alt="${escapeHtml(p.name)}">`).join("")}`, files=places.map(p => p.photo))"#,
        r#"DataTransfer(text="Peaks", html=`${bold ? "<b>a</b>" : "a"}${places.map(p => caption(p)).join("")}`)"#,
        r#"DataTransfer(text="Peaks", html=`<a href="https://example.com/${escapeHtml(name)}">a</a>`)"#,
        r#"DataTransfer(text="Peaks", html=`<p style="color: ${cssValue(name)}; margin-left: ${count}px">a</p>`)"#,
    ] {
        assert_eq!(compiled(admitted), Ok(()), "{admitted}");
    }
    for (refused, says) in [
        (r#"DataTransfer(text="Peaks", html=name)"#, "which is data"),
        (
            r#"DataTransfer(text="Peaks", html=`<p>${name}</p>`)"#,
            "which is data",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`<img src=${escapeHtml(name)}>`)"#,
            "without quotes",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`<img ${escapeHtml(name)}>`)"#,
            "where an interpolation stands",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`<b>${bold ? "<p>a</p>" : ""}</b>`)"#,
            "puts a `p` inside a `b`",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`${bold ? "<b>" : ""}a`)"#,
            "opens a `b` it does not close",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`${label}`)"#,
            "which is data",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`${places.map(p => raw(p)).join("")}`)"#,
            "in `fn raw`",
        ),
        (
            r#"DataTransfer(text="Peaks", html="<font>a</font>")"#,
            "has a `font`",
        ),
        (
            r#"DataTransfer(text="Peaks", html="<p style=\"display: none\">a</p>")"#,
            "`display` is a property a drag's formatted text does not carry",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`<p style="color: ${escapeHtml(name)}">a</p>`)"#,
            "puts `escapeHtml(…)` in `style`",
        ),
        (
            r#"DataTransfer(text="Peaks", html=`<p>${cssValue(name)}</p>`)"#,
            "puts `cssValue(…)` in text",
        ),
        (
            r#"DataTransfer(html="<p>a</p>")"#,
            "needs `text=` beside it",
        ),
        (
            r#"DataTransfer(text="a", pictures=["app:/data/fuji.jpg"])"#,
            "has no `html=`",
        ),
        (
            r#"DataTransfer(text="a", html="<p>a</p>", files=["app:/data/fuji.jpg"], pictures=["app:/data/hood.jpg"])"#,
            "a drag with no `files=`",
        ),
    ] {
        let result = compiled(refused);
        assert!(
            result
                .as_ref()
                .is_err_and(|(id, message)| id == "type-data-transfer" && message.contains(says)),
            "{refused}: {result:?}"
        );
    }
}

#[test]
fn the_commit_hands_hosts_the_canonical_form_and_reads_it_again_as_the_files_change() {
    let mut r = boot(
        r#"DataTransfer(text="Peaks", html=`${title}${places.map(p => `<p>${escapeHtml(p.name)}</p><img src="${escapeHtml(p.photo)}" alt="${escapeHtml(p.name)}">`).join("")}`, files=(withFiles ? places.map(p => p.photo) : []))"#,
    );
    assert_eq!(
        held(&r, PropId::DataTransferHtml).as_deref(),
        Some(
            r#"<div><b>Peaks</b></div><p>Fuji &amp; &lt;Rainier&gt;</p><div><img src="app:/data/fuji.jpg" alt="Fuji &amp; &lt;Rainier&gt;"></div><p>Hood</p><div><img src="app:/data/hood.jpg" alt="Hood"></div>"#
        )
    );
    assert_eq!(
        held(&r, PropId::DataTransferMarkup),
        None,
        "the markup reaches no host"
    );
    assert!(refusals(&r).is_empty(), "{:?}", refusals(&r));
    // With no files the pictures show none of the drag's: each is left out, journaled once
    r.dispatch(view(&r, "toggle"), Event::Press).unwrap();
    assert_eq!(
        held(&r, PropId::DataTransferHtml).as_deref(),
        Some("<div><b>Peaks</b></div><p>Fuji &amp; &lt;Rainier&gt;</p><p>Hood</p>")
    );
    let refused = refusals(&r);
    assert_eq!(refused.len(), 2, "{refused:?}");
    assert!(
        refused[0].contains(
            r#"the picture "app:/data/fuji.jpg" is none of the drag's files or pictures"#
        ),
        "{refused:?}"
    );
    r.dispatch(view(&r, "toggle"), Event::Press).unwrap();
    assert!(
        held(&r, PropId::DataTransferHtml).unwrap().contains("<img"),
        "the files are back, and so are their pictures"
    );
}

#[test]
fn pictures_count_while_the_drag_has_no_files() {
    let r = boot(
        r#"DataTransfer(text="Fuji", html=`<p>Fuji</p><img src="app:/data/fuji.jpg">`, pictures=["app:/data/fuji.jpg"])"#,
    );
    assert_eq!(
        held(&r, PropId::DataTransferHtml).as_deref(),
        Some(r#"<p>Fuji</p><div><img src="app:/data/fuji.jpg"></div>"#)
    );
    assert_eq!(
        held(&r, PropId::DataTransferPictures).as_deref(),
        Some("app:/data/fuji.jpg")
    );
}

#[test]
fn the_commit_reads_each_declaration_and_the_kernels_roles() {
    let r = boot(
        r#"DataTransfer(text="Peaks", html=`<p style="color: -exact-label; background-color: -exact-labl">a</p><p style="color: ${cssValue(name)}; font-weight: 700">b</p>`)"#,
    );
    assert_eq!(
        held(&r, PropId::DataTransferHtml).as_deref(),
        Some(r#"<p style="color: -exact-label;">a</p><p style="font-weight: 700;">b</p>"#)
    );
    let refused = refusals(&r);
    assert_eq!(refused.len(), 2, "{refused:?}");
    assert!(
        refused[0].contains("`background-color: -exact-labl` names none of Exact's colour roles"),
        "{refused:?}"
    );
    // Data stays inside its declaration's value, which is then no colour
    assert!(
        refused[1].contains("`color: Fuji  Rainier` is outside the property's values"),
        "{refused:?}"
    );
}
