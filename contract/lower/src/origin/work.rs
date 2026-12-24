//! Count visits in the selected descriptor's preparation, lowering and encoding.

use super::Origin;
use crate::{entry::lower_origin, tags, CaptureSites, LoweredPlan};
use exact_plan::collection::{Admission, CollectionPlan};
use std::{fmt::Write, time::Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Work {
    pub declaration: u32,
    pub schema_fields: u32,
    pub bounded_sites: u32,
    pub argument_fields: u32,
    pub status_slots: u32,
    pub status_reads: u32,
    pub window: u32,
    pub sites: u32,
    pub encodes: u32,
}

// The row has a key and three fields. Control `i` writes with the `i % 3`th
// operation: an add of every field but the key, a put of the row, or a set of
// two fields written in an order other than the row's.
const ROW: u32 = 4;
const SET_NAMED: u32 = 2;

fn source(controls: u32) -> String {
    let mut source = String::from(
        "type Entry = {\n  id: string,\n  title: string,\n  body: string,\n  tag: string,\n}\ncollection entries: Entry key id origin:\n  order (id)\ncomponent App:\n",
    );
    for i in 0..controls {
        let write = match i % 3 {
            0 => format!("entries.add(Entry(title=\"{i}\", body=\"\", tag=\"\"))"),
            1 => format!("entries.put(Entry(id=\"{i}\", title=\"{i}\", body=\"\", tag=\"\"))"),
            _ => format!("entries.set(\"{i}\", tag=\"\", title=\"{i}\")"),
        };
        writeln!(source, "  action edit{i}\n    write result{i} = {write}").unwrap();
    }
    source += "  view\n    column\n";
    for i in 0..controls {
        writeln!(
            source,
            "      button \"Edit\" press=edit{i} disabled=pending(result{i})"
        )
        .unwrap();
    }
    source += "      list virtualized=true height=384 estimated-item-height=48\n        for row in entries\n          row height=48\n            text row.title\n";
    source
}

fn visits(controls: u32, passes: u32) -> Work {
    counted(controls, passes, false)
}

fn counted(controls: u32, passes: u32, rescan_seed: bool) -> Work {
    let file = contract_syntax::parse(&source(controls)).unwrap();
    let checked = contract_types::check(&file, tags::style).unwrap();
    contract_analyze::check(&checked).unwrap();
    let start = Instant::now();
    let mut work = Work::default();
    for _ in 0..passes {
        let mut origin = Origin::new(&file).unwrap().unwrap();
        origin.state.work = work;
        origin.state.rescan_seed = rescan_seed;
        let (LoweredPlan::Collection(plan, bytes), _) =
            lower_origin(&checked, None, CaptureSites::None, &mut origin).unwrap()
        else {
            panic!("the generated controls must select a collection plan");
        };
        assert_eq!(plan.declaration().sites.len(), controls as usize);
        assert_eq!(
            CollectionPlan::decode_extended(&bytes, Admission::Open).unwrap(),
            plan
        );
        work = origin.state.work;
    }
    println!(
        "controls={controls}, passes={passes}, {work:?}, {:?}",
        start.elapsed()
    );
    work
}

// An add visits each row field but the key, a put each row field, and a set
// each named argument and then each row field, once.
fn within_descriptor_bound(work: Work, controls: u32) -> bool {
    let count = |operation| (controls + 2 - operation) / 3;
    let (adds, puts, sets) = (count(0), count(1), count(2));
    work == Work {
        declaration: 1,
        schema_fields: ROW,
        bounded_sites: controls,
        argument_fields: adds * (ROW - 1) + puts * ROW + sets * (SET_NAMED + ROW),
        status_slots: 3 + 2 * controls,
        status_reads: controls,
        window: 1,
        sites: controls,
        encodes: 1,
    }
}

#[test]
fn selected_descriptor_visits_each_row_once() {
    for controls in [32, 256] {
        assert!(within_descriptor_bound(visits(controls, 1), controls));
    }
    let file = contract_syntax::parse("component Hello\n  view\n    text \"Hello\"\n").unwrap();
    let checked = contract_types::check(&file, tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    assert!(matches!(
        super::super::lower_with_collection_port(&checked, &analysis, None).unwrap(),
        LoweredPlan::Ordinary(_)
    ));
    assert!(Origin::new(&file).unwrap().is_none());
    println!("Hello has no selected declaration or descriptor pass");
}

#[test]
fn seeded_set_that_scans_its_arguments_for_each_row_field_exceeds_the_same_bound() {
    for controls in [32, 256] {
        let seeded = counted(controls, 1, true);
        assert!(!within_descriptor_bound(seeded, controls));
        // Only the set sites' argument visits grow: two named of four fields
        // cost 2 + 2 + 2 + 1 scans instead of the two-visit index.
        let sets = controls / 3;
        let honest = visits(controls, 1);
        assert_eq!(
            seeded,
            Work {
                argument_fields: honest.argument_fields + sets * (7 - SET_NAMED),
                ..honest
            }
        );
    }
}

#[test]
fn seeded_repeated_descriptor_pass_exceeds_the_same_bound() {
    for controls in [32, 256] {
        assert!(!within_descriptor_bound(visits(controls, 2), controls));
    }
}

#[path = "../../../tests/account_work.rs"]
mod account;

fn compile_account_work(source: &str, _: usize) -> (CollectionPlan, Vec<u8>) {
    let file = contract_syntax::parse(source).unwrap();
    let checked = contract_types::check(&file, tags::style).unwrap();
    contract_analyze::check(&checked).unwrap();
    let mut origin = Origin::new(&file).unwrap().unwrap();
    let (LoweredPlan::Collection(plan, envelope), _) =
        lower_origin(&checked, None, CaptureSites::None, &mut origin).unwrap()
    else {
        panic!("the generated collection must select a frame");
    };
    (plan, envelope)
}

fn admitted(controls: u32) -> CollectionPlan {
    let file = contract_syntax::parse(&source(controls)).unwrap();
    let checked = contract_types::check(&file, tags::style).unwrap();
    contract_analyze::check(&checked).unwrap();
    let mut origin = Origin::new(&file).unwrap().unwrap();
    let (LoweredPlan::Collection(_, bytes), _) =
        lower_origin(&checked, None, CaptureSites::None, &mut origin).unwrap()
    else {
        panic!("the generated controls must select a collection plan");
    };
    CollectionPlan::decode_extended(&bytes, Admission::Open).unwrap()
}

// Admission's pass over the arguments visits each write site in three passes
// (the arguments, then the sets, then the rows), whatever the arguments are.
fn within_admission_bound(visits: u32, controls: u32) -> bool {
    visits <= 3 * controls
}

#[test]
fn admission_visits_each_write_site_a_bounded_number_of_times() {
    for controls in [32, 64, 256] {
        let plan = admitted(controls);
        let visits = plan.argument_site_visits();
        println!("controls={controls}, admission site visits={visits}");
        assert!(
            within_admission_bound(visits, controls),
            "{visits} site visits for {controls} sites"
        );
    }
}

// The filter admission once ran: for each distinct argument, every site was
// compared to find the sets that read it.
fn seeded_filter_visits(plan: &CollectionPlan) -> u32 {
    let sites = &plan.declaration().sites;
    let mut seen = std::collections::HashSet::new();
    let mut visits = sites.len() as u32;
    for site in sites {
        if seen.insert(site.argument.offset) {
            visits += sites.len() as u32;
        }
    }
    visits
}

#[test]
fn seeded_admission_that_filters_the_sites_per_argument_exceeds_the_same_bound() {
    for controls in [32, 64, 256] {
        let visits = seeded_filter_visits(&admitted(controls));
        assert!(
            !within_admission_bound(visits, controls),
            "{visits} seeded site visits for {controls} sites"
        );
    }
}

#[test]
fn arithmetic_in_a_collection_round_trips_through_its_reader() {
    let app = source(1)
        .replace(
            "component App:",
            "fn score(x: number, y: number) -> number = x * 31 + y * 17 - x % 7\ncomponent App:",
        )
        .replace(
            "text row.title",
            "text `${score(1, 2)} ${score(2, 3)} ${score(3, 4)}`",
        );
    let file = contract_syntax::parse(&app).unwrap();
    let checked = contract_types::check(&file, tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let LoweredPlan::Collection(plan, bytes) =
        crate::lower_with_collection_port(&checked, &analysis, None).unwrap()
    else {
        panic!("expected a collection");
    };
    assert_eq!(
        CollectionPlan::decode_extended(&bytes, Admission::Open).unwrap(),
        plan
    );
}
