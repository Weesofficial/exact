//! What the window last presented on the private desktop.
use exact_session::cli::web_test::Problem;
use serde::Deserialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Left, top, right and bottom, in logical pixels.
type Edges = [i32; 4];

#[derive(Clone, Deserialize)]
pub(super) struct Target {
    id: String,
    point: (i32, i32),
    pub text: String,
    /// The box of each fragment, and the part of it that the page shows.
    boxes: Vec<(Edges, Edges)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Cover {
    Password,
    Document,
    Drawing,
}

/// The test program writes one of these after it presents.
#[derive(Clone, Deserialize)]
pub(super) struct Frame {
    pub window: usize,
    /// None after the window discarded a tap.
    pub buttons: Option<usize>,
    /// The message that asks for a still window, and the request that the window now answers.
    pub hold: u32,
    pub held: Option<usize>,
    /// Another number once the page has changed or has a message for the window about a field.
    pub version: u64,
    /// Whether the window has a bitmap that another process can read.
    bitmap: bool,
    /// Physical pixels in a logical one.
    scale: (f32, f32),
    pub targets: Vec<Target>,
    /// The testIds of the password fields, which are no targets.
    passwords: Vec<String>,
    covers: Vec<(Cover, Edges)>,
}

pub(super) fn target<'a>(targets: &'a [Target], id: &str) -> Result<&'a Target, String> {
    let mut found = targets.iter().filter(|t| t.id == id);
    let first = found
        .next()
        .ok_or_else(|| format!("No painted element has testId {id:?}."))?;
    if found.next().is_some() {
        return Err(format!("Multiple painted targets have testId {id:?}."));
    }
    Ok(first)
}

pub(super) fn point(targets: &[Target], id: &str) -> Result<(i32, i32), String> {
    let (x, y) = target(targets, id)?.point;
    if !(0..=32767).contains(&x) || !(0..=32767).contains(&y) {
        return Err(format!("{id:?} is outside the pointer range."));
    }
    Ok((x, y))
}

/// A part of the client area, in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Crop {
    pub at: (usize, usize),
    pub size: (usize, usize),
}

pub(super) enum Region {
    Ready(Crop),
    /// A canvas in the crop has yet to show what it draws.
    Drawing,
}

/// Find `rect`, measured from the top left of the target, in the window's pixels.
pub(super) fn region(
    frame: &Frame,
    id: &str,
    [left, top, width, height]: [u32; 4],
) -> Result<Region, Problem> {
    let missed = |why: String| Problem::Failed(why);
    let unknown = |why: &str| Err(Problem::Incomplete(why.into()));
    const PASSWORD: &str = "Keep password fields outside the screenshot region.";
    if frame.passwords.iter().any(|password| password == id) {
        return unknown(PASSWORD);
    }
    let boxes = &target(&frame.targets, id).map_err(missed)?.boxes;
    let join = |all: &mut dyn Iterator<Item = Edges>| {
        all.reduce(|a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        })
        .unwrap_or_default()
    };
    let whole = join(&mut boxes.iter().map(|b| b.0)).map(i64::from);
    let seen = join(&mut boxes.iter().map(|b| b.1)).map(i64::from);
    let (x, y) = (whole[0] + i64::from(left), whole[1] + i64::from(top));
    let (right, bottom) = (x + i64::from(width), y + i64::from(height));
    if x < seen[0].max(0) || y < seen[1].max(0) || right > seen[2] || bottom > seen[3] {
        return Err(missed(format!(
            "Keep the whole screenshot region inside the visible part of {id:?}."
        )));
    }
    if !frame.bitmap {
        return unknown("Windows gives no picture of a window that the uniform renderer draws. Remove `renderer` from app.json to compare screenshots.");
    }
    let covered = |cover| {
        frame.covers.iter().any(|(kind, edges)| {
            let [l, t, r, b] = edges.map(i64::from);
            *kind == cover && l < right && x < r && t < bottom && y < b
        })
    };
    if covered(Cover::Password) {
        return unknown(PASSWORD);
    }
    if covered(Cover::Document) {
        return unknown("Windows gives no picture of an `iframe` on the private desktop of a test. Keep it outside the screenshot region.");
    }
    if covered(Cover::Drawing) {
        return Ok(Region::Drawing);
    }
    // A fixed size lets the crop be compared after the target has moved.
    let pixels = |n: i64, scale: f32| (n as f64 * f64::from(scale)).round() as usize;
    let (sx, sy) = frame.scale;
    Ok(Region::Ready(Crop {
        at: (pixels(x, sx), pixels(y, sy)),
        size: (
            pixels(width.into(), sx).max(1),
            pixels(height.into(), sy).max(1),
        ),
    }))
}

/// Cut `crop` out of the rows of a window as RGB bytes.
pub(super) fn cut(window: &[u32], width: usize, crop: Crop) -> Result<Vec<u8>, Problem> {
    let ((x, y), (w, h)) = (crop.at, crop.size);
    if width == 0 || x + w > width || (y + h) * width > window.len() {
        // At a fractional scale, a crop that ends at the edge can round to one more pixel.
        return Err(Problem::Failed(
            "The screenshot region crosses the edge of the window at this display scale. Leave a pixel of space there.".into(),
        ));
    }
    let rows = window.chunks_exact(width).skip(y).take(h);
    let pixels = rows.flat_map(|row| &row[x..x + w]);
    Ok(pixels
        .flat_map(|p| [16, 8, 0].map(|s| (p >> s) as u8))
        .collect())
}

/// Keeps the window still while its file exists. Each request has its own, so the window cannot
/// take the next request for this one.
pub(super) struct Hold(PathBuf);

impl Hold {
    pub fn new(dir: &Path, request: usize) -> io::Result<Self> {
        let file = dir.join(format!("hold-{request}"));
        fs::write(&file, [])?;
        Ok(Self(file))
    }

    pub fn release(self) -> io::Result<()> {
        removed(|| fs::remove_file(&self.0))
    }
}

/// Another program, such as a virus scanner, can have a new file open for a moment.
fn removed(mut remove: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match remove() {
            Err(e) if e.kind() != io::ErrorKind::NotFound && retry(&e) => {
                if Instant::now() >= deadline {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            result => return result,
        }
    }
}

pub(super) fn retry(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::NotFound || matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

pub(super) fn unchanged(
    last: &mut Option<(String, Instant)>,
    reason: String,
    now: Instant,
) -> bool {
    if let Some((previous, since)) = last {
        if *previous == reason {
            return now.duration_since(*since) >= Duration::from_secs(3);
        }
    }
    *last = Some((reason, now));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(change: impl FnOnce(&mut serde_json::Value)) -> Frame {
        let mut frame = serde_json::json!({
            "window": 1, "buttons": 0, "hold": 2, "held": null, "version": 3, "bitmap": true,
            "scale": [1.0, 1.0],
            "targets": [{
                "id": "meter", "point": [184, 64], "text": "",
                "boxes": [[[24, 40, 344, 88], [24, 40, 344, 88]]],
            }],
            "passwords": [],
            "covers": [],
        });
        change(&mut frame);
        serde_json::from_value(frame).unwrap()
    }

    #[test]
    fn only_one_painted_target_in_pointer_range_can_receive_a_tap() {
        let row = |x, y| Target {
            id: "meter".into(),
            point: (x, y),
            text: String::new(),
            boxes: Vec::new(),
        };
        let rows = [row(0, 32767), row(1, 2)];
        assert_eq!(point(&rows[..1], "meter"), Ok((0, 32767)));
        assert!(point(&rows, "meter").unwrap_err().contains("Multiple"));
        assert!(point(&rows, "other").unwrap_err().contains("No painted"));
        for bad in [row(-1, 0), row(0, 32768)] {
            assert!(point(&[bad], "meter").unwrap_err().contains("range"));
        }
    }

    /// The crop of a case, or `drawing`, or why there is none.
    fn read(frame: &Frame, rect: [u32; 4]) -> String {
        match region(frame, "meter", rect) {
            Ok(Region::Ready(crop)) => format!("{:?} {:?}", crop.at, crop.size),
            Ok(Region::Drawing) => "drawing".into(),
            Err(Problem::Failed(why)) => format!("failed: {why}"),
            Err(Problem::Incomplete(why)) => format!("unknown: {why}"),
        }
    }

    #[test]
    fn a_crop_is_measured_from_its_target_in_logical_pixels() {
        const CROP: [u32; 4] = [144, 12, 32, 24];
        assert_eq!(read(&frame(|_| ()), CROP), "(168, 52) (32, 24)");
        let scaled = frame(|f| f["scale"] = serde_json::json!([1.5, 1.5]));
        assert_eq!(read(&scaled, CROP), "(252, 78) (48, 36)");
        // A link that wraps has the box around its fragments.
        let wrapped = frame(|f| {
            f["targets"][0]["boxes"] = serde_json::json!([
                [[60, 40, 100, 50], [60, 40, 100, 50]],
                [[20, 50, 80, 60], [20, 50, 80, 60]]
            ])
        });
        assert_eq!(read(&wrapped, [0, 0, 80, 20]), "(20, 40) (80, 20)");
        assert_eq!(
            read(&frame(|_| ()), [288, 24, 32, 24]),
            "(312, 64) (32, 24)"
        );
        for outside in [[289, 24, 32, 24], [288, 25, 32, 24]] {
            assert!(read(&frame(|_| ()), outside).starts_with("failed: Keep the whole"));
        }
        // A scroll port hides the left of the target.
        let clipped = frame(|f| f["targets"][0]["boxes"][0][1][0] = 169.into());
        assert!(read(&clipped, CROP).starts_with("failed: Keep the whole"));
    }

    #[test]
    fn a_crop_waits_for_its_canvas_and_names_what_has_no_picture() {
        const CROP: [u32; 4] = [144, 12, 32, 24];
        let cover =
            |kind: &str, edges: Edges| frame(|f| f["covers"] = serde_json::json!([[kind, edges]]));
        let meter = [24, 40, 344, 88];
        assert_eq!(read(&cover("drawing", meter), CROP), "drawing");
        assert!(read(&cover("password", meter), CROP).starts_with("unknown: Keep password"));
        assert!(read(&cover("document", meter), CROP).contains("`iframe`"));
        // One that only touches the crop is not in it.
        for beside in [[24, 40, 168, 88], [200, 40, 344, 88], [24, 76, 344, 88]] {
            assert_eq!(read(&cover("drawing", beside), CROP), "(168, 52) (32, 24)");
        }
        let elsewhere = frame(|f| f["bitmap"] = false.into());
        assert!(read(&elsewhere, CROP).contains("uniform renderer"));
        // The driver neither taps a password field nor reads its text.
        let password = frame(|f| {
            f["passwords"] = serde_json::json!(["meter"]);
            f["targets"] = serde_json::json!([]);
        });
        assert!(read(&password, CROP).starts_with("unknown: Keep password"));
        assert!(point(&password.targets, "meter").is_err());
    }

    #[test]
    fn a_cut_keeps_the_colours_of_its_rows() {
        let window: Vec<u32> = (0..12).map(|n| 0xff10_2000 + n).collect();
        let crop = |at, size| cut(&window, 4, Crop { at, size });
        let blue = |bytes: Vec<u8>| bytes.chunks(3).map(|p| p[2]).collect::<Vec<_>>();
        let inside = crop((1, 1), (2, 2)).ok().unwrap();
        assert_eq!(inside[..3], [0x10, 0x20, 5]);
        assert_eq!(blue(inside), [5, 6, 9, 10]);
        for past in [crop((3, 0), (2, 1)), crop((0, 2), (1, 2))] {
            assert!(matches!(past, Err(Problem::Failed(why)) if why.contains("edge")));
        }
    }

    #[test]
    fn a_released_request_lets_the_window_go_on_while_the_next_one_holds() {
        let dir = tempfile::tempdir().unwrap();
        let first = Hold::new(dir.path(), 1).unwrap();
        let file = first.0.clone();
        assert!(file.exists());
        first.release().unwrap();
        let next = Hold::new(dir.path(), 2).unwrap();
        assert!(!file.exists() && next.0.exists());
    }

    #[test]
    fn a_file_in_use_is_removed_once_it_is_free() {
        let mut answers = [32, 5].into_iter();
        let mut remove = || {
            answers
                .next()
                .map_or(Ok(()), |c| Err(io::Error::from_raw_os_error(c)))
        };
        assert!(removed(&mut remove).is_ok());
        assert!(answers.next().is_none());
        assert!(removed(|| Err(io::ErrorKind::InvalidData.into())).is_err());
    }

    #[test]
    fn a_busy_receipt_is_retried() {
        for code in [5, 32, 33] {
            assert!(retry(&io::Error::from_raw_os_error(code)));
        }
        assert!(!retry(&io::ErrorKind::InvalidData.into()));
    }

    #[test]
    fn changing_text_gets_a_fresh_settling_interval() {
        let mut last = None;
        let start = Instant::now();
        let mut stable =
            |s, value: &str| unchanged(&mut last, value.into(), start + Duration::from_secs(s));
        assert!(!stable(0, "one"));
        assert!(!stable(2, "two"));
        assert!(!stable(3, "two"));
        assert!(stable(5, "two"));
    }
}
