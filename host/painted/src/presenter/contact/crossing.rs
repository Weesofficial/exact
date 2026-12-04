use std::ops::Sub;

/// A tie is vertical for scroll arbitration and meets neither strict candidate axis.
#[derive(Clone, Copy)]
pub(in crate::presenter) struct Crossing {
    pub sideways: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub tie: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    pub signs: (i8, i8),
    vertical: bool,
}

impl Crossing {
    /// The first sample strictly past slop, with any history preceding the current sample.
    pub(in crate::presenter) fn of<T>(
        origin: (T, T),
        samples: &[(T, T)],
        slop: f64,
    ) -> Option<(usize, Self)>
    where
        T: Copy + Into<f64> + Sub<Output = T>,
    {
        debug_assert!(slop.is_finite() && slop >= 0. && !samples.is_empty());
        let sign = |d: f64| i8::from(d > 0.) - i8::from(d < 0.);
        for (index, &(x, y)) in samples.iter().enumerate() {
            // Subtract in the caller's coordinate precision before comparing with slop.
            let (dx, dy) = ((x - origin.0).into(), (y - origin.1).into());
            let (ax, ay) = (dx.abs(), dy.abs());
            if ax > slop || ay > slop {
                let crossing = Self {
                    sideways: ax > ay,
                    tie: ax == ay,
                    signs: (sign(dx), sign(dy)),
                    vertical: ay > ax,
                };
                return Some((index, crossing));
            }
        }
        None
    }

    pub(in crate::presenter) fn vertical(self) -> bool {
        self.vertical
    }
}
