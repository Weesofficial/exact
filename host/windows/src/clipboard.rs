//! Windows clipboard formats for @exact/clipboard (LLP 1133.006).
//! PNG is offered first, then an sRGB bitmap when valid, then optional text.

mod image;
pub use image::Image;

#[cfg(windows)]
mod system;
#[cfg(windows)]
pub(crate) use system::{show_paste_warning, Clipboard};

use std::cell::RefCell;

#[cfg(any(windows, test))]
use exact_painted::presenter::clipboard::Paste as Contents;

#[cfg(any(windows, test))]
#[derive(Default)]
struct PastedImages {
    files: Vec<(exact_data::documents::Temporary, PasteFolder)>,
    bytes: usize,
}

#[cfg(any(windows, test))]
const MAX_PASTED_IMAGES: usize = 128;
#[cfg(any(windows, test))]
const MAX_PASTED_BYTES: usize = 256 * 1024 * 1024;
#[cfg(any(windows, test))]
const PASTED_LIMIT: &str =
    "This window has reached its pasted image limit. Attach the image as a file or reopen the window.";

#[cfg(any(windows, test))]
struct PasteFolder(std::path::PathBuf);

#[cfg(any(windows, test))]
impl PasteFolder {
    fn create() -> std::io::Result<Self> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("exact-paste-{}-{stamp}-{id}", std::process::id()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

#[cfg(any(windows, test))]
impl Drop for PasteFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(any(windows, test))]
impl PastedImages {
    /// Whether no image can be kept, so a paste need not convert one.
    fn full(&self) -> bool {
        self.files.len() >= MAX_PASTED_IMAGES || self.bytes >= MAX_PASTED_BYTES
    }

    fn read_private(&mut self, with_files: bool) -> Result<Contents, String> {
        PRIVATE.with(|board| {
            let board = board.borrow();
            self.offer(
                board
                    .text
                    .clone()
                    .filter(|text| !text.is_empty() || board.image.is_none()),
                Ok(board
                    .image
                    .as_ref()
                    .filter(|_| with_files)
                    .map(|image| image.png.as_slice())),
            )
        })
    }

    fn offer(
        &mut self,
        text: Option<String>,
        png: Result<Option<&[u8]>, String>,
    ) -> Result<Contents, String> {
        // Some image producers offer an empty text format too. A passive paste
        // listener must never turn that into deletion of the selected text.
        let text = text.filter(|text| !text.is_empty() || matches!(png, Ok(None)));
        let file = png.and_then(|png| png.map(|png| self.keep(png)).transpose());
        let files = match file {
            Ok(file) => file.into_iter().collect(),
            Err(_) if text.is_some() => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(Contents { text, files })
    }

    fn keep(&mut self, png: &[u8]) -> Result<String, String> {
        use std::io::Write;
        if png.len() > image::MOST_FILE {
            return Err("The pasted image exceeds 64 MiB. Try a smaller image.".into());
        }
        if self.files.len() >= MAX_PASTED_IMAGES || png.len() > MAX_PASTED_BYTES - self.bytes {
            return Err(PASTED_LIMIT.into());
        }
        let folder = PasteFolder::create().map_err(|error| error.to_string())?;
        let path = folder.0.join("image.png");
        std::fs::File::create_new(&path)
            .and_then(|mut file| file.write_all(png))
            .map_err(|error| error.to_string())?;
        let document = exact_data::documents::Temporary::new(&path, 0)
            .ok_or("Could not open the pasted image as a document.")?;
        let handle = document.path().to_owned();
        self.files.push((document, folder));
        self.bytes += png.len();
        Ok(handle)
    }
}

/// One validated clipboard item. Preparing it does not change the clipboard.
#[derive(Default)]
pub struct Item {
    /// Unicode text, when the item carries text/plain.
    pub text: Option<String>,
    /// Decoded pixels with colour information, without text or EXIF metadata.
    pub image: Option<Image>,
}

impl Item {
    /// The bounded agent disclosure: types and dimensions, never image bytes.
    pub fn description(&self, agent: bool) -> serde_json::Value {
        use serde_json::json;
        let mut types = Vec::new();
        let mut platform_types = Vec::new();
        if self.text.is_some() {
            types.push("text/plain");
        }
        if let Some(image) = &self.image {
            types.push("image/png");
            platform_types.push("PNG");
            if image.dib.is_some() {
                platform_types.push("CF_DIBV5");
            }
        }
        if self.text.is_some() {
            platform_types.push("CF_UNICODETEXT");
        }
        let mut shown = json!({
            "types": types, "platformTypes": platform_types,
            "pasteboard": if agent { "memory" } else { "Windows" },
        });
        if let Some(text) = &self.text {
            shown["text"] = json!(text.chars().take(200).collect::<String>());
        }
        if let Some(image) = &self.image {
            shown["image"] = image.description();
        }
        shown
    }
}

thread_local! {
    // The Windows carrier has one session per window thread. Its agent
    // pasteboard is also used by the presenter's text clipboard adapter.
    pub(crate) static PRIVATE: RefCell<Item> = RefCell::new(Item::default());
}

/// Replace this thread's clipboard with a prepared item. Under the agent
/// keep it in memory; otherwise require the host window on this thread.
/// Nothing is emptied for an empty item.
pub fn write(item: Item, agent: bool) -> Result<(), String> {
    if item.text.is_none() && item.image.is_none() {
        return Ok(());
    }
    if agent {
        PRIVATE.with(|board| *board.borrow_mut() = item);
        return Ok(());
    }
    #[cfg(windows)]
    return system::write(&item);
    #[cfg(not(windows))]
    Err("Windows clipboard is unavailable on this host".into())
}

#[cfg(any(windows, test))]
pub(super) fn text_bytes(text: &str) -> Vec<u8> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain(Some(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

#[cfg(any(windows, test))]
pub(crate) fn run_headless<D: exact_runner::DataSource + Default>(
    config: &mut exact_painted::app::Config,
    started: std::time::Instant,
) -> i32 {
    let adapter: Box<dyn exact_painted::presenter::clipboard::Clipboard> = if substituting() {
        Box::<Memory>::default()
    } else {
        #[cfg(windows)]
        match Clipboard::headless() {
            Ok(adapter) => Box::new(adapter),
            Err(error) => {
                eprintln!("exact-windows: {error}");
                return 1;
            }
        }
        #[cfg(not(windows))]
        return 1;
    };
    exact_painted::app::run_headless::<D>(config, started, Some(adapter))
}

/// Ask the clipboard used by the editor's Paste.
#[cfg(windows)]
pub(crate) fn paste_available(with_files: bool) -> bool {
    paste_from(substituting(), with_files, || {
        system::paste_available(with_files)
    })
}

#[cfg(any(windows, test))]
fn paste_from(substituting: bool, with_files: bool, system: impl FnOnce() -> bool) -> bool {
    match substituting {
        true => PRIVATE.with(|board| {
            let board = board.borrow();
            board.text.is_some() || with_files && board.image.is_some()
        }),
        false => system(),
    }
}

#[cfg(any(windows, test))]
fn substituting() -> bool {
    exact_painted::picker::agent()
        && std::env::var("EXACT_DEVICE").as_deref() != Ok("real")
        && !std::env::var("EXACT_AGENT_BIND")
            .unwrap_or_default()
            .split(',')
            .any(|s| s == "clipboard")
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct Memory(PastedImages);
#[cfg(any(windows, test))]
impl exact_painted::presenter::clipboard::Clipboard for Memory {
    fn read_text(&mut self) -> Result<Option<String>, String> {
        Ok(PRIVATE.with(|board| board.borrow().text.clone()))
    }
    fn read_paste(&mut self, with_files: bool) -> Result<Contents, String> {
        self.0.read_private(with_files)
    }
    fn write_text(&mut self, text: &str) -> Result<(), String> {
        write(
            Item {
                text: Some(text.into()),
                image: None,
            },
            true,
        )
    }
}
#[cfg(any(windows, test))]
impl Drop for Memory {
    fn drop(&mut self) {
        PRIVATE.with(|board| *board.borrow_mut() = Item::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_paste_provides_a_document_without_changing_the_selected_text() {
        use exact_painted::{presenter::PainterChoice, Presenter};
        let plan = contract::compile(
            r#"component App
  state received = ""
  action pasted(e: ClipboardEvent)
    if e.files.length > 0
      received = e.files.join("")
      if e.text != ""
        preventDefault()
  view
    column paste=pasted width=240
      textarea value="seed" testId="editor" width=200 height=64
      input value=received aria-label="Received document" testId="received" width=200 height=32
"#,
        )
        .unwrap()
        .encode();
        let (mut p, warning) = Presenter::boot_with(
            &plan,
            (),
            (240., 180.),
            1.,
            Default::default(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(warning.is_none(), "{warning:?}");
        p.set_clipboard(Box::<Memory>::default());
        let [editor, received] = ["editor", "received"].map(|name| {
            let k = p.host().kernel();
            k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
        });
        let chord = |p: &mut Presenter<()>, code, key| {
            for (code, key, down) in [
                ("ControlLeft", "Control", true),
                (code, key, true),
                (code, key, false),
                ("ControlLeft", "Control", false),
            ] {
                crate::keyboard::press(p, (code, key), None, down, false);
            }
        };
        let value = |p: &mut Presenter<()>, id| {
            p.access_tree()
                .0
                .into_iter()
                .find(|node| node.view == id)
                .unwrap()
                .value
        };
        p.tap(editor).unwrap();
        chord(&mut p, "KeyA", "a");
        let pixel = [40, 20, 10, 255];
        let png = image::bitmap_png(1, 1, vec![pixel[2], pixel[1], pixel[0], 0]).unwrap();
        let mut paths = Vec::new();
        for text in [None, Some(String::new()), Some("canceled".to_owned())] {
            write(
                Item {
                    text,
                    image: Some(Image::decode(&png).unwrap()),
                },
                true,
            )
            .unwrap();
            assert!(paste_from(true, true, || false));
            chord(&mut p, "KeyV", "v");
            assert_eq!(value(&mut p, editor), "seed");
            let handle = value(&mut p, received);
            assert!(
                paths.iter().all(|(_, earlier)| *earlier != handle),
                "each paste delivers its own document"
            );
            assert!(
                handle.starts_with("doc:/") && handle.ends_with("/image.png"),
                "{handle}"
            );
            let watch = exact_data::documents::watch_topic(&handle, false);
            let path = exact_data::documents::watched(&watch, 0).unwrap().real;
            let mut reader =
                png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()))
                    .read_info()
                    .unwrap();
            let mut pixels = [0; 4];
            reader.next_frame(&mut pixels).unwrap();
            assert_eq!(pixels, pixel);
            paths.push((path, handle));
        }
        write(
            Item {
                text: Some("plain".into()),
                image: None,
            },
            true,
        )
        .unwrap();
        chord(&mut p, "KeyV", "v");
        assert_eq!(value(&mut p, editor), "plain");
        drop(p);
        for (path, handle) in paths {
            assert!(!path.exists());
            assert!(exact_data::documents::resolve(&handle, 0).is_err());
        }
    }

    #[test]
    fn refusing_another_image_keeps_earlier_grants_until_the_window_closes() {
        let png = image::bitmap_png(1, 1, vec![0; 4]).unwrap();
        let mut clipboard = Memory::default();
        let first = clipboard.0.keep(&png).unwrap();
        clipboard.0.bytes = MAX_PASTED_BYTES;
        let warning = clipboard
            .0
            .offer(Some(String::new()), Ok(Some(&png)))
            .err()
            .unwrap();
        assert!(warning.contains("pasted image limit"));
        let plain = clipboard
            .0
            .offer(Some("plain".into()), Ok(Some(&png)))
            .unwrap();
        assert!(plain.files.is_empty());
        assert_eq!(plain.text.as_deref(), Some("plain"));
        assert!(exact_data::documents::resolve(&first, 0).is_ok());
        assert!(clipboard.0.full());
        drop(clipboard);
        assert!(exact_data::documents::resolve(&first, 0).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn mouse_selection_copies_both_drag_directions_into_a_windows_textarea() {
        use exact_painted::{presenter::PainterChoice, Presenter};
        let plan = contract::compile(
            r#"component App
  view
    column width=240
      text "First" testId="first" user-select="text" width=200 height=32
      text "Second" testId="second" user-select="text" width=200 height=32
      textarea testId="editor" width=200 height=64
"#,
        )
        .unwrap()
        .encode();
        let (mut p, warning) = Presenter::boot_with(
            &plan,
            (),
            (240., 180.),
            1.,
            Default::default(),
            PainterChoice::Cpu,
        )
        .unwrap();
        assert!(warning.is_none(), "{warning:?}");
        p.set_clipboard(Box::<Memory>::default());
        let [first, second, editor] = ["first", "second", "editor"].map(|name| {
            let k = p.host().kernel();
            k.node_by_key(k.find_by_test_id(name)[0]).unwrap().id
        });
        let point = |p: &mut Presenter<()>, id, start: bool| {
            let (x, y, w, h) = p.boxes().iter().find(|b| b.id == id).unwrap().rect;
            (x + if start { 1. } else { w - 1. }, y + h / 2.)
        };
        let start = point(&mut p, first, true);
        let end = point(&mut p, second, false);
        let chord = |p: &mut Presenter<()>, code, key| {
            for (code, key, down) in [
                ("ControlLeft", "Control", true),
                (code, key, true),
                (code, key, false),
                ("ControlLeft", "Control", false),
            ] {
                crate::keyboard::press(p, (code, key), None, down, false);
            }
        };
        for (from, to, time) in [(start, end, 1.), (end, start, 4.)] {
            write(
                Item {
                    text: Some("unchanged".into()),
                    image: None,
                },
                true,
            )
            .unwrap();
            p.pointer_down_with_clicks(from.0, from.1, time, 1).unwrap();
            p.pointer_move(to.0, to.1, time + 1.).unwrap();
            p.pointer_up(to.0, to.1, time + 2.).unwrap();
            chord(&mut p, "KeyC", "c");
            assert_eq!(
                PRIVATE.with(|v| v.borrow().text.clone()).as_deref(),
                Some("First\nSecond")
            );
            p.tap(editor).unwrap();
            chord(&mut p, "KeyA", "a");
            chord(&mut p, "KeyV", "v");
            let field = p
                .access_tree()
                .0
                .into_iter()
                .find(|v| v.view == editor)
                .unwrap();
            assert_eq!(field.value, "First\nSecond");
        }
    }

    /// The edit menu offers Paste from the board Ctrl+V pastes from: the
    /// memory board under the agent, whatever the Windows clipboard holds.
    #[test]
    fn paste_is_offered_from_the_board_the_editor_pastes_from() {
        PRIVATE.with(|board| *board.borrow_mut() = Item::default());
        assert!(
            !paste_from(true, false, || true),
            "nothing copied in the app"
        );
        let copied = Item {
            text: Some("copied".into()),
            image: None,
        };
        write(copied, true).unwrap();
        assert!(paste_from(true, false, || false), "an in-app copy");
        assert!(paste_from(false, false, || true));
        assert!(!paste_from(false, false, || false));
        PRIVATE.with(|board| *board.borrow_mut() = Item::default());
    }
}
