//! Compare the analysis visits with the admitted plan's body tables.

use exact_plan::{Plan, RegionKind};
use std::collections::HashSet;

macro_rules! body_kinds {
    ($($kind:ident => $name:literal: $table:ident [$($field:ident),*] $(where $filter:expr)?),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub(super) enum Kind { $($kind),+ }

        const NAMES: &[&str] = &[$($name),+];

        #[cfg(test)]
        const CODE_COLUMNS: &[(&str, &[&str])] = &[
            $((stringify!($table), &[$(stringify!($field)),*])),+
        ];

        fn expected(plan: &Plan) -> BodyCounts {
            BodyCounts([$({
                let fields: &[&str] = &[$(stringify!($field)),*];
                let rows = body_kinds!(@count plan.$table $(; $filter)?);
                rows * fields.len().max(1)
            }),+])
        }
    };
    (@count $rows:expr) => { $rows.len() };
    (@count $rows:expr; $filter:expr) => { $rows.iter().filter($filter).count() };
}

body_kinds! {
    Action => "actions": actions [body],
    Derive => "derives": derives [body],
    Binding => "render bindings": bindings [expr],
    Region => "render regions": regions [subject],
    // Non-loop keys contain a constant that no runner evaluates.
    Key => "render keys": regions [key] where |r| r.kind == RegionKind::Each,
    // These rows own expressions in args. Count the owner and args separately.
    Handler => "handlers": handlers [],
    Argument => "arguments": args [expr],
    Timer => "timer expressions": timers [gate, key],
    Delay => "timer delays": timer_delays [delay],
    Sequence => "sequence expressions": sequences [gate, key, tracks, bpm, from, count_in, clock, clock_out],
    SurfaceArgument => "surface arguments": surface_args [expr],
    RouteGuard => "route guards": route_guards [predicate],
    State => "state initializers": slots [init],
    Pages => "page expressions": resource_pages [query_key_expr, next_expr],
    Resource => "resources": resources [],
    // Read at each call, as if written there.
    Function => "function bodies": functions [body],
}

#[derive(Clone, Copy, Debug, Default)]
struct BodyCounts([usize; NAMES.len()]);

/// Body counts from the plan tables and from the analysis visits.
#[derive(Clone, Copy, Debug, Default)]
pub struct Coverage {
    expected: BodyCounts,
    visited: BodyCounts,
}

impl Coverage {
    /// Counts for each kind as (name, visited, expected).
    pub fn rows(&self) -> impl Iterator<Item = (&'static str, usize, usize)> {
        NAMES
            .iter()
            .copied()
            .zip(self.visited.0)
            .zip(self.expected.0)
            .map(|((name, visited), expected)| (name, visited, expected))
    }
}

#[derive(Default)]
pub(super) struct Visited {
    bodies: HashSet<(Kind, u64)>,
    counts: BodyCounts,
}

impl Visited {
    pub(super) fn record(&mut self, kind: Kind, id: u64) {
        if self.bodies.insert((kind, id)) {
            self.counts.0[kind as usize] += 1;
        }
    }

    pub(super) fn finish(self, plan: &Plan) -> Coverage {
        Coverage {
            expected: expected(plan),
            visited: self.counts,
        }
    }
}

#[cfg(test)]
#[path = "coverage_tests.rs"]
mod tests;
