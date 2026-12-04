//! An SVG file as an image (LLP 1011.001): the document parsed into the
//! kernel's own SVG nodes in a scratch kernel, resolved by the kernel's
//! scene resolver (`exact_kernel::svg::scene`), for a native host to
//! rasterize as it rasterizes an island and hand to its raster loader as a
//! decoded picture. A browser's `<img>` of an SVG is the model: a picture
//! drawn at the size it is shown, no scripts, no external references, no
//! interaction; animation is ignored (§3's declared deviation).

mod css;
mod lower;
mod values;
pub mod xml;

#[cfg(test)]
mod text_tests;

pub use lower::{MAX_DEPTH, MAX_ELEMENTS};

use exact_kernel::svg::scene::{self, Scene};
use exact_kernel::{Kernel, Op};
use std::fmt;

/// Why a file is not an SVG this host reads, with the line it was found on.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub line: usize,
    pub message: String,
}

impl Error {
    fn at(line: usize, message: impl Into<String>) -> Self {
        Error {
            line,
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for Error {}

/// The browser's default size for an SVG with neither a size nor a
/// `viewBox` (CSS Images 3 §4.1's default object size, 300×150).
pub const DEFAULT_SIZE: (f32, f32) = (300.0, 150.0);

/// What the root element says of the picture's size (LLP 1011.001 D1).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Natural {
    /// An absolute `width`, in CSS pixels; a percentage counts as absent.
    pub width: Option<f32>,
    /// An absolute `height`, likewise.
    pub height: Option<f32>,
    /// The `viewBox`: x, y, width, height, when it has an area.
    pub view_box: Option<[f32; 4]>,
}

impl Natural {
    /// From a root `svg`'s attributes.
    pub fn read(attrs: &[(String, String)]) -> Natural {
        let get = |name: &str| {
            attrs
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        };
        let view_box = get("viewBox").and_then(|v| {
            let n: Vec<f32> = v
                .split(|c: char| c.is_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .filter_map(|s| exact_num::parse_f64(s).ok())
                .map(|f| f as f32)
                .collect();
            (n.len() == 4 && n[2] > 0.0 && n[3] > 0.0 && n.iter().all(|f| f.is_finite()))
                .then(|| [n[0], n[1], n[2], n[3]])
        });
        Natural {
            width: get("width").and_then(absolute_length),
            height: get("height").and_then(absolute_length),
            view_box,
        }
    }

    /// The natural size the kernel's seam carries (D1): the absolute size;
    /// one absolute dimension with the other from the `viewBox`'s ratio;
    /// the `viewBox`'s own size when the file gives no size (the declared
    /// deviation: a browser gives such an image its container's width);
    /// else the browser's default.
    pub fn size(&self) -> (f32, f32) {
        let ratio = self.view_box.map(|v| v[2] / v[3]);
        match (self.width, self.height, ratio) {
            (Some(w), Some(h), _) => (w, h),
            (Some(w), None, Some(r)) => (w, w / r),
            (None, Some(h), Some(r)) => (h * r, h),
            (None, None, Some(_)) => {
                let v = self.view_box.unwrap_or([0.0; 4]);
                (v[2], v[3])
            }
            (Some(w), None, None) => (w, DEFAULT_SIZE.1),
            (None, Some(h), None) => (DEFAULT_SIZE.0, h),
            (None, None, None) => DEFAULT_SIZE,
        }
    }
}

/// A length with an absolute unit in CSS pixels; `None` for a percentage
/// or a unit no picture resolves. `em` and `rem` are the initial 16 px.
fn absolute_length(text: &str) -> Option<f32> {
    length_pixels(text, true).filter(|n| *n > 0.0)
}

fn length_pixels(text: &str, initial_font: bool) -> Option<f32> {
    let text = text.trim();
    // The longest prefix that is a number: `2em` is 2 and `em`, not `2e` and `m`.
    let split = (1..=text.len())
        .rev()
        .find(|&i| text.is_char_boundary(i) && exact_num::parse_f64(&text[..i]).is_ok())?;
    let (number, unit) = text.split_at(split);
    let n = exact_num::parse_f64(number).ok()? as f32;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    let per = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "pt" => 4.0 / 3.0,
        "pc" => 16.0,
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        "in" => 96.0,
        "q" => 96.0 / 101.6,
        "em" | "rem" if initial_font => 16.0,
        _ => return None,
    };
    let pixels = n * per;
    pixels.is_finite().then_some(pixels)
}

/// A parsed document: the ops that build it in a scratch kernel, under a
/// root view holding the `svg`.
#[derive(Debug, Clone)]
pub struct Document {
    pub ops: Vec<Op>,
    /// The root view's id (`Op::AttachRoot`).
    pub root: u32,
    /// The `svg` node's id.
    pub svg: u32,
    pub natural: Natural,
    /// What was dropped or not read, each named once, for the build check
    /// and the host's log.
    pub warnings: Vec<String>,
    /// Whether the picture has text, which a host draws where its fonts
    /// are (D3).
    pub text: bool,
    /// Image-local font stacks, indexed from 8 after the built-in generics.
    /// Each member is `(installed_family, name)`; false names a generic.
    pub fonts: Vec<Vec<(bool, String)>>,
}

/// Whether `bytes` begin an SVG document: optional BOM, white space,
/// comments, an XML declaration and a DOCTYPE before `<svg`, as a browser
/// sniffs one (the file name decides nothing).
pub fn sniff(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(&bytes[..bytes.len().min(4096)]) else {
        // A prefix cut inside a multibyte sequence: read what is whole.
        let valid = std::str::from_utf8(bytes)
            .map(|s| s.len())
            .unwrap_or_else(|e| e.valid_up_to());
        return std::str::from_utf8(&bytes[..valid]).is_ok_and(sniff_text);
    };
    sniff_text(text)
}

fn sniff_text(text: &str) -> bool {
    let mut rest = text.trim_start_matches('\u{feff}').trim_start();
    loop {
        if rest.starts_with("<svg:svg") {
            return true;
        }
        if let Some(after) = rest.strip_prefix("<svg") {
            return after.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/');
        }
        if let Some(after) = rest.strip_prefix("<!--") {
            match after.find("-->") {
                Some(i) => rest = after[i + 3..].trim_start(),
                None => return false,
            }
        } else if rest.starts_with("<?")
            || rest.starts_with("<!DOCTYPE")
            || rest.starts_with("<!doctype")
        {
            let Some(close) = rest.find('>') else {
                return false;
            };
            // A DOCTYPE's internal subset ends at `]>`, as the tokenizer reads it.
            let end = if !rest.starts_with("<?") && rest[..close].contains('[') {
                rest.find("]>").map(|i| i + 2)
            } else {
                Some(close + 1)
            };
            match end {
                Some(i) => rest = rest[i..].trim_start(),
                None => return false,
            }
        } else {
            return false;
        }
    }
}

/// The natural size a header read gives from a prefix of the file (D4):
/// the root tag's attributes alone. `None` when the prefix holds no root
/// tag or the document is not SVG.
pub fn natural(prefix: &[u8]) -> Option<Natural> {
    if !sniff(prefix) {
        return None;
    }
    let valid = std::str::from_utf8(prefix)
        .map(|s| s.len())
        .unwrap_or_else(|e| e.valid_up_to());
    let text = std::str::from_utf8(&prefix[..valid]).ok()?;
    let (name, attrs) = xml::root_tag(text)?;
    (name == "svg" || name == "svg:svg").then(|| Natural::read(&attrs))
}

/// Parse a document into its ops. With no user languages supplied to this
/// loader, elements supporting `systemLanguage` fail its condition when present.
pub fn parse(text: &str) -> Result<Document, Error> {
    // A file's `filter` and `clip-path` parse by the grammars an artifact
    // otherwise links by use; an image draws them whatever its app uses.
    exact_kernel::style::link_filter();
    exact_kernel::style::link_clip_path();
    lower::lower(xml::tokenize(text)?.events)
}

/// A document built in a scratch kernel, ready to resolve at any size.
pub struct Loaded {
    kernel: Kernel,
    pub document: Document,
}

/// Nothing presented: an image has no running animation (§3).
fn still(_: exact_kernel::NodeKey, _: exact_motion::Property) -> Option<exact_motion::Value> {
    None
}

/// Parse and build `text` in a scratch kernel, with the same conditional
/// processing as [`parse`].
pub fn load(text: &str) -> Result<Loaded, Error> {
    let document = parse(text)?;
    // An SVG file lays out no box: its scratch kernel links no grid layout.
    let mut kernel = Kernel::on_demand(Box::new(exact_kernel::MonospaceMeasurer::default()));
    kernel
        .apply(document.root, 0, &document.ops)
        .map_err(|e| Error::at(0, format!("the kernel refused the document: {e:?}")))?;
    Ok(Loaded { kernel, document })
}

impl Loaded {
    /// The scene at a concrete object size of `width` × `height` CSS pixels
    /// (D3): user units to that box, `preserveAspectRatio` honoured.
    /// Runs use the image-local stack ids in [`Document::fonts`]; the host
    /// installs those stacks before drawing.
    pub fn scene(&self, width: f32, height: f32) -> Scene {
        let node = self
            .kernel
            .node(self.document.svg)
            .expect("the svg node is in the kernel");
        scene::resolve(
            &self.kernel,
            &node,
            (0.0, 0.0, width, height),
            &still,
            false,
        )
    }

    /// The kernel the document lives in, for a host's own serializer.
    pub fn kernel(&self) -> &Kernel {
        &self.kernel
    }

    /// The `svg` node's id in that kernel.
    pub fn svg(&self) -> u32 {
        self.document.svg
    }

    /// Whether the picture can show an SVG island (LLP 1055.000 D10, D14),
    /// by `exact_runner::svg_islands`'s rule for a plan: a `mask` or
    /// `filter` element, or `filter` set on an SVG element.
    pub fn islands(&self) -> bool {
        use exact_kernel::NodeType;
        self.document.ops.iter().any(|op| {
            let Op::CreateView { id, .. } = op else {
                return false;
            };
            self.kernel
                .node(*id)
                .is_some_and(|node| match node.node_type {
                    NodeType::SvgMask | NodeType::SvgFilter => true,
                    t if t == NodeType::Svg || t.is_svg_element() => !node.style.filter.is_none(),
                    _ => false,
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Warning truncation must not split a multibyte character.
    #[test]
    fn a_long_refused_value_with_wide_characters_loads() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 20"><text x="0" y="15" font-style="'游ゴシック体', YuGothic, '游ゴシック Medium', 'Yu Gothic Medium', sans-serif">こんにちは</text></svg>"#;
        assert!(load(svg).is_ok());
    }

    #[test]
    fn the_natural_size_follows_the_browser_with_the_viewbox_deviation() {
        let n = |attrs: &[(&str, &str)]| {
            Natural::read(
                &attrs
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(n(&[("width", "24"), ("height", "12")]).size(), (24.0, 12.0));
        assert_eq!(
            n(&[("width", "1in"), ("height", "0.5in")]).size(),
            (96.0, 48.0)
        );
        assert_eq!(
            n(&[("width", "100"), ("viewBox", "0 0 4 2")]).size(),
            (100.0, 50.0)
        );
        assert_eq!(
            n(&[("height", "2em"), ("viewBox", "0,0,4,2")]).size(),
            (64.0, 32.0)
        );
        assert_eq!(
            n(&[("viewBox", "10 10 400 300")]).size(),
            (400.0, 300.0),
            "the declared deviation: the viewBox as the size"
        );
        assert_eq!(
            n(&[
                ("width", "100%"),
                ("height", "100%"),
                ("viewBox", "0 0 4 2")
            ])
            .size(),
            (4.0, 2.0),
            "percentages count as absent"
        );
        assert_eq!(n(&[]).size(), DEFAULT_SIZE);
        assert_eq!(n(&[("width", "40")]).size(), (40.0, 150.0));
        assert_eq!(
            n(&[("viewBox", "0 0 0 2")]).view_box,
            None,
            "no area is no viewBox"
        );
    }

    #[test]
    fn sniffing_reads_the_bytes_not_the_name() {
        assert!(sniff(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"));
        assert!(sniff(
            "\u{feff}  <?xml version=\"1.0\"?>\n<!-- made by hand -->\n<!DOCTYPE svg>\n<svg/>"
                .as_bytes()
        ));
        assert!(sniff(b"<svg:svg xmlns:svg=\"x\">"));
        assert!(!sniff(b"\x89PNG\r\n"));
        assert!(!sniff(b"<svgfoo>"));
        assert!(!sniff(b"<html><svg/></html>"));
        assert!(
            sniff("<svg width=\"1\">\u{e9}".as_bytes()[..16].as_ref()),
            "a prefix cut inside a character"
        );
        // A DOCTYPE's internal subset holds `>` of its own; the tokenizer
        // reads such a file when the subset declares no entity.
        let subset =
            "<!DOCTYPE svg [\n<!ATTLIST svg id ID #IMPLIED>\n]>\n<svg width=\"2\" height=\"1\"/>";
        assert!(xml::tokenize(subset).is_ok());
        assert!(sniff(subset.as_bytes()), "{subset}");
        assert_eq!(
            natural(subset.as_bytes()).map(|n| n.size()),
            Some((2.0, 1.0))
        );
    }

    #[test]
    fn the_header_gives_the_natural_size_from_a_prefix() {
        let n = natural(b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"320\" height=\"80\" viewBox=\"0 0 32 8\"><path d=\"M0 0").unwrap();
        assert_eq!(
            (n.size(), n.view_box),
            ((320.0, 80.0), Some([0.0, 0.0, 32.0, 8.0]))
        );
        assert!(natural(b"<svg").is_none(), "no complete root tag yet");
        assert!(natural(b"<?xml version=\"1.0\"?><!-- ...").is_none());
    }

    #[test]
    fn a_wordmark_loads_and_resolves_to_its_shapes_at_the_drawn_size() {
        let loaded = load("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 20 10\">\n  <rect x=\"0\" y=\"0\" width=\"10\" height=\"10\" fill=\"#f00\"/>\n  <circle cx=\"15\" cy=\"5\" r=\"4\" fill=\"#00f\" stroke=\"#000\" stroke-width=\"0.5\"/>\n</svg>").unwrap();
        assert!(
            loaded.document.warnings.is_empty(),
            "{:?}",
            loaded.document.warnings
        );
        assert_eq!(loaded.document.natural.size(), (20.0, 10.0));
        let scene = loaded.scene(200.0, 100.0);
        assert_eq!(scene.items.len(), 2, "{scene:?}");
        let view = scene.view.expect("a view box with area");
        assert!(
            (view[0] - 10.0).abs() < 1e-3 && (view[3] - 10.0).abs() < 1e-3,
            "user units scale 10× into the box: {view:?}"
        );
        // A box of another ratio letterboxes (`xMidYMid meet`): 2× and centred.
        let tall = loaded.scene(40.0, 100.0).view.unwrap();
        assert!(
            (tall[0] - 2.0).abs() < 1e-3 && (tall[5] - 40.0).abs() < 1e-3,
            "{tall:?}"
        );
    }

    #[test]
    fn what_a_browser_drops_from_a_picture_is_dropped_with_a_warning() {
        let text = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:inkscape=\"http://www.inkscape.org/namespaces/inkscape\" width=\"10\" height=\"10\" inkscape:version=\"1.0\">\n<title>Mark</title>\n<style>.a{fill:#0f0}</style>\n<script>alert(1)</script>\n<defs><linearGradient id=\"g\"><stop offset=\"0\" stop-color=\"#fff\"/></linearGradient></defs>\n<a href=\"https://example.com\"><rect class=\"a\" width=\"5\" height=\"5\"><animate attributeName=\"width\" to=\"10\" dur=\"1s\"/></rect></a>\n<image xlink:href=\"https://example.com/x.png\" width=\"1\" height=\"1\"/>\n<use xlink:href=\"#g\"/>\n<switch><g requiredExtensions=\"x\"><circle r=\"1\"/></g><g><rect width=\"1\" height=\"1\"/></g><g><rect width=\"9\" height=\"9\"/></g></switch>\n<inkscape:grid/>\n</svg>";
        let loaded = load(text).unwrap();
        let w = loaded.document.warnings.join("\n");
        assert!(w.contains("`<script>` does not run"), "{w}");
        assert!(w.contains("animation inside an image is ignored"), "{w}");
        assert!(w.contains("`<image>` is dropped from an SVG image"), "{w}");
        assert!(
            !w.contains("inkscape"),
            "a foreign element is ignored without a word: {w}"
        );
        let scene = loaded.scene(10.0, 10.0);
        // The link's rect (filled by the class), the use, the switch's one taken child.
        assert_eq!(scene.items.len(), 3, "{scene:#?}");
    }

    #[test]
    fn foreign_elements_with_combining_marks_are_ignored() {
        let loaded = load("<svg xmlns:m='urn:m'><m:cafe\u{301}></m:cafe\u{301}><rect width='5' height='5'/></svg>").unwrap();
        assert!(
            loaded.document.warnings.is_empty(),
            "{:?}",
            loaded.document.warnings
        );
        assert_eq!(loaded.scene(10.0, 10.0).items.len(), 1);
    }

    #[test]
    fn external_hrefs_warn_and_leave_link_contents_and_local_references() {
        for attr in ["href", "xlink:href"] {
            let text = format!(
                "<svg xmlns:xlink='http://www.w3.org/1999/xlink'><defs><rect id='r' width='5' height='5'/></defs><use {attr}='#r'/><use {attr}='https://example.com/x.svg#r'/><a {attr}='https://example.com'><rect width='2' height='2'/></a></svg>"
            );
            let loaded = load(&text).unwrap();
            let warnings = &loaded.document.warnings;
            assert_eq!(warnings.len(), 2, "{warnings:?}");
            for (warning, tag) in warnings.iter().zip(["use", "a"]) {
                assert!(warning.contains(&format!("on `<{tag}>`")), "{warning}");
                assert!(warning.contains("external reference"), "{warning}");
            }
            assert_eq!(loaded.scene(10.0, 10.0).items.len(), 2);
        }
    }

    /// SVG 2 (the `href` attribute): with `href` and `xlink:href` both, the plain
    /// `href` is used and the XLink one ignored, in either order.
    #[test]
    fn href_takes_precedence_over_xlink_href() {
        for attrs in [
            r##"href="#wide" xlink:href="#narrow""##,
            r##"xlink:href="#narrow" href="#wide""##,
        ] {
            let text = format!(
                r##"<svg xmlns:xlink="http://www.w3.org/1999/xlink"><defs>
                <rect id="wide" width="10" height="10"/><rect id="narrow" width="5" height="10"/>
                </defs><use {attrs}/></svg>"##
            );
            assert_eq!(shape_widths(&text), [10.0], "{text}");
        }
    }

    #[test]
    fn gradients_ignore_conditional_attributes() {
        for gradient in ["linearGradient", "radialGradient"] {
            for condition in [
                r#"systemLanguage="fr""#,
                r#"requiredExtensions="unsupported""#,
            ] {
                for (gradient_attrs, stop_attrs) in [(condition, ""), ("", condition)] {
                    let text = format!(
                        r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
                        <{gradient} id="g" {gradient_attrs}>
                            <stop offset="0" stop-color="red" {stop_attrs}/>
                        </{gradient}>
                        <rect width="10" height="10" fill="url(#g) blue"/>
                        </svg>"##
                    );
                    let loaded = load(&text).unwrap();
                    assert!(loaded.document.warnings.is_empty(), "{text}");
                    let scene = loaded.scene(10.0, 10.0);
                    let [item] = scene.items.as_slice() else {
                        panic!("expected one rectangle: {scene:?}");
                    };
                    let scene::Kind::Shape(shape) = &item.kind else {
                        panic!("expected a rectangle: {item:?}");
                    };
                    assert_eq!(
                        shape.fill.as_ref().unwrap().color.resolve(false),
                        exact_kernel::Color(0xff0000ff),
                        "{text}"
                    );
                }
            }
        }
    }

    #[test]
    fn failed_conditions_leave_an_empty_picture_when_no_fallback_passes() {
        for condition in [
            r#"systemLanguage="fr""#,
            r#"systemLanguage="""#,
            r#"systemLanguage="de, fr""#,
            r#"requiredExtensions="unsupported""#,
        ] {
            for body in [
                format!(r#"<svg width="20" height="10" {condition}><text>Hello</text></svg>"#),
                format!(
                    r#"<svg width="20" height="10"><switch>
                        <g {condition}><text>Hello</text></g>
                        <text {condition}>Bonjour</text>
                    </switch></svg>"#,
                ),
                format!(
                    r#"<svg width="20" height="10"><switch {condition}>
                        <text>Hello</text>
                    </switch></svg>"#,
                ),
            ] {
                let loaded = load(&body).unwrap();
                assert_eq!(loaded.document.natural.size(), (20.0, 10.0));
                assert!(loaded.document.warnings.is_empty(), "{body}");
                let scene = loaded.scene(20.0, 10.0);
                assert!(
                    scene.items.iter().all(|item| matches!(
                        &item.kind,
                        scene::Kind::Group(children) if children.is_empty()
                    )),
                    "{body}: {scene:?}"
                );
            }
        }
    }

    /// The widths of the shapes each of the picture's top-level items draws.
    fn scene_item_widths(loaded: &Loaded) -> Vec<Vec<f32>> {
        fn collect(items: &[scene::Item], widths: &mut Vec<f32>) {
            for item in items {
                match &item.kind {
                    scene::Kind::Shape(shape) => widths.push(shape.path.bounds().unwrap().2),
                    scene::Kind::Group(children) | scene::Kind::Viewport { children, .. } => {
                        collect(children, widths)
                    }
                    _ => panic!("expected shapes: {item:?}"),
                }
            }
        }
        let scene = loaded.scene(20.0, 10.0);
        let widths = |item| {
            let mut widths = Vec::new();
            collect(std::slice::from_ref(item), &mut widths);
            widths
        };
        scene.items.iter().map(widths).collect()
    }

    /// [`scene_item_widths`] of a document that loads without a warning.
    fn item_widths(text: &str) -> Vec<Vec<f32>> {
        let loaded = load(text).unwrap();
        assert!(
            loaded.document.warnings.is_empty(),
            "{text}: {:?}",
            loaded.document.warnings
        );
        scene_item_widths(&loaded)
    }

    fn shape_widths(text: &str) -> Vec<f32> {
        item_widths(text).concat()
    }

    #[test]
    fn required_features_only_excludes_switch_children() {
        let condition = r#"requiredFeatures="http://www.w3.org/TR/SVG11/feature#Shape""#;
        for text in [
            format!(r#"<svg {condition}><rect width="10" height="10"/></svg>"#),
            format!(r#"<svg><rect {condition} width="10" height="10"/></svg>"#),
            format!(r#"<svg><g {condition}><rect width="10" height="10"/></g></svg>"#),
            format!(r#"<svg><switch {condition}><rect width="10" height="10"/></switch></svg>"#),
            format!(
                r#"<svg><switch><rect {condition} width="5" height="10"/>
                <rect width="10" height="10"/></switch></svg>"#
            ),
            // A label as draw.io writes it.
            format!(
                r#"<svg><switch><foreignObject {condition} width="100%" height="100%">
                <div xmlns="http://www.w3.org/1999/xhtml">Label</div></foreignObject>
                <rect width="10" height="10"/></switch></svg>"#
            ),
        ] {
            assert_eq!(shape_widths(&text), [10.0], "{text}");
        }
        assert!(shape_widths(
            r#"<svg><switch><rect requiredFeatures="unsupported"
            width="10" height="10"/></switch></svg>"#
        )
        .is_empty());
    }

    /// SVG 2 §5.6.3: a `switch` renders one child and bypasses the others;
    /// §5.6.1: what does not render where it stands can still be referenced.
    /// The `switch` is each picture's first item.
    #[test]
    fn bypassed_switch_children_stay_reference_targets() {
        let features = r#"requiredFeatures="http://www.w3.org/TR/SVG11/feature#Shape""#;
        for (body, drawn) in [
            (
                r##"<switch><rect width="5" height="10"/>
                <rect id="r" width="10" height="10"/></switch><use href="#r" x="5"/>"##
                    .to_string(),
                vec![vec![5.0], vec![10.0]],
            ),
            // A feature requirement bypasses a child on either side of the
            // selected one, and a reference draws it: outside a `switch` the
            // attribute excludes nothing.
            (
                format!(
                    r##"<switch><rect id="a" {features} width="2" height="10"/>
                    <rect width="5" height="10"/>
                    <rect id="b" {features} width="10" height="10"/></switch>
                    <use href="#a"/><use href="#b"/>"##
                ),
                vec![vec![5.0], vec![2.0], vec![10.0]],
            ),
            (
                r##"<switch><g><use href="#r"/><use href="#r"/></g>
                <rect id="r" width="10" height="10"/></switch>"##
                    .to_string(),
                vec![vec![10.0, 10.0]],
            ),
            (
                r##"<switch><rect width="5" height="10"/>
                <g id="g"><rect id="r" width="10" height="10"/></g></switch>
                <use href="#g"/><use href="#r"/>"##
                    .to_string(),
                vec![vec![5.0], vec![10.0], vec![10.0]],
            ),
            // A bypassed child whose own condition fails is hidden from a
            // reference as it is outside a `switch`; its descendant is not.
            (
                r##"<switch><rect width="5" height="10"/>
                <g id="g" systemLanguage="fr"><rect id="r" width="10" height="10"/></g></switch>
                <use href="#g"/><use href="#r"/>"##
                    .to_string(),
                vec![vec![5.0], vec![], vec![10.0]],
            ),
            // Elements with one `id`, equally near a reference, are taken in
            // document order: a bypassed child keeps its place among its
            // siblings.
            (
                format!(
                    r##"<switch><rect id="r" {features} width="2" height="10"/>
                    <rect id="r" width="5" height="10"/></switch><use href="#r"/>"##
                ),
                vec![vec![5.0], vec![2.0]],
            ),
            // A bypassed child is no nearer another than the document puts
            // it: the `use` in the group finds the first `r`, not the bypassed
            // one beside the group.
            (
                r##"<switch><rect id="r" width="5" height="10"/><g id="a"><use href="#r"/></g>
                <rect id="r" width="9" height="10"/></switch><use href="#a"/>"##
                    .to_string(),
                vec![vec![5.0], vec![5.0]],
            ),
            // A bypassed `defs` before the selected child stands in the
            // `switch` as it is, and the fallback is still selected.
            (
                format!(
                    r##"<switch><defs {features}><rect id="a" width="2" height="10"/></defs>
                    <rect width="5" height="10"/></switch><use href="#a"/>"##
                ),
                vec![vec![5.0], vec![2.0]],
            ),
            // An empty `id` names nothing and an empty fragment `#` references
            // nothing.
            (
                r##"<switch><rect width="5" height="10"/>
                <rect id="" width="9" height="10"/></switch><use href="#"/>"##
                    .to_string(),
                vec![vec![5.0]],
            ),
        ] {
            let text = format!("<svg>{body}</svg>");
            assert_eq!(item_widths(&text), drawn, "{text}");
        }
        // Outside a `switch`, an empty or blank `id` and an empty fragment `#`
        // set no `id` or `href` prop, warn of nothing, and draw the rectangle
        // once.
        for text in [
            r##"<svg><rect id="" width="9" height="10"/><use href="#"/></svg>"##,
            r##"<svg><rect id="   " width="9" height="10"/><use href=" # "/></svg>"##,
        ] {
            let loaded = load(text).unwrap();
            assert!(loaded.document.warnings.is_empty(), "{text}");
            assert_eq!(scene_item_widths(&loaded), vec![vec![9.0]], "{text}");
            assert!(
                !loaded.document.ops.iter().any(|op| matches!(
                    op,
                    Op::SetProp {
                        prop: exact_kernel::PropId::Id | exact_kernel::PropId::Href,
                        ..
                    }
                )),
                "{text}: {:?}",
                loaded.document.ops
            );
        }
    }

    #[test]
    fn a_gradient_in_a_bypassed_switch_child_fills_the_selected_one() {
        let text = r##"<svg width="10" height="10"><switch color="red">
            <rect width="10" height="10" color="green" fill="url(#g) blue"/>
            <g><defs><linearGradient id="g">
            <stop offset="0" stop-color="currentColor"/></linearGradient></defs>
            <rect width="5" height="10"/></g>
            </switch></svg>"##;
        let loaded = load(text).unwrap();
        assert!(
            loaded.document.warnings.is_empty(),
            "{:?}",
            loaded.document.warnings
        );
        let scene = loaded.scene(10.0, 10.0);
        let [scene::Item {
            kind: scene::Kind::Group(children),
            ..
        }] = scene.items.as_slice()
        else {
            panic!("expected the switch: {scene:?}");
        };
        let [scene::Item {
            kind: scene::Kind::Shape(shape),
            ..
        }] = children.as_slice()
        else {
            panic!("expected the selected rectangle alone: {children:?}");
        };
        // The stop's `currentColor` is the `switch`'s, inherited where the
        // gradient stands, not the filled rectangle's.
        assert_eq!(
            shape.fill.as_ref().unwrap().color.resolve(false),
            exact_kernel::Color(0xff0000ff)
        );
    }

    /// No reference reaches a bypassed child that names no node, so `element`
    /// does not read it: nothing in it warns, asks for text or meets a limit.
    #[test]
    fn a_bypassed_switch_child_is_read_only_where_a_reference_can_reach() {
        let fallback = r#"<image href="fallback.png"/><text>Fallback</text>"#;
        let document = |bypassed: &str| {
            load(&format!(
                r#"<svg><switch><rect width="10" height="10"/>{bypassed}</switch></svg>"#
            ))
            .unwrap()
            .document
        };
        // The `id`s here are empty, or on and inside an element that makes no
        // node.
        let unread = document(&format!(
            r#"<g id="">{fallback}<foreignObject id="html"><svg><rect id="r"/></svg></foreignObject></g>"#
        ));
        assert!(unread.warnings.is_empty(), "{:?}", unread.warnings);
        assert!(!unread.text);
        let read = document(&format!(r#"<g id="fallback">{fallback}</g>"#));
        assert_eq!(read.warnings.len(), 1, "{:?}", read.warnings);
        assert!(read.warnings[0].contains("`<image>` is dropped"));
        assert!(read.text);

        // A bypassed child that renders and is read is a level deeper under its
        // `defs`, which is one more node.
        let switch = |bypassed: &str| format!("<switch><rect/>{bypassed}</switch>");
        let deepest = |bypassed: &str| {
            // The `svg` is level 1, so the `switch`'s children are at the bound.
            let groups = MAX_DEPTH - 3;
            parse(&format!(
                "<svg>{}{}{}</svg>",
                "<g>".repeat(groups),
                switch(bypassed),
                "</g>".repeat(groups)
            ))
        };
        let fullest = |bypassed: &str| {
            let rest = MAX_ELEMENTS - 4;
            parse(&format!(
                "<svg>{}{}</svg>",
                "<title/>".repeat(rest),
                switch(bypassed)
            ))
        };
        for (limit, refusal) in [
            (&deepest as &dyn Fn(&str) -> _, "nested deeper"),
            (&fullest, "more than"),
        ] {
            assert!(limit("<rect/>").is_ok());
            let error = limit(r#"<rect id="r"/>"#).err().unwrap().to_string();
            assert!(error.contains(refusal), "{error}");
        }
    }

    /// The kernel's shapes, `use` and `stop` hold no children
    /// (`NodeType::can_hold_children`): an element that would make a node
    /// inside one is dropped with a warning, and `load` builds the rest.
    #[test]
    fn an_element_inside_a_shape_is_dropped_with_a_warning() {
        // A bypassed shape that only holds an `id` names no node, so it is
        // skipped unread.
        assert_eq!(
            shape_widths(
                r#"<svg><switch><rect width="5" height="10"/><rect><linearGradient id="g"/></rect></switch></svg>"#
            ),
            [5.0]
        );

        // Read, the shape draws, and the warning names both elements and the
        // line.
        let loaded = load(
            r#"<svg><rect width="3" height="4"><linearGradient id="g"><stop offset="0" stop-color="red"/></linearGradient></rect></svg>"#,
        )
        .unwrap();
        assert_eq!(scene_item_widths(&loaded), vec![vec![3.0]]);
        assert_eq!(
            loaded.document.warnings.len(),
            1,
            "{:?}",
            loaded.document.warnings
        );
        let warning = &loaded.document.warnings[0];
        assert!(warning.contains("line 1:"), "{warning}");
        assert!(warning.contains("`<linearGradient>`"), "{warning}");
        assert!(warning.contains("`<rect>`"), "{warning}");

        // A `use` and a `stop` likewise; no reference finds what is dropped.
        let loaded = load(
            r##"<svg><defs><rect id="a" width="4" height="4"/>
            <linearGradient id="g"><stop offset="0" stop-color="red"><rect id="s" width="6" height="6"/></stop></linearGradient>
            </defs><use href="#a"><rect id="u" width="5" height="5"/></use><use href="#u"/><use href="#s"/></svg>"##,
        )
        .unwrap();
        assert_eq!(scene_item_widths(&loaded), vec![vec![4.0]]);
        assert_eq!(
            loaded.document.warnings.len(),
            2,
            "{:?}",
            loaded.document.warnings
        );
        assert!(
            loaded.document.warnings[0].contains("`<rect>`")
                && loaded.document.warnings[0].contains("`<stop>`"),
            "{:?}",
            loaded.document.warnings
        );
        assert!(
            loaded.document.warnings[1].contains("`<rect>`")
                && loaded.document.warnings[1].contains("`<use>`"),
            "{:?}",
            loaded.document.warnings
        );

        // What makes no node is read as it is anywhere: a `title` silently,
        // an `animate` with its own warning.
        assert_eq!(
            shape_widths(r#"<svg><rect width="3" height="4"><title>Box</title></rect></svg>"#),
            [3.0]
        );
        let animated = load(
            r#"<svg><rect width="3" height="4"><animate attributeName="width" to="10" dur="1s"/></rect></svg>"#,
        )
        .unwrap();
        assert_eq!(scene_item_widths(&animated), vec![vec![3.0]]);
        assert_eq!(
            animated.document.warnings.len(),
            1,
            "{:?}",
            animated.document.warnings
        );
        assert!(
            animated.document.warnings[0].contains("animation inside an image is ignored"),
            "{:?}",
            animated.document.warnings
        );

        // A shape whose conditions fail is a `defs`, which holds its
        // children: bypassed, it still names `r`.
        assert_eq!(
            item_widths(
                r##"<svg><switch><rect width="5" height="10"/>
                <rect systemLanguage="fr"><rect id="r" width="10" height="10"/></rect>
                </switch><use href="#r"/></svg>"##
            ),
            vec![vec![5.0], vec![10.0]]
        );
    }

    /// CSS has no `id` property, so a declaration names no element and the
    /// attribute stands.
    #[test]
    fn an_id_declaration_names_nothing() {
        for (text, drawn) in [
            (
                r##"<svg><style>rect { id: r }</style><defs>
                <rect style="id: r" width="10" height="10"/></defs><use href="#r"/></svg>"##,
                vec![],
            ),
            (
                r##"<svg><defs><rect id="a" style="id: b" width="10" height="10"/></defs>
                <use href="#a"/><use href="#b"/></svg>"##,
                vec![vec![10.0]],
            ),
        ] {
            assert_eq!(item_widths(text), drawn, "{text}");
        }
    }

    #[test]
    fn failed_conditions_preserve_descendant_reference_targets() {
        for condition in [
            r#"systemLanguage="fr""#,
            r#"requiredExtensions="unsupported""#,
        ] {
            for display in ["", r#"display="none""#] {
                let text = format!(
                    r##"<svg><g id="hidden" {display} {condition}>
                    <rect id="r" width="10" height="10"/></g>
                    <use href="#hidden"/><use href="#r"/></svg>"##
                );
                assert_eq!(shape_widths(&text), [10.0], "{text}");
            }
            let text = format!(
                r##"<svg><switch><g {condition}>
                <rect id="r" width="10" height="10"/></g><rect width="5" height="10"/>
                </switch><use href="#r"/></svg>"##
            );
            assert_eq!(shape_widths(&text), [5.0, 10.0], "{text}");
        }
    }

    #[test]
    fn failed_conditions_hide_reference_roots_but_not_their_descendants() {
        for condition in [
            r#"systemLanguage="fr""#,
            r#"requiredExtensions="unsupported""#,
        ] {
            let text = format!(
                r##"<svg><rect id="r" {condition} width="10" height="10"/>
                <use href="#r" x="10"/></svg>"##
            );
            assert!(shape_widths(&text).is_empty(), "{text}");
            for attrs in ["", condition] {
                let text = format!(
                    r##"<svg><symbol id="s" {attrs} viewBox="0 0 10 10">
                    <rect id="r" width="10" height="10"/></symbol>
                    <use href="#s" width="10" height="10"/>
                    <use href="#r" x="10"/></svg>"##
                );
                let expected = if attrs.is_empty() {
                    vec![10.0, 10.0]
                } else {
                    vec![10.0]
                };
                assert_eq!(shape_widths(&text), expected, "{text}");
            }
        }
    }

    #[test]
    fn failed_resource_conditions_use_fallback_paint_and_no_mask() {
        for condition in [
            r#"systemLanguage="fr""#,
            r#"requiredExtensions="unsupported""#,
        ] {
            for attrs in ["", condition] {
                let text = format!(
                    r##"<svg width="10" height="10">
                    <pattern id="p" {attrs} width="10" height="10"
                        patternUnits="userSpaceOnUse">
                        <rect width="10" height="10" fill="red"/>
                    </pattern>
                    <mask id="m" {attrs}><rect width="5" height="10" fill="white"/></mask>
                    <rect width="10" height="10" fill="url(#p) blue" mask="url(#m)"/>
                    </svg>"##
                );
                let loaded = load(&text).unwrap();
                assert!(loaded.document.warnings.is_empty(), "{text}");
                let scene = loaded.scene(10.0, 10.0);
                let [item] = scene.items.as_slice() else {
                    panic!("expected one rectangle: {scene:?}");
                };
                let scene::Kind::Shape(shape) = &item.kind else {
                    panic!("expected a rectangle: {item:?}");
                };
                let fill = shape.fill.as_ref().unwrap();
                assert_eq!(fill.pattern.is_some(), attrs.is_empty(), "{text}");
                assert_eq!(item.mask.is_some(), attrs.is_empty(), "{text}");
                if !attrs.is_empty() {
                    assert_eq!(
                        fill.color.resolve(false),
                        exact_kernel::Color(0x0000ffff),
                        "{text}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_stylesheet_and_a_style_attribute_cascade_over_presentation_attributes() {
        let loaded = load("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"><style>rect{fill:#0f0} .x{fill:#00f}</style><rect id=\"r\" class=\"x\" width=\"1\" height=\"1\" fill=\"#f00\" style=\"stroke:#123456\"/></svg>").unwrap();
        let node = loaded.kernel().node(loaded.svg() + 1).unwrap();
        let fill = format!("{:?}", node.style.fill);
        // 0x0000ffff: blue, the class's, over the attribute's red and the type rule's green.
        assert!(
            fill.contains("65535"),
            "the class wins over the attribute: {fill}"
        );
    }

    #[test]
    fn bounds_and_malformed_files_are_the_named_error() {
        assert!(parse("<svg><g>")
            .unwrap_err()
            .to_string()
            .contains("never closed"));
        assert!(parse("<html/>")
            .unwrap_err()
            .message
            .contains("not `<svg>`"));
    }

    /// The parser's depth bound is the kernel's (`exact_kernel::MAX_DEPTH`):
    /// the deepest document it accepts is one `load` builds.
    #[test]
    fn the_deepest_document_the_parser_accepts_loads() {
        let nested = |groups: usize, innermost: &str| {
            format!(
                "<svg>{}{innermost}{}</svg>",
                "<g>".repeat(groups),
                "</g>".repeat(groups)
            )
        };
        // The `svg` is level 1 and the groups follow; `levels` is how many
        // each case takes below them.
        for (innermost, levels) in [
            ("<rect/>", 1),
            // A `title` a level past the bound makes no node.
            ("<rect><title>R</title></rect>", 1),
            // Nor does an element dropped from a shape.
            (r#"<rect><linearGradient id="g"/></rect>"#, 1),
            // Text beside a `tspan` is a node at the `tspan`'s level.
            ("<text>a<tspan>b</tspan>c</text>", 2),
            // Text around a `title` is spans below the `text`, as around a
            // `tspan`.
            ("<text>a<title/>b</text>", 2),
            // A bypassed child that renders is under a `defs` of its own.
            (r#"<switch><rect/><rect id="r"/></switch>"#, 3),
            // `r` is at the bound and its `title` a level past it.
            (
                r#"<switch><rect/><rect id="r"><title>R</title></rect></switch>"#,
                3,
            ),
            // A bypassed `defs`, or a child whose conditions fail, is not put
            // under another `defs`.
            (
                r##"<switch><use href="#r"/><defs><rect id="r" width="5" height="10"/></defs></switch>"##,
                3,
            ),
            (
                r#"<switch><rect/><g systemLanguage="fr"><rect id="r"/></g></switch>"#,
                3,
            ),
        ] {
            let groups = MAX_DEPTH - 1 - levels;
            assert_eq!(load(&nested(groups, innermost)).err(), None, "{innermost}");
            let error = parse(&nested(groups + 1, innermost)).unwrap_err();
            assert!(
                error.message.contains("nested deeper"),
                "{innermost}: {error}"
            );
        }
        assert_eq!(
            shape_widths(&nested(
                MAX_DEPTH - 4,
                r##"<switch><use href="#r"/><defs><rect id="r" width="5" height="10"/></defs></switch>"##,
            )),
            [5.0]
        );
    }

    /// Files a few kilobytes long that name billions of items, dashes or
    /// surface pixels (LLP 1011.001 D2): each is refused by the limit it
    /// passes, before a host allocates for it.
    #[test]
    fn a_file_that_expands_past_a_limit_draws_nothing_and_names_it() {
        check_expansion_limits(None);
    }

    // Wall time includes scheduler contention, so qualify it separately.
    #[test]
    #[ignore = "async lane: measures SVG expansion limits on the wall clock"]
    fn expansion_limits_finish_within_five_seconds() {
        check_expansion_limits(Some(std::time::Duration::from_secs(5)));
    }

    fn check_expansion_limits(deadline: Option<std::time::Duration>) {
        use exact_kernel::svg::scene::Limit;
        const NS: &str = "xmlns=\"http://www.w3.org/2000/svg\"";
        let zigzag =
            |n: usize| -> String { (0..n).map(|i| format!("l1 {}", i % 2)).collect::<String>() };
        let check = |name: &str, file: String, expected: Option<Limit>| {
            let started = std::time::Instant::now();
            let scene = load(&file).unwrap().scene(64.0, 64.0);
            let elapsed = started.elapsed();
            assert_eq!(scene.over, expected, "{name}");
            if expected.is_some() {
                assert!(
                    scene.items.is_empty(),
                    "{name}: a refused scene draws nothing"
                );
            } else {
                assert!(!scene.items.is_empty(), "{name}: an ordinary scene draws");
            }
            if let Some(deadline) = deadline {
                eprintln!("{name}: {elapsed:?}");
                assert!(
                    elapsed < deadline,
                    "{name}: {elapsed:?} exceeds {deadline:?}"
                );
            }
        };
        // 16 levels of `symbol`, each using the one below twice.
        let mut defs = format!(
            "<symbol id=\"s0\" viewBox=\"0 0 9 9\"><path d=\"M0 0{}\" stroke=\"#000\"/></symbol>",
            zigzag(100)
        );
        for k in 1..=16 {
            defs += &format!("<symbol id=\"s{k}\" viewBox=\"0 0 9 9\"><use href=\"#s{}\"/><use href=\"#s{}\" x=\"1\"/></symbol>", k - 1, k - 1);
        }
        check(
            "symbol copies",
            format!("<svg {NS} viewBox=\"0 0 9 9\"><defs>{defs}</defs><use href=\"#s16\"/></svg>"),
            Some(Limit::Expansion),
        );
        // Markers whose content is a marked path, four deep: 100^4 copies.
        let mut defs = String::from("<marker id=\"m0\"><circle r=\"1\"/></marker>");
        for k in 1..=4 {
            defs += &format!("<marker id=\"m{k}\"><path d=\"M0 0{}\" marker-mid=\"url(#m{})\" stroke=\"#000\"/></marker>", zigzag(100), k - 1);
        }
        check(
            "marker copies",
            format!("<svg {NS} viewBox=\"0 0 9 9\"><defs>{defs}</defs><path d=\"M0 0{}\" marker-mid=\"url(#m4)\"/></svg>", zigzag(100)),
            Some(Limit::Expansion),
        );
        // 300 paths of a million dashes each.
        let paths: String = (0..300)
            .map(|i| {
                format!("<path d=\"M0 {i}H99000\" stroke=\"#000\" stroke-dasharray=\"0.05\"/>")
            })
            .collect();
        check(
            "dashes",
            format!("<svg {NS} viewBox=\"0 0 99000 300\">{paths}</svg>"),
            Some(Limit::Dashes),
        );
        // Filters whose region is far past the drawing, each an island of
        // the largest size with its working images, on 400 shapes.
        let shapes = "<rect width=\"5\" height=\"5\" filter=\"url(#f)\"/>".repeat(400);
        check(
            "surface pixels",
            format!("<svg {NS} viewBox=\"0 0 10 10\"><filter id=\"f\" filterUnits=\"userSpaceOnUse\" x=\"-1e6\" y=\"-1e6\" width=\"2e6\" height=\"2e6\"><feGaussianBlur stdDeviation=\"20\"/></filter>{shapes}</svg>"),
            Some(Limit::Surfaces),
        );
        // A primitive whose work per pixel is a parameter of the file.
        let filtered = |primitive: &str| {
            format!("<svg {NS} viewBox=\"0 0 10 10\"><filter id=\"f\" filterUnits=\"userSpaceOnUse\" x=\"-100\" y=\"-100\" width=\"200\" height=\"200\">{primitive}</filter><rect width=\"5\" height=\"5\" filter=\"url(#f)\"/></svg>")
        };
        for primitive in [
            "<feTurbulence baseFrequency=\"0.1\" numOctaves=\"1000000000\"/>",
            "<feMorphology radius=\"1000000\"/>",
        ] {
            check(primitive, filtered(primitive), Some(Limit::FilterWork));
        }
        check(
            "ordinary morphology",
            filtered("<feMorphology radius=\"0.2\"/>"),
            None,
        );
        // One filter named a thousand times in one list: each a copy.
        let offsets = "<feOffset dx=\"1\"/>".repeat(2000);
        let list = "url(#f) ".repeat(1000);
        check(
            "filter list",
            format!("<svg {NS} viewBox=\"0 0 10 10\"><filter id=\"f\">{offsets}</filter><rect width=\"5\" height=\"5\" style=\"filter: {list}\"/></svg>"),
            Some(Limit::Expansion),
        );
        // A transfer table each filtered shape carries a copy of.
        let table = "1 ".repeat(10_000);
        let shapes = "<rect width=\"1\" height=\"1\" filter=\"url(#t)\"/>".repeat(200);
        check(
            "transfer tables",
            format!("<svg {NS} viewBox=\"0 0 10 10\"><filter id=\"t\"><feComponentTransfer><feFuncR type=\"table\" tableValues=\"{table}\"/></feComponentTransfer></filter>{shapes}</svg>"),
            Some(Limit::Expansion),
        );
        // Copies that carry a gradient's stops, or empty spans of text.
        let doubling = |name: &str, base: &str, defs: &str| {
            let mut defs = format!("{defs}<g id=\"l0\">{base}</g>");
            for k in 1..=14 {
                defs += &format!(
                    "<g id=\"l{k}\"><use href=\"#l{0}\"/><use href=\"#l{0}\"/></g>",
                    k - 1
                );
            }
            check(
                name,
                format!(
                    "<svg {NS} viewBox=\"0 0 9 9\"><defs>{defs}</defs><use href=\"#l14\"/></svg>"
                ),
                Some(Limit::Expansion),
            );
        };
        let stops: String = (0..200)
            .map(|i| {
                format!(
                    "<stop offset=\"{}\" stop-color=\"#{:06x}\"/>",
                    i as f32 / 200.0,
                    i * 997
                )
            })
            .collect();
        doubling(
            "gradient stops",
            "<rect width=\"1\" height=\"1\" fill=\"url(#g)\"/>",
            &format!("<linearGradient id=\"g\">{stops}</linearGradient>"),
        );
        let spans = "<tspan dx=\"1\"/>".repeat(100);
        doubling("empty text spans", &format!("<text>{spans}</text>"), "");
        // An icon with a drop shadow, a pattern and a few uses is none of these.
        check(
            "ordinary icon",
            format!("<svg {NS} viewBox=\"0 0 24 24\"><defs><filter id=\"f\"><feGaussianBlur stdDeviation=\"1\"/></filter><pattern id=\"p\" width=\"4\" height=\"4\" patternUnits=\"userSpaceOnUse\"><circle cx=\"2\" cy=\"2\" r=\"1\"/></pattern><path id=\"a\" d=\"M2 2h8v8z\"/></defs><g filter=\"url(#f)\"><use href=\"#a\"/><use href=\"#a\" x=\"10\"/></g><rect width=\"24\" height=\"6\" fill=\"url(#p)\" stroke=\"#000\" stroke-dasharray=\"1 1\"/></svg>"),
            None,
        );
    }

    #[test]
    fn a_picture_shows_an_island_for_a_mask_or_a_filter() {
        let islands = |body: &str| {
            load(&format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\">{body}</svg>"
            ))
            .unwrap()
            .islands()
        };
        // React Conf's sponsor logos: the art wrapped in a luminance mask.
        assert!(islands(
            "<mask id=\"m\" style=\"mask-type:luminance\"><path d=\"M0 0H10V10H0Z\" fill=\"white\"/></mask>\
             <g mask=\"url(#m)\"><path d=\"M0 0H5V5H0Z\" fill=\"red\"/></g>"
        ));
        assert!(islands(
            "<filter id=\"f\"><feGaussianBlur stdDeviation=\"1\"/></filter><rect width=\"5\" height=\"5\" filter=\"url(#f)\"/>"
        ));
        assert!(islands(
            "<rect width=\"5\" height=\"5\" style=\"filter: blur(1px)\"/>"
        ));
        assert!(!islands(
            "<clipPath id=\"c\"><rect width=\"5\" height=\"5\"/></clipPath>\
             <g clip-path=\"url(#c)\"><path d=\"M0 0H10V10H0Z\" fill=\"red\"/></g>"
        ));
        assert!(!islands(
            "<rect width=\"5\" height=\"5\" style=\"filter: none\"/>"
        ));
    }

    #[test]
    fn oversized_and_amplifying_stylesheets_are_refused_within_bounds() {
        let selectors = vec!["a"; 25_000].join(",");
        let decls = "f:1;".repeat(12_500);
        let fanout = format!("<svg><style>{selectors}{{{decls}}}</style><rect/></svg>");
        assert!(load(&fanout).err().unwrap().message.contains("rules"));

        let many_rules = format!("<svg><style>{}</style></svg>", "a{}".repeat(349_000));
        assert!(load(&many_rules).err().unwrap().message.contains("rules"));

        let many_matching = format!(
            "<svg><style>{}{{{}}}</style>{}</svg>",
            vec!["rect"; 2_000].join(","),
            "fill:red;".repeat(600),
            "<rect width=\"1\" height=\"1\"/>".repeat(2),
        );
        assert!(load(&many_matching)
            .err()
            .unwrap()
            .message
            .contains("matching"));

        let inline_many = format!(
            "<svg><rect width=\"1\" height=\"1\" style=\"{}fill:#0f0\"/></svg>",
            "fill:#f00;".repeat(5_000)
        );
        assert!(load(&inline_many).is_ok());

        // A second `<style>` element overrides an equal-specificity rule from the first.
        let cascade = load(
            "<svg viewBox=\"0 0 1 1\"><style>rect{fill:#f00}</style><style>rect{fill:#00f}</style><rect width=\"1\" height=\"1\"/></svg>",
        )
        .unwrap();
        let node = cascade.kernel().node(cascade.svg() + 1).unwrap();
        assert!(format!("{:?}", node.style.fill).contains("65535"));
    }
}
