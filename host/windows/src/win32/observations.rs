//! Only the test program publishes the window and its painted targets.
use display::{frame::Grid, Rect};
use exact_scene::Kind;
use std::{fs, path::PathBuf};

// A stale press or release becomes Cancel or Lift before dispatch.
pub(super) fn button(event: &crate::Input) -> bool {
    use crate::Input;
    match event {
        Input::Down(..) | Input::Up(..) | Input::MouseUp(..) => true,
        #[cfg(feature = "pointers")]
        Input::MouseDown(..) => true,
        _ => false,
    }
}

/// Asks for a still window. `wparam` numbers the request.
pub(super) const HOLD: u32 = super::WM_APP + 55;

/// Tell the driver what the window shows. False means that a newer frame is due first.
pub(super) fn publish<C: crate::Sources>(
    display: &crate::Display<C>,
    window: usize,
    buttons: Option<usize>,
    bitmap: bool,
    held: Option<usize>,
) -> Result<bool, String> {
    let host = &display.host;
    let Some(frame) = host.presented().filter(|_| !host.stale()) else {
        return Ok(false);
    };
    let grid = Grid::new(host.size(), display.view.shown);
    let edges = |r: Rect| [r.x, r.y, r.x + r.w, r.y + r.h];
    let mut targets: Vec<serde_json::Value> = Vec::new();
    let mut seen = std::collections::HashMap::new();
    let mut covers = Vec::new();
    let mut passwords = Vec::new();
    #[cfg(feature = "surfaces")]
    let drawing: Vec<_> = display.view.surfaces.drawing().collect();
    #[cfg(not(feature = "surfaces"))]
    let drawing: Vec<u32> = Vec::new();
    for place in &frame.places {
        let shown = place.rect.intersect(place.clip);
        let bounds = grid.rect(shown);
        if bounds.is_empty() {
            continue;
        }
        let meta = host.companion().nodes.get(&place.node);
        let secure = meta.is_some_and(|m| m.secure);
        let kind = host.snapshot().item(place.node).map(|i| i.node.kind);
        let cover = if secure {
            Some("password")
        } else if kind.and_then(Kind::of) == Some(Kind::WebView) {
            Some("document")
        } else {
            drawing.contains(&place.node).then_some("drawing")
        };
        covers.extend(cover.map(|why| (why, edges(shown))));
        let Some(id) = meta.and_then(|m| m.test_id.as_deref()) else {
            continue;
        };
        if secure {
            passwords.push(id);
            continue;
        }
        // A wrapped link has one hit rectangle per fragment. Tap inside
        // the first visible one, since the union can include another link.
        if let Some(&at) = seen.get(&place.node) {
            let target: &mut serde_json::Value = &mut targets[at];
            let boxes = target["boxes"].as_array_mut().unwrap();
            boxes.push(serde_json::json!([edges(place.rect), edges(shown)]));
            continue;
        }
        seen.insert(place.node, targets.len());
        targets.push(serde_json::json!({
            "id": id,
            "point": [bounds.x + bounds.w / 2, bounds.y + bounds.h / 2],
            "text": crate::tree::visible_text(host.snapshot(), place.node),
            "boxes": [[edges(place.rect), edges(shown)]],
        }));
    }
    // A change of focus alone can move an editor, so both counts tell a page from the next.
    let version = display
        .view
        .targets
        .version
        .load(std::sync::atomic::Ordering::Acquire);
    let shown = serde_json::json!({
        "window": window,
        "buttons": buttons,
        "hold": HOLD,
        "held": held,
        "version": version + display.view.installs,
        "bitmap": bitmap,
        "scale": grid.scale(),
        "targets": targets,
        "passwords": passwords,
        "covers": covers,
    });
    let dir = directory()?;
    let next = dir.join("next");
    fs::write(&next, shown.to_string())
        .and_then(|()| replace(|| fs::rename(&next, dir.join("shown"))))
        .map_err(|e| e.to_string())?;
    Ok(true)
}

fn directory() -> Result<PathBuf, String> {
    std::env::var_os("EXACT_TEST_DIRECTORY")
        .map(PathBuf::from)
        .ok_or_else(|| "missing test directory".into())
}

/// Present nothing while the driver reads the window. It removes the request's file when it is done.
pub(super) fn keep_still(held: Option<usize>) -> Result<(), String> {
    use std::time::{Duration, Instant};
    let Some(request) = held else {
        return Ok(());
    };
    let file = directory()?.join(format!("hold-{request}"));
    let deadline = Instant::now() + Duration::from_secs(15);
    while file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

fn replace(mut rename: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match rename() {
            // The reader may still hold the previous frame. If the case times
            // out, leave the window alive for the driver to close.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                if Instant::now() >= deadline {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            result => return result,
        }
    }
}

#[test]
fn a_reader_cannot_abort_the_presentation() {
    let mut errors = [5, 32, 33].into_iter();
    replace(|| match errors.next() {
        Some(code) => Err(std::io::Error::from_raw_os_error(code)),
        None => Ok(()),
    })
    .unwrap();
    assert!(replace(|| Err(std::io::ErrorKind::NotFound.into())).is_err());
}
