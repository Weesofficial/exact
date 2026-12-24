//! The locale is available to initializers even without a host resource (LLP 1060 §2).
use exact_core_data::host_facts::HostFacts;
use exact_core_plan::{Admitted, Session, StyleColumn};
use exact_plan::Plan;

fn catalog() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../semantics/corpus/localized/texts.contract")
}

fn place(locale: &str) -> HostFacts {
    HostFacts {
        locale: locale.into(),
        resolved_locale: locale.into(),
        ..HostFacts::default()
    }
}

fn text(session: &Session<false>, name: &str) -> exact_core::scene_delta::Text {
    let id = session.target(name).unwrap();
    session.reader().get(id).unwrap().text
}

#[test]
fn t_uses_the_launch_place_and_tracks_changes_to_the_resolved_table() {
    let p = Plan::decode(&contract::compile_path(&catalog()).unwrap().encode()).unwrap();
    let links = exact_core_link::dynamic(StyleColumn::Web);
    let admitted = Admitted::<false, { u32::MAX }>::new(p, links).unwrap();
    let base = admitted.boot(1, Default::default(), "/", 0.).unwrap();
    assert_eq!(text(&base, "first"), "No placeholders");
    assert_eq!(text(&base, "greeting"), "Hello, Ada!");

    let mut launch = place("de");
    launch.preferred_languages = vec!["de".into(), "fr-CA".into()];
    let mut session = admitted
        .boot_with_facts(2, Default::default(), "/", 0., Some(launch))
        .unwrap();
    assert_eq!(text(&session, "first"), "Sans paramètres");
    assert_eq!(text(&session, "greeting"), "Bonjour, Ada !");
    assert_eq!(text(&session, "count"), "3 items, 3 again; done=false");
    let epoch = session.reader().epoch();
    assert!(!session.update_host_facts(place("fr-FR")).unwrap());
    assert_eq!(session.reader().epoch(), epoch);
    assert!(session.update_host_facts(place("de")).unwrap());
    assert_eq!(text(&session, "greeting"), "Hello, Ada!");
    assert_eq!(text(&session, "first"), "Sans paramètres");
}

#[test]
fn the_clock_reports_the_same_table_as_t() {
    let plan = contract::compile_path_source(
        &catalog(),
        r#"component App:
  resource wall = exactTime()
  view:
    text `${wall.locale} (${wall.resolvedLocale}) ${t("plain")}`
"#,
    )
    .unwrap();
    let mut session = exact_core_link::boot_at_with_facts(
        plan,
        1,
        Default::default(),
        "/",
        0.,
        StyleColumn::Web,
        Some(place("fr-CA")),
    )
    .unwrap();
    assert_eq!(
        session.reader().node_at(0).unwrap().text,
        "fr-CA (fr) Sans paramètres"
    );
    let mut next = place("fr-CA");
    next.preferred_languages = vec!["es".into(), "fr-FR".into()];
    let epoch = session.reader().epoch();
    assert!(!session.update_host_facts(next).unwrap());
    assert_eq!(session.reader().epoch(), epoch);
    assert_eq!(
        session.host_facts().unwrap().preferred_languages,
        ["es", "fr-FR"]
    );
    let limit = session.limits().outcome_records;
    session.limits().outcome_records = session.core().outcomes().len();
    assert!(session.update_host_facts(place("de")).is_err());
    session.limits().outcome_records = limit;
    assert_eq!(session.host_facts().unwrap().locale, "fr-CA");
    assert_eq!(
        session.reader().node_at(0).unwrap().text,
        "fr-CA (fr) Sans paramètres"
    );

    assert!(session.update_host_facts(place("de")).unwrap());
    assert_eq!(
        session.reader().node_at(0).unwrap().text,
        "de (en) No placeholders"
    );
}
