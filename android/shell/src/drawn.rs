//! What the view of an app's `Surface` and its frame thread pass each other (LLP 1009).
use exact_gpu_surface::Link;
#[cfg(any(test, target_os = "android"))]
use exact_gpu_surface::Phase;
use std::sync::{Arc, OnceLock};

#[cfg(any(test, target_os = "android"))]
// MotionEvent actions, normalized to the one contact that changed.
pub(crate) fn phase(action: i32) -> Phase {
    match action {
        0 => Phase::Down,
        1 => Phase::Up,
        2 => Phase::Move,
        7 | 9 => Phase::Hover,
        10 => Phase::Leave,
        _ => Phase::Cancel,
    }
}

/// MotionEvent tool type and the button state at the start of the contact.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn pointer(
    action: i32,
    slot: i32,
    at: [f32; 2],
    tool: i32,
    buttons: i32,
    meta: i32,
) -> exact_gpu_surface::Pointer {
    use exact_gpu_surface::{Pointer, PointerKind};
    Pointer {
        phase: phase(action),
        contact: slot as u8,
        at,
        kind: match tool {
            1 => PointerKind::Touch,
            2 | 4 => PointerKind::Pen,
            3 => PointerKind::Mouse,
            _ => PointerKind::Unknown,
        },
        button: match buttons & buttons.wrapping_neg() {
            // Stylus barrel buttons act like the right and middle mouse buttons.
            2 | 32 => 2,
            4 | 64 => 1,
            8 => 3,
            16 => 4,
            _ => 0,
        },
        modifiers: modifiers(meta),
    }
}

/// The modifiers of an Android event's meta state.
#[cfg(any(test, target_os = "android"))]
pub(crate) fn modifiers(meta: i32) -> exact_gpu_surface::Modifiers {
    exact_gpu_surface::Modifiers {
        shift: meta & 1 != 0,
        control: meta & 0x1000 != 0,
        alt: meta & 2 != 0,
        meta: meta & 0x1_0000 != 0,
    }
}

type Ask = Box<dyn Fn() + Send + Sync>;

/// The link of one mounted surface, and the way to ask it for a frame.
#[derive(Clone)]
pub struct Drawn {
    pub link: Link,
    draw: Arc<OnceLock<Ask>>,
    glyphs: AndroidGlyphs,
}
impl Drawn {
    /// `tell` runs on the frame thread, and says that a message waits.
    pub fn new(tell: Arc<dyn Fn() + Send + Sync>, paint: Arc<Paint>) -> Self {
        Self {
            link: Link::new(tell),
            draw: Arc::default(),
            glyphs: AndroidGlyphs(paint),
        }
    }
    /// Each handle belongs to the mounted surface’s frame thread.
    pub fn glyphs(&self) -> Box<dyn Glyphs> {
        Box::new(self.glyphs.clone())
    }
    /// Sets, once and before the mount opens, what asks for a frame.
    pub fn draws_with(&self, ask: impl Fn() + Send + Sync + 'static) {
        let _ = self.draw.set(Box::new(ask));
    }
    /// Passes the arguments that the canvas has now. The surface hears them once, before its next
    /// draw, if one differs. The first draw takes the ones from before the mount opened.
    pub fn set_args(&self, args: &[u8]) {
        self.request_if(self.link.set_args(args));
    }

    pub fn step(&self, input: exact_gpu_surface::Input<'_>) {
        self.link.step(input);
        self.request_if(true);
    }

    /// Whether the surface hears the key.
    pub fn key(&self, key: exact_gpu_surface::Key<'_>) -> bool {
        let accepted = self.link.key(key);
        self.request_if(accepted);
        accepted
    }

    #[cfg(feature = "surface-ime")]
    pub fn edit(&self, edit: exact_gpu_surface::Edit) -> bool {
        let accepted = self.link.edit(edit);
        self.request_if(accepted);
        accepted
    }

    pub fn set_reading(&self, reading: bool) {
        self.request_if(self.link.read(reading));
    }

    fn request_if(&self, changed: bool) {
        if changed {
            if let Some(ask) = self.draw.get() {
                ask();
            }
        }
    }
}

use exact_gpu_surface::{Bitmap, Font, Glyphs, Metrics, Pixels};

/// A null cluster asks for the font's measures. The view returns little-endian words,
/// followed for a cluster by the premultiplied RGBA bytes of its Android bitmap.
type Paint = dyn Fn(&Font<'_>, Option<&str>) -> Option<Vec<u8>> + Send + Sync;

#[derive(Clone)]
struct AndroidGlyphs(Arc<Paint>);

impl Glyphs for AndroidGlyphs {
    fn metrics(&mut self, font: &Font<'_>) -> Metrics {
        let Some(bytes) = (self.0)(font, None) else {
            return exact_gpu_surface::Boxes.metrics(font);
        };
        let ([advance, ascent, descent], []) = bytes.as_chunks::<4>() else {
            return exact_gpu_surface::Boxes.metrics(font);
        };
        let [advance, ascent, descent] = [*advance, *ascent, *descent].map(f32::from_le_bytes);
        Metrics {
            advance,
            ascent,
            descent,
        }
    }

    fn rasterize(&mut self, cluster: &str, font: &Font<'_>) -> Option<Bitmap> {
        let mut bytes = (self.0)(font, Some(cluster))?;
        let (header, pixels) = bytes.split_at_checked(16)?;
        let mut words = header
            .chunks_exact(4)
            .map(|word| i32::from_le_bytes(word.try_into().unwrap()));
        let width = u32::try_from(words.next()?).ok()?;
        let height = u32::try_from(words.next()?).ok()?;
        let left = words.next()?;
        let top = words.next()?;
        if u64::from(width) * u64::from(height) != pixels.len() as u64 / 4 || pixels.len() % 4 != 0
        {
            return None;
        }
        let pixels = if pixels
            .chunks_exact(4)
            .all(|p| p[0] == p[3] && p[1] == p[3] && p[2] == p[3])
        {
            Pixels::Alpha(pixels.chunks_exact(4).map(|p| p[3]).collect())
        } else {
            bytes.drain(..16);
            Pixels::Color(bytes)
        };
        Some(Bitmap {
            size: [width, height],
            left,
            top,
            pixels,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn contact_zero_keeps_its_tool_and_button() {
        use exact_gpu_surface::{Input, PointerKind::*};
        let drawn = Drawn::new(Arc::new(|| {}), Arc::new(|_, _| None));
        for (tool, kind, buttons, button) in [
            (0, Unknown, 0, 0),
            (1, Touch, 0, 0),
            (2, Pen, 0, 0),
            (2, Pen, 32, 2),
            (2, Pen, 64, 1),
            (3, Mouse, 2, 2),
            (3, Mouse, 4, 1),
            (4, Pen, 0, 0),
        ] {
            for action in [0, 2, 1] {
                drawn.step(Input::Pointer(pointer(
                    action, 0, [0.; 2], tool, buttons, 1,
                )));
            }
            let steps = drawn.link.take_steps();
            assert_eq!(steps.len(), 3);
            for (step, phase) in steps.iter().zip([Phase::Down, Phase::Move, Phase::Up]) {
                let Input::Pointer(p) = step else { panic!() };
                assert_eq!(
                    (p.phase, p.kind, p.button, p.modifiers.shift),
                    (phase, kind, button, true)
                );
            }
        }
    }

    #[test]
    fn mouse_hover_coalesces_separately_from_contacts() {
        use exact_gpu_surface::{Input, Pointer};
        let drawn = Drawn::new(Arc::new(|| {}), Arc::new(|_, _| None));
        for action in [9, 7] {
            drawn.step(Input::Pointer(Pointer::new(
                phase(action),
                [action as f32, 0.],
            )));
        }
        assert_eq!(
            drawn.link.take_steps(),
            [Input::Pointer(Pointer::new(Phase::Hover, [7., 0.]))]
        );
        assert_eq!(phase(9), Phase::Hover);
        assert_eq!(phase(10), Phase::Leave);
        assert_eq!(phase(3), Phase::Cancel);
    }

    #[test]
    fn a_changed_argument_asks_for_one_frame_and_an_equal_one_for_none() {
        let drawn = Drawn::new(Arc::new(|| {}), Arc::new(|_, _| None));
        // Before the mount opens there is no frame to ask for, and the first one takes these.
        drawn.set_args(b"before");
        let asked = Arc::new(AtomicU32::new(0));
        let counter = asked.clone();
        drawn.draws_with(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(drawn.link.take_args().as_deref(), Some(&b"before"[..]));
        for args in [b"0.40", b"0.75", b"0.75"] {
            drawn.set_args(args);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert_eq!(drawn.link.take_args().as_deref(), Some(&b"0.75"[..]));
        assert_eq!(drawn.link.take_args(), None);
        for reading in [false, true, true, false] {
            drawn.set_reading(reading);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 4);
    }
    #[test]
    fn android_glyphs_preserve_the_pen_and_premultiplied_colour() {
        let mut glyphs = AndroidGlyphs(Arc::new(|font, cluster| {
            assert_eq!(
                (font.family, font.weight, font.italic, font.size),
                ("Term", 700, true, 26.0)
            );
            let Some(text) = cluster else {
                return Some(
                    [15.5f32, 24.0, 6.0]
                        .into_iter()
                        .flat_map(f32::to_le_bytes)
                        .collect(),
                );
            };
            let mut bytes: Vec<_> = [2i32, 1, -1, 17]
                .into_iter()
                .flat_map(i32::to_le_bytes)
                .collect();
            match text {
                "a\u{301}" => bytes.extend([0, 0, 0, 0, 91, 91, 91, 91]),
                "🙂" => bytes.extend([0, 0, 0, 0, 91, 77, 0, 99]),
                " " => return Some(vec![0; 16]),
                "bad" => bytes.push(1),
                _ => return None,
            }
            Some(bytes)
        }));
        let font = Font {
            family: "Term",
            weight: 700,
            italic: true,
            size: 26.0,
        };
        for reply in [None, Some(vec![0; 8]), Some(vec![0; 13])] {
            let mut lost = AndroidGlyphs(Arc::new(move |_, _| reply.clone()));
            assert_eq!(lost.metrics(&font), exact_gpu_surface::Boxes.metrics(&font));
        }
        assert_eq!(
            glyphs.metrics(&font),
            Metrics {
                advance: 15.5,
                ascent: 24.0,
                descent: 6.0
            }
        );
        let mark = glyphs.rasterize("a\u{301}", &font).unwrap();
        assert_eq!((mark.size, mark.left, mark.top), ([2, 1], -1, 17));
        assert_eq!(mark.pixels, Pixels::Alpha(vec![0, 91]));
        assert_eq!(
            glyphs.rasterize("🙂", &font).unwrap().pixels,
            Pixels::Color(vec![0, 0, 0, 0, 91, 77, 0, 99])
        );
        assert_eq!(glyphs.rasterize(" ", &font).unwrap().size, [0, 0]);
        assert_eq!(glyphs.rasterize("bad", &font), None);
        assert_eq!(glyphs.rasterize("\u{10ffff}", &font), None);
    }
}
