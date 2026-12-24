//! The date, zone, locale and window size that an app reads (LLP 1271.004 D2).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{place::Place, tree::Watch, Display, Input};
use exact_windows_app::Standard;
use std::cell::RefCell;
use support::*;

const PAGE: &str = r##"type Clock = {
  epochAtZero: number,
  utcOffset: number,
  timeZone: string,
  locale: string,
}
type Size = {
  width: number,
  prefersReducedMotion: bool,
}
component App:
  resource clock = exactTime() as shape Clock
  resource size = exactViewport() as shape Size
  view:
    text `${floor(clock.epochAtZero / 86400000)} ${clock.utcOffset} ${clock.timeZone} ${clock.locale} ${size.width} ${size.prefersReducedMotion ? "still" : "moving"}`
"##;
const DAY: f64 = 86_400_000.;

std::thread_local! {
    static SYSTEM: RefCell<Option<Place>> = const { RefCell::new(None) };
}

fn set(place: Place) {
    SYSTEM.set(Some(place));
}

fn said(watch: &Watch) -> String {
    watch.tree().items[0].name.clone()
}

fn place(day: f64, offset: f64, zone: &str) -> Place {
    Place {
        epoch: (day + 0.5) * DAY,
        offset,
        zone: zone.into(),
        locale: "ja-JP".into(),
        preferred_languages: Vec::new(),
        format_locale: "ja-JP".into(),
    }
}

fn read(display: &mut Display<Standard>) -> Watch {
    let watch = display.targets().watch();
    send(display, Input::Expose);
    watch
}

#[test]
fn seeded_an_app_reads_the_date_and_follows_a_change() {
    set(place(20_000., 540., "Asia/Tokyo"));
    let system = || SYSTEM.with_borrow(|now| now.clone().ok_or_else(String::new));
    let mut display = placed(PAGE, system);
    let watch = read(&mut display);
    assert_eq!(said(&watch), "20000 540 Asia/Tokyo ja-JP 400 moving");

    set(place(20_001., 330., "Asia/Kolkata"));
    // Without a message, the system is asked at most once a second.
    display.host.follow_place(false).unwrap();
    send(&mut display, Input::Expose);
    assert_eq!(said(&watch), "20000 540 Asia/Tokyo ja-JP 400 moving");
    display.host.follow_place(true).unwrap();
    send(&mut display, Input::Expose);
    assert_eq!(said(&watch), "20001 330 Asia/Kolkata ja-JP 400 moving");

    send(&mut display, Input::Size(500, 400));
    show(&mut display);
    assert_eq!(said(&watch), "20001 330 Asia/Kolkata ja-JP 500 moving");
}

#[test]
fn a_change_to_the_second_language_reaches_the_clock() {
    use exact_windows::place::Clock;
    let mut device = place(20_000., 540., "Asia/Tokyo");
    device.preferred_languages = vec!["ja-JP".into(), "fr-CA".into()];
    set(device.clone());
    let mut clock = Clock::start(|| SYSTEM.with_borrow(|p| Ok(p.clone().unwrap()))).unwrap();
    let mut facts = Default::default();
    clock.apply(&mut facts);
    assert_eq!(facts.preferred_languages, ["ja-JP", "fr-CA"]);
    device.preferred_languages[1] = "de-AT".into();
    set(device);
    assert!(clock.changed(true).unwrap());
    clock.apply(&mut facts);
    assert_eq!(facts.preferred_languages, ["ja-JP", "de-AT"]);
    assert_eq!(facts.locale, "ja-JP");
}
