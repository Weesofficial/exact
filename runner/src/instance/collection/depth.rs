//! How far past what shows a list's window keeps rows mounted.
use super::*;

/// How many viewports from what shows a mounted row may be before it
/// retires with any report, whatever its limit, and is never held for a
/// rebind: one past what the window keeps ([`keep_viewports`]). A row
/// leaving the window is farther than the window keeps, and at this bound
/// or nearer it is held for the next row the window needs, not destroyed.
pub(super) fn far_viewports(fill: CollectionFill) -> f64 {
    keep_viewports(fill) + 1.0
}

/// What a realization does with the mounted rows past its window.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Leaving {
    /// A limited report retires them in slices, an unlimited one all.
    Report,
    /// All retire, whatever the limit (the pins changed).
    Retire,
    /// Continuation sub-round: keep leaving rows within the report's existing
    /// retirement budget instead of reapplying the per-report retirement cap.
    Keep,
    /// The runner's own: all, but a deep window at rest keeps them.
    Own,
}

/// What a window that leans ([`CollectionFill::lean`]) keeps behind its
/// travel, in viewports.
pub(super) const LEAN_BEHIND: f64 = 0.5;

/// What a window keeps behind its travel, and on each side at rest, in
/// viewports.
pub(super) const KEEP_VIEWPORTS: f64 = 1.0;

/// What a deep window ([`CollectionFill::deep`]) keeps instead. A turn,
/// which on a trackpad is a stop and a flick the other way, leads the new
/// way by up to three viewports at once ([`travel_lead`]). With one kept,
/// the stop retired all but a viewport of the side it turns to, and the
/// flick then built two viewports of rows in its first frames: a wide
/// grid's rows are dozens of cards each, and the turn hitched (20 reports
/// over 16 ms in a 30-fling Mac drive, up to 27 ms). With two, a turn
/// builds at most one (none over 8 ms).
pub(super) const DEEP_KEEP_VIEWPORTS: f64 = 2.0;

/// Whether a realization keeps every row past the window within
/// [`far_viewports`]: a deep window's at rest, a retire-only report's
/// included, where retiring them tore down what its travel built ahead.
pub(super) fn keeps_at_rest(fill: CollectionFill) -> bool {
    fill.deep && fill.velocity == 0.0
}

pub(super) fn keep_viewports(fill: CollectionFill) -> f64 {
    if fill.deep {
        DEEP_KEEP_VIEWPORTS
    } else {
        KEEP_VIEWPORTS
    }
}
