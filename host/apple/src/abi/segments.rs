//! `exact_segments` (LLP 1078 D4): the posture and the viewport segments a
//! fold makes, told to the host as one call.

use super::{not_booted, Bridge};
use exact_runner::DataSource;

impl<D: DataSource> Bridge<D> {
    /// The posture and the viewport segments changed (LLP 1078 D4).
    pub fn segments(&mut self, posture: u32, cols: u32, rows: u32, count: u32) -> u32 {
        let rects = segment_rects(&self.input, count);
        if self.host.is_none() {
            let (Ok(c), Ok(r)) = (u8::try_from(cols), u8::try_from(rows)) else {
                return self.refuse("segments: grid is too large");
            };
            let env = exact_kernel::Env::default().with_segments(c, r, rects);
            if !env.segments_consistent() || !env.is_finite() {
                return self.refuse("segments: invalid grid");
            }
            let fold = exact_runner::Fold {
                posture: exact_runner::Posture::from_bits(posture),
                cols,
                rows,
            };
            self.launch_layout.geometry.fold = Some((fold, env.segments));
            return self.emit(r#"{"ops":[],"unchanged":true}"#.into());
        }
        let out = self
            .host
            .as_mut()
            .map_or_else(not_booted, |h| h.set_segments(posture, cols, rows, rects));
        self.emit(out)
    }
}

/// `exact_segments`'s rects: `count × 4` little-endian `f32`s, `x y w h`
/// each, in the input buffer (none when `count` is 0 or the buffer is short).
pub fn segment_rects(input: &[u8], count: u32) -> Vec<exact_kernel::Rect> {
    let bytes = (count as usize).saturating_mul(16);
    if bytes == 0 || input.len() < bytes {
        return Vec::new();
    }
    input[..bytes]
        .as_chunks::<16>()
        .0
        .iter()
        .map(|r| {
            let f = |i: usize| f32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]);
            exact_kernel::Rect::new(f(0), f(4), f(8), f(12))
        })
        .collect()
}
