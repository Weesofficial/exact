//! The plain face of a control that the scene leaves to its host.
use super::*;

// Snapping a one-unit border can leave different radii on the four
// inner corners. Only the short bands at the ends need individual rows.
fn control_inset(quads: &mut Vec<Quad>, rect: Rect, radii: Radii, clip: Clip, rgba: u32) -> bool {
    if radii == [(radii[0].0, radii[0].0); 4] {
        return solid(quads, rect, radii, clip, rgba);
    }
    let band = radii.iter().map(|r| r.1).max().unwrap();
    if band > 32 || clip.round.is_some() {
        return false;
    }
    let shape = Clip {
        rect,
        round: Some((rect, radii)),
    };
    let mut y = rect.y;
    let bottom = rect.y + rect.h;
    while y < bottom {
        let (x, end) = shape.columns(y, rect.x, rect.x + rect.w);
        let h = if y == rect.y + band {
            (rect.h - 2 * band).max(1)
        } else {
            1
        };
        let row = Rect::new(x, y, end - x, h);
        if !solid(quads, row, SQUARE, clip, rgba) {
            return false;
        }
        y += h;
    }
    true
}

/// The box inside a field's border and padding, or inside `margins` without either.
pub(super) fn content(view: &View<'_>, id: u32, rect: Rect, margins: [i32; 4]) -> Rect {
    match view.companion.insets.get(&id) {
        Some(&[t, r, b, l]) => Rect::snap(
            rect.x as f32 + l,
            rect.y as f32 + t,
            (rect.w as f32 - l - r).max(0.),
            (rect.h as f32 - t - b).max(0.),
        ),
        None => rect.inset(margins),
    }
}

/// A control the scene leaves to its host, drawn plainly, as `paint.rs`
/// says at its head. Returns the corners its shape has.
#[allow(clippy::too_many_arguments)]
pub(super) fn face<const HARDWARE: bool>(
    view: &View<'_>,
    out: &mut Painted,
    id: u32,
    kind: Kind,
    bounds: Rect,
    layout_clip: Clip,
    alpha: u32,
    flags: u32,
    native_field: Option<(Palette, u32)>,
    palette: Palette,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) -> Radii {
    let disabled = flags & flag::DISABLED != 0;
    let field = native_field.map(|(palette, _)| palette);
    let mut colours = palette.face(kind == Kind::Field, field, disabled);
    if cfg!(windows) && kind == Kind::Button && !disabled {
        let style = view.companion.node(id).and_then(|meta| {
            let index = usize::from(meta.button_style).checked_sub(1)?;
            exact_schema::BUTTON_STYLES.get(index).copied()
        });
        if style == Some("bordered-prominent") {
            use exact_scene::ColourRole::{AccentColor, AccentColorText};
            if let (Some(fill), Some(text)) =
                (palette.role(AccentColor), palette.role(AccentColorText))
            {
                colours = [fill, text, fill];
            }
        }
    }
    let [ground, ink, edge] = colours.map(|colour| faded(colour, alpha));
    let frame = &mut out.frame;
    let grid = native.grid();
    let rect = grid.rect(bounds);
    let clip = grid.clip(layout_clip);
    let border = grid.widths(bounds, [1; 4]);
    let draw_face = |frame: &mut Frame, radii| {
        frame.bordered(rect, radii, ground, border, [edge; 4], clip);
    };
    let title = |text, rect, ink, white_space| Label {
        id,
        face: id,
        text,
        rect,
        width: rect.w as u32,
        clip: layout_clip.within(rect),
        ink,
        button: kind != Kind::Field,
        runs: &[],
        white_space,
        break_words: false,
    };
    match kind {
        Kind::Progress => {
            finish::<HARDWARE>(frame, batch, native);
            draw_face(frame, SQUARE);
            let authored = view.snapshot.row::<Authored>(id).map(|(row, _)| *row);
            if let Some(row) = authored.filter(|row| row.state & state::VALUED != 0) {
                let inside = grid.rect(bounds.inset([2; 4]));
                let done = i64::from(inside.w) * i64::from(row.value.min(1_000_000)) / 1_000_000;
                let bar = Rect {
                    w: done as i32,
                    ..inside
                }
                .mirror(inside, flags & flag::LAYOUTRTL != 0);
                frame.fill(bar, SQUARE, clip, ink);
            }
            SQUARE
        }
        Kind::Field => {
            finish::<HARDWARE>(frame, batch, native);
            let meta = view.companion.node(id);
            // An idle field in a window keeps the author's box, also when the presenter
            // declines its label. An editor needs a ground for its caret.
            let own = native_field.is_some() && flags & flag::FIELDBARE != 0;
            if !own {
                draw_face(frame, SQUARE);
            }
            let mut content = content(view, id, bounds, [1, 1 + FIELD_PAD, 1, 1 + FIELD_PAD]);
            if !own {
                // The frame takes a pixel that the padding may not have.
                content = content.intersect(bounds.inset([1; 4]));
            }
            let within = grid.rect(content);
            let middle = within.y + (within.h - font::LINE as i32) / 2;
            let value = field_value(view.snapshot, view.companion, view.typed, id);
            let secure = meta.is_some_and(|m| m.secure);
            let caret = view.caret == Some(id);
            let (value, end) = if caret {
                field_tail(value, within.w, secure)
            } else {
                (value, 0)
            };
            let placeholder = meta.and_then(|m| m.placeholder.as_deref()).unwrap_or("");
            let mask;
            let (shown, mut colour) = match (value.is_empty(), secure) {
                (true, _) => (placeholder, faded(DISABLED_INK, alpha)),
                (false, true) => {
                    mask = "*".repeat(value.chars().count());
                    (mask.as_str(), ink)
                }
                (false, false) => (value, ink),
            };
            let quiet = colour;
            if let Some((palette, text)) = native_field {
                let hint = meta.and_then(|m| m.preferences.as_ref()?.placeholder_colour);
                let chosen = hint.is_some() || palette.contrast().is_some();
                colour = match (value.is_empty(), chosen) {
                    (true, true) => faded(palette.hint(hint), alpha),
                    (false, _) if !disabled => faded(text, alpha),
                    _ => colour,
                };
                let label = title(shown, content, colour, Pre);
                if native.label(view, frame, label, batch) {
                    return SQUARE;
                }
            }
            if own && disabled {
                draw_face(frame, SQUARE);
            }
            if !own || disabled {
                // The author's ink may not show on the control's own ground.
                colour = quiet;
            }
            let inside = clip.within(within);
            let left = within.x - (end + 1 - within.w).max(0);
            frame.text(shown, left, middle, 1, inside, colour);
            if caret {
                let bar = Rect::new(left + end, middle + 1, 1, font::LINE as i32 - 2);
                frame.fill(bar, SQUARE, inside, ink);
            }
            SQUARE
        }
        _ => {
            let radii = grid.radii(CONTROL_RADII);
            // For an opaque control the border is the outer fill minus its inset.
            if !HARDWARE
                || !batch.as_mut().is_some_and(|quads| {
                    let (inset, corners) = inner(rect, radii, border);
                    solid(quads, rect, radii, clip, edge)
                        && control_inset(quads, inset, corners, clip, ground)
                })
            {
                finish::<HARDWARE>(frame, batch, native);
                draw_face(frame, radii);
            }
            if kind == Kind::Switch {
                let row = view.snapshot.row::<Authored>(id);
                let on = row.is_some_and(|(row, _)| row.state & state::CHECKED != 0);
                let track = bounds.inset([2; 4]);
                let width = track.h.min(track.w / 2);
                let x = track.x + if on { track.w - width } else { 0 };
                let thumb = Rect::new(x, track.y, width, track.h);
                let thumb = grid.rect(thumb.mirror(bounds, flags & flag::LAYOUTRTL != 0));
                let corners = grid.radii([(width / 2, width / 2); 4]);
                let queue = |quads: &mut Vec<Quad>| solid(quads, thumb, corners, clip, edge);
                if !HARDWARE || !batch.as_deref_mut().is_some_and(queue) {
                    finish::<HARDWARE>(frame, batch, native);
                    frame.fill(thumb, corners, clip, edge);
                }
                return CONTROL_RADII;
            }
            let label = if cfg!(feature = "toggles") && kind == Kind::File {
                view.typed
                    .get(&id)
                    .cloned()
                    .or_else(|| view.snapshot.name(id).filter(|name| !name.is_empty()))
                    .unwrap_or_else(|| "Choose file".into())
            } else {
                label(view.snapshot, id)
            };
            #[cfg(feature = "artwork")]
            let bounds = artwork::icon::<HARDWARE>(
                view,
                frame,
                id,
                &label,
                (bounds, layout_clip),
                alpha,
                (palette, ink),
                batch,
                native,
            )
            .unwrap_or(bounds);
            let clip = clip.within(rect);
            if native.label(view, frame, title(&label, bounds, ink, Nowrap), batch) {
                return CONTROL_RADII;
            }
            // The symbol takes its part of the button.
            #[cfg(feature = "artwork")]
            let rect = grid.rect(bounds);
            let middle = rect.y + (rect.h - font::LINE as i32) / 2;
            let left = rect.x + (rect.w - font::width(&label) as i32) / 2;
            caption::<HARDWARE>(frame, batch, &label, (left, middle), 1, clip, ink);
            CONTROL_RADII
        }
    }
}
