//! The timers, module events, sequences and routes of a plan.
use super::*;

pub(super) fn inspect<const SELECT: u32>(
    p: &Plan,
    links: Links,
    record: &mut impl FnMut(&str, usize),
) {
    if SELECT & TIMERS == 0 || links.property_mask & TIMERS == 0 {
        record("timers.unlinked", p.timers.len());
    }
    for timer in &p.timers {
        let key = match (timer.frame, timer.change) {
            (true, _) => "completion.timers.frame",
            (_, true) => "completion.timers.change",
            _ => "completion.timers.interval_ms",
        };
        record(key, 1);
    }
    record("completion.module_events", p.module_events.len());
    if !theme::contextual(links) {
        let ended = p.sequences.iter().filter(|r| r.ended.is_some()).count();
        record("completion.sequences.ended", ended);
    }
    if let Some(router) = p.router {
        record("routes.unlinked", usize::from(links.routes.is_none()));
        let writes = p.writes.iter().filter(|r| r.slot == router).count();
        record("routes.navigation-effect", writes);
    }
    for r in &p.routes {
        let pattern = p.str(r.pattern);
        record("routes.pattern.root", usize::from(pattern == "/"));
        for seg in pattern.split('/').filter(|s| !s.is_empty()) {
            let key = match seg.starts_with(':') {
                true => "routes.pattern.parameter",
                false => "routes.pattern.literal",
            };
            record(key, 1);
        }
    }
}
