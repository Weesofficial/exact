//! The date as a host fact: the Unix time at which the runner's clock read
//! zero, and the viewer's offset from UTC. `performanceNow()` stays elapsed time; the
//! date now is `epochAtZero + performanceNow()`. Beside it, where the viewer is: their
//! locale and IANA time zone, so a source formats a date the way the device
//! would (`new Intl.DateTimeFormat(time.locale, { timeZone: time.timeZone })`)
//! without reading either from ambient state. `formatLocale` is the regional
//! format where the platform keeps one apart from the language (macOS and
//! iOS's Region, POSIX `LC_TIME`): what the device's own formatters use.
//! @ref LLP 1027.000.000 (Draft; the Bluesky client is its consumer)

use exact_plan::Value;

/// Reserved resource source, answered before the app data seam.
pub const SOURCE: &str = "exactTime";
/// Fields an app may declare, filled by name.
pub const FIELDS: &[&str] = &[
    "epochAtZero",
    "utcOffset",
    "locale",
    "formatLocale",
    "resolvedLocale",
    "timeZone",
    "seed",
];

/// The launch seed is a whole number below this, 2^32, on every host
/// (LLP 1116.005 D5), so `%` and `>>> 0` take all of it. A source mixes a
/// round into it in 32-bit steps (`Math.imul`, `>>> 0`), as
/// docs/recipes/random-and-shuffle.md shows: a multiply by a large constant
/// still passes 2^53.
pub const SEED_LIMIT: f64 = 4_294_967_296.0;

/// The drive's seed as given (default 1), refused unless it is a whole
/// number below 2^32, the range every host draws (LLP 1116.005 D5).
pub fn agent_seed(value: Option<String>) -> Result<f64, String> {
    let Some(value) = value else { return Ok(1.0) };
    value.parse::<u32>().map(f64::from).map_err(|_| {
        format!(
            "EXACT_AGENT_SEED: a whole number from 0 through 2^32 - 1 (4294967295), not {value:?}"
        )
    })
}

/// POSIX message and date locales as BCP 47 (LLP 1101.003 D6).
/// Each category takes the first non-empty of `LC_ALL`, its variable, and
/// `LANG`. An absent date locale leaves `formatLocale` following `locale`.
pub fn posix_locales(env: impl Fn(&str) -> Option<String>) -> (String, String) {
    let category = |name| {
        ["LC_ALL", name, "LANG"]
            .into_iter()
            .find_map(|key| env(key).filter(|s| !s.is_empty()))
            .map(|value| posix_locale(&value))
    };
    (
        category("LC_MESSAGES").unwrap_or_else(|| "en-US".into()),
        category("LC_TIME").unwrap_or_default(),
    )
}

fn posix_locale(value: &str) -> String {
    let (head, modifier) = value.split_once('@').unwrap_or((value, ""));
    let tag = head.split('.').next().unwrap_or("");
    if tag.is_empty() || matches!(tag, "C" | "POSIX") {
        return "en-US".into();
    }
    let mut parts = tag.split(['_', '-']);
    let language = parts.next().unwrap_or("").to_ascii_lowercase();
    let region = parts.next().map(|part| {
        if part.len() == 2 {
            part.to_ascii_uppercase()
        } else {
            part.to_string()
        }
    });
    // A glibc script modifier is a BCP 47 script subtag (`sr_RS@latin` is `sr-Latn-RS`).
    let script = match modifier {
        "latin" => Some("Latn"),
        "cyrillic" => Some("Cyrl"),
        _ => None,
    };
    [Some(language), script.map(str::to_string), region]
        .into_iter()
        .flatten()
        .chain(parts.map(str::to_string))
        .collect::<Vec<_>>()
        .join("-")
}

/// What the host said about the date. Zero until it says: the bake, and a
/// host that has not supplied it, answer an unknown date as `0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WallTime {
    /// Unix milliseconds at which `performanceNow()` read zero.
    pub epoch_at_zero: f64,
    /// Minutes east of UTC in the viewer's zone (UTC+2 is `120`).
    pub utc_offset: f64,
}

std::thread_local! {
    static LAUNCH: std::cell::RefCell<Launch> = const { std::cell::RefCell::new(Launch::NONE) };
}

/// What a host knows at launch, before the boot: the date and where the
/// viewer is (locale, zone, seed). A runner booted under it ([`launching_with`])
/// reads both from its first settle, as `set_time` and `set_place` would
/// set them after.
#[derive(Debug, Clone, Default)]
pub struct Launch {
    /// A web client's keyboard notation. Server renders leave it unknown.
    pub keyboard: crate::page::Keyboard,
    /// Launch-only `prefer platform`: overrides `exactPage().platform` and
    /// `formatShortcut()`'s keyboard notation without changing host chrome.
    pub platform: Option<crate::page::Platform>,
    /// The host's viewport preferences, read before the first settlement (LLP 1039 D10).
    pub preferences: Option<crate::Preferences>,
    /// The date (`set_time`'s fact).
    pub time: Option<WallTime>,
    /// Where the viewer is (`set_place`'s fact, its seed included).
    pub place: Option<Place>,
    /// Where a live clock reads as the boot starts. A fresh runner's clock
    /// starts there, not at zero, so what its boot arms (`after(ms)`) is
    /// due `ms` from now however long the host ran before it (the timers
    /// RFC, D1). `None`: a seek clock's boot, at zero.
    pub clock: Option<f64>,
    /// A cold share's tokens and what each has so far (LLP 1133.024 D3), set
    /// with the boot's other facts so the first frame is the share's route.
    pub shared: Vec<(String, crate::share_in::SharedFiles)>,
    /// Launch tokens minted for acknowledged cold shares (LLP 1133.024 D3),
    /// allowing `_exact_share` on the launch location to pass router sanitization.
    pub share_id_tokens: Vec<String>,
    /// Bound acknowledged share identifiers `(token, canonical_uuid)` ready at launch.
    pub share_ids: Vec<(String, String)>,
    /// The claims that cold share drew from, so a later share this launch
    /// draws its tokens and file names past them.
    pub claims: Option<crate::share_in::Claims>,
    /// The window's name, which the page's `name` reads as `window.name`:
    /// `main` when none is told, the first window on every host (LLP
    /// 1030.004 D2).
    pub window_name: Option<String>,
    /// The router launches rooted: the launch location's screen alone, as a
    /// window opened at a route shows it (LLP 1030.004 D2).
    pub rooted: bool,
    /// The launch location arrived from outside the app (universal link,
    /// custom scheme, push tap, shortcut, CLI argument, or non-root web URL;
    /// LLP 1038 D8), so the route table's `external=` policy governs it.
    pub external_launch: bool,
    /// The platform's layout direction, on a host where it is fixed for the
    /// process and governs a direction the author left unsaid (AppKit's
    /// `NSApp.userInterfaceLayoutDirection` on the Mac): the document's
    /// direction in place of the strings table's. `None`: the table's.
    pub direction: Option<exact_kernel::Direction>,
    /// Text whose direction is unsaid takes each paragraph's base direction
    /// from its first strong character, as the platform's own text does
    /// (LLP 1060.000 D3; the Mac). Told on its own, not implied by
    /// `direction`.
    pub natural_text: bool,
    /// Launch-time driver faults spec (LLP 1103) supplied by a host without
    /// process environment variables (web wasm) or by tests.
    pub faults: Option<String>,
    /// The host's module target at boot (`web`, `ios`, `macos`, `android`, etc.).
    /// `None` uses the runner's build target until `set_module_target`.
    pub module_target: Option<&'static str>,
    /// What `exactPage()` says at the first settlement, given the plan the
    /// boot runs, where the host knows it at launch: a resource whose
    /// arguments read a fact is asked with the device's answer, not the
    /// default's. Only facts whose change has no effect beyond their readers;
    /// `hidden`, `frozen` and `background` are the default's here and told
    /// with `set_page`, which applies them. `None`: the default.
    pub page: Option<PageFacts>,
}

/// [`Launch::page`]: the page facts for the plan a boot runs.
#[derive(Clone)]
pub struct PageFacts(std::sync::Arc<dyn Fn(&exact_plan::Plan) -> crate::Page + Send + Sync>);

impl PageFacts {
    /// The facts `facts` gives for each plan.
    pub fn new(facts: impl Fn(&exact_plan::Plan) -> crate::Page + Send + Sync + 'static) -> Self {
        Self(std::sync::Arc::new(facts))
    }

    /// The facts for `plan`.
    pub fn facts(&self, plan: &exact_plan::Plan) -> crate::Page {
        (self.0)(plan)
    }
}

impl std::fmt::Debug for PageFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PageFacts")
    }
}

impl Launch {
    /// Nothing known: the boot reads the defaults.
    pub const NONE: Launch = Launch {
        keyboard: crate::page::Keyboard::Unknown,
        platform: None,
        preferences: None,
        time: None,
        place: None,
        clock: None,
        shared: Vec::new(),
        share_id_tokens: Vec::new(),
        share_ids: Vec::new(),
        claims: None,
        window_name: None,
        rooted: false,
        external_launch: false,
        direction: None,
        natural_text: false,
        faults: None,
        module_target: None,
        page: None,
    };
}

/// Boot under `time`, the date the host knows at launch: a runner booted
/// inside reads it from its first settle, so a resource whose arguments
/// read the time (the zone's offset in a kept answer's identity) is asked
/// with the real one, not with zero until the host's first `set_time`.
/// `None`, or a fact that does not validate, boots on zero as before.
pub fn launching<T>(time: Option<WallTime>, boot: impl FnOnce() -> T) -> T {
    launching_with(
        Launch {
            time,
            ..Launch::NONE
        },
        boot,
    )
}

/// Boot under what the host knows at launch ([`Launch`]): a fact that does
/// not validate is left out, and the boot reads the default for it.
pub fn launching_with<T>(launch: Launch, boot: impl FnOnce() -> T) -> T {
    /// Puts the outer launch back however `boot` leaves, an unwind too.
    struct Restore(Option<Launch>);
    impl Drop for Restore {
        fn drop(&mut self) {
            if let Some(outer) = self.0.take() {
                LAUNCH.with(|l| *l.borrow_mut() = outer);
            }
        }
    }
    let launch = Launch {
        keyboard: launch.keyboard,
        platform: launch.platform,
        preferences: launch.preferences,
        time: launch.time.filter(|t| t.validate().is_ok()),
        place: launch.place.filter(|p| p.validate().is_ok()),
        clock: launch
            .clock
            .filter(|t| (0.0..=crate::MAX_CLOCK_MS).contains(t)),
        shared: launch.shared,
        share_id_tokens: launch.share_id_tokens,
        share_ids: launch.share_ids,
        claims: launch.claims,
        window_name: launch.window_name,
        rooted: launch.rooted,
        external_launch: launch.external_launch,
        direction: launch.direction,
        natural_text: launch.natural_text,
        faults: launch.faults,
        module_target: launch.module_target,
        page: launch.page,
    };
    let _restore = Restore(Some(LAUNCH.with(|l| l.replace(launch))));
    boot()
}

/// `boot` under the launch being booted under, without its date: a boot
/// whose clock is not the host's (a rendered page's checkpoint keeps its
/// renderer's), told its date after.
pub fn without_launch_time<T>(boot: impl FnOnce() -> T) -> T {
    launching_with(
        Launch {
            platform: launch_platform(),
            place: launch_place(),
            ..Launch::NONE
        },
        boot,
    )
}

/// The date a boot under [`launching`] reads first.
pub(crate) fn launch_time() -> WallTime {
    LAUNCH.with(|l| l.borrow().time).unwrap_or_default()
}

/// Where a fresh runner's clock starts: the live clock's reading a boot under
/// [`launching_with`] was told, else zero.
pub(crate) fn launch_clock() -> f64 {
    LAUNCH.with(|l| l.borrow().clock).unwrap_or(0.0)
}

/// The page facts a boot of `plan` under [`launching_with`] was told.
pub(crate) fn launch_page(plan: &exact_plan::Plan) -> crate::Page {
    let told = LAUNCH
        .with(|l| l.borrow().page.clone())
        .map(|page| page.facts(plan));
    told.map_or_else(Default::default, |told| crate::Page {
        hidden: false,
        frozen: false,
        background: None,
        ..told
    })
}

pub(crate) fn launch_preferences() -> Option<crate::Preferences> {
    LAUNCH.with(|l| l.borrow().preferences)
}

/// A cold share's tokens, when a boot under [`launching_with`] was told.
pub(crate) fn launch_shared() -> Vec<(String, crate::share_in::SharedFiles)> {
    LAUNCH.with(|l| l.borrow().shared.clone())
}

/// Launch tokens minted for cold acknowledged shares, when told under [`launching_with`].
pub(crate) fn launch_share_id_tokens() -> Vec<String> {
    LAUNCH.with(|l| l.borrow().share_id_tokens.clone())
}

/// Bound acknowledged share ids ready at launch, when told under [`launching_with`].
pub(crate) fn launch_share_ids() -> Vec<(String, String)> {
    LAUNCH.with(|l| l.borrow().share_ids.clone())
}

/// The claims a cold share drew from, when a boot under [`launching_with`] was told.
pub(crate) fn launch_claims() -> Option<crate::share_in::Claims> {
    LAUNCH.with(|l| l.borrow().claims.clone())
}

/// The window's name a boot under [`launching_with`] was told, else `main`.
pub(crate) fn launch_window_name() -> String {
    LAUNCH
        .with(|l| l.borrow().window_name.clone())
        .unwrap_or_else(|| "main".into())
}

/// Whether a boot under [`launching_with`] launches its router rooted.
pub(crate) fn launch_rooted() -> bool {
    LAUNCH.with(|l| l.borrow().rooted)
}

/// Whether a boot under [`launching_with`] arrived from an external entry.
pub(crate) fn launch_external() -> bool {
    LAUNCH.with(|l| l.borrow().external_launch)
}

/// The platform's layout direction, when a boot under [`launching_with`] was told.
pub(crate) fn launch_direction() -> Option<exact_kernel::Direction> {
    LAUNCH.with(|l| l.borrow().direction)
}

/// Whether a boot under [`launching_with`] was told its unsaid text is natural.
pub(crate) fn launch_natural_text() -> bool {
    LAUNCH.with(|l| l.borrow().natural_text)
}

pub(crate) fn launch_keyboard() -> crate::page::Keyboard {
    LAUNCH.with(|l| l.borrow().keyboard)
}

pub(crate) fn launch_platform() -> Option<crate::page::Platform> {
    LAUNCH.with(|l| l.borrow().platform)
}

pub(crate) fn launch_faults() -> Option<String> {
    LAUNCH.with(|l| l.borrow().faults.clone())
}

pub(crate) fn launch_module_target() -> Option<String> {
    LAUNCH.with(|l| l.borrow().module_target.map(str::to_owned))
}

/// Where the viewer is, when a boot under [`launching_with`] was told.
pub(crate) fn launch_place() -> Option<Place> {
    LAUNCH.with(|l| l.borrow().place.clone())
}

impl WallTime {
    /// Refuse a non-finite or implausible fact before changing any state.
    pub fn validate(self) -> Result<(), crate::RunnerError> {
        if self.epoch_at_zero.is_finite()
            && self.epoch_at_zero >= 0.0
            && self.utc_offset.is_finite()
            && self.utc_offset.abs() <= 18.0 * 60.0
        {
            Ok(())
        } else {
            Err(crate::RunnerError::InvalidTime)
        }
    }

    /// Fill a declared field; unknown names are refused.
    pub fn field(self, name: &str) -> Option<Value> {
        match name {
            "epochAtZero" => Some(Value::Number(self.epoch_at_zero)),
            "utcOffset" => Some(Value::Number(self.utc_offset)),
            _ => None,
        }
    }
}

/// Where the viewer is: a BCP 47 locale (`en-GB`) and an IANA zone
/// (`Europe/London`). Usable by `Intl` before the host reports: `en-US`/`UTC`.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    /// BCP 47, the device's first preferred language.
    pub locale: String,
    /// IANA, the device's current zone.
    pub time_zone: String,
    /// A whole number below 2^32 ([`SEED_LIMIT`]) from the platform's
    /// secure random source, drawn once per launch: the explicit entropy a
    /// source mixes with the date and a counter for ids (LLP 1027.000's
    /// seed, supplied). Zero until the host says.
    pub seed: f64,
    /// BCP 47, the regional format the platform's own date and number
    /// formatters use (macOS and iOS's `Locale.current` with the hour cycle
    /// the user forces as `-u-hc-`, Electron's `app.getSystemLocale()`,
    /// Java's `Locale.Category.FORMAT`). Empty where the host keeps none
    /// apart from `locale`, which `formatLocale` answers then.
    pub format_locale: String,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            locale: "en-US".into(),
            time_zone: "UTC".into(),
            seed: 0.0,
            format_locale: String::new(),
        }
    }
}

impl Place {
    /// The place a host tells before a boot, as `set_place`'s input:
    /// `locale NUL timeZone NUL seed`, the seed required, then optionally
    /// `NUL formatLocale`; `None` unless it validates.
    pub fn launched(text: &str) -> Option<Place> {
        let mut fields = text.split('\0');
        let (locale, time_zone) = (fields.next()?, fields.next()?);
        let seed = exact_num::parse_f64(fields.next()?).ok()?;
        let place = Place {
            locale: locale.into(),
            time_zone: time_zone.into(),
            seed,
            format_locale: fields.next().unwrap_or("").into(),
        };
        place.validate().is_ok().then_some(place)
    }

    /// Refuse what no host would report: a fact that is empty, long, or has
    /// characters neither form uses. The engine's `Intl` judges the rest.
    pub fn validate(&self) -> Result<(), crate::RunnerError> {
        let fine = |s: &str, extra: &[char]| {
            !s.is_empty()
                && s.len() <= 64
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || extra.contains(&c))
        };
        if fine(&self.locale, &[])
            && (self.format_locale.is_empty() || fine(&self.format_locale, &[]))
            && fine(&self.time_zone, &['/', '_', '+'])
            && self.seed.is_finite()
            && self.seed >= 0.0
            && self.seed.fract() == 0.0
            && self.seed < SEED_LIMIT
        {
            Ok(())
        } else {
            Err(crate::RunnerError::InvalidPlace)
        }
    }

    /// Fill a declared field; the date's fields are [`WallTime`]'s.
    pub fn field(&self, name: &str) -> Option<Value> {
        match name {
            "locale" => Some(Value::str(&self.locale)),
            "formatLocale" => Some(Value::str(if self.format_locale.is_empty() {
                &self.locale
            } else {
                &self.format_locale
            })),
            "timeZone" => Some(Value::str(&self.time_zone)),
            "seed" => Some(Value::Number(self.seed)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_locales_drop_codesets_and_modifiers() {
        for (value, expected) in [
            ("sr_RS@latin", "sr-Latn-RS"),
            ("sr_RS.UTF-8@cyrillic", "sr-Cyrl-RS"),
            ("ca_ES@valencia", "ca-ES"),
            ("de_DE.UTF-8@euro", "de-DE"),
            ("de-DE", "de-DE"),
            ("zh-Hant-TW", "zh-Hant-TW"),
            ("en-US-u-hc-h23", "en-US-u-hc-h23"),
            ("C@calendar=gregorian", "en-US"),
            ("POSIX", "en-US"),
        ] {
            assert_eq!(posix_locale(value), expected);
        }
    }

    #[test]
    fn locale_environment_precedence_and_posix_normalization() {
        for (all, messages, lang, expected) in [
            ("fr_CA.UTF-8", "de_DE.UTF-8", "en_US.UTF-8", "fr-CA"),
            ("", "de_DE.UTF-8", "en_US.UTF-8", "de-DE"),
            ("", "", "en_US.UTF-8", "en-US"),
            ("C.UTF-8", "fr_FR", "en_US", "en-US"),
            ("POSIX", "", "", "en-US"),
            ("", "", "sr_RS.UTF-8@latin", "sr-Latn-RS"),
            ("", "", "", "en-US"),
        ] {
            assert_eq!(
                posix_locales(|key| Some(
                    match key {
                        "LC_ALL" => all,
                        "LC_MESSAGES" => messages,
                        "LC_TIME" => "",
                        "LANG" => lang,
                        _ => unreachable!(),
                    }
                    .into()
                ))
                .0,
                expected
            );
        }
    }
}
