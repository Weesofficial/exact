//! The date, zone and locale of a window's app (LLP 1271.004 D2).
use exact_core_plan::host_facts::HostFacts;
use exact_origin_state::time::{WallPoll, WallSample};
use std::time::Instant;

pub use exact_origin_state::time::{reads_wall_clock, WallTime};

/// What the system says now.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Milliseconds since the Unix epoch.
    pub epoch: f64,
    /// Minutes east of UTC.
    pub offset: f64,
    /// An IANA zone name.
    pub zone: String,
    pub locale: String,
    pub preferred_languages: Vec<String>,
    pub format_locale: String,
}

/// Asks the system.
pub type Read = fn() -> Result<Place, String>;

/// The session's clock against the system's.
pub struct Clock {
    read: Read,
    poll: WallPoll,
    locales: Locales,
}

type Locales = (String, String, Vec<String>);

fn sample(read: Read, origin: Instant) -> Result<(WallSample, Locales), String> {
    let place = read()?;
    let time = WallTime {
        epoch_at_zero: place.epoch - origin.elapsed().as_secs_f64() * 1000.,
        utc_offset: place.offset,
    };
    time.validate()
        .map_err(|_| "the system clock is out of range")?;
    let zone = place.zone;
    Ok((
        WallSample { time, zone },
        (place.locale, place.format_locale, place.preferred_languages),
    ))
}

impl Clock {
    pub fn start(read: Read) -> Result<Self, String> {
        let mut locales = Default::default();
        let poll = WallPoll::start(|origin| {
            let (now, found) = sample(read, origin)?;
            locales = found;
            Ok(now)
        })?;
        Ok(Self {
            read,
            poll,
            locales,
        })
    }

    /// The moment the session's clock reads zero.
    pub fn origin(&self) -> Instant {
        self.poll.origin
    }

    /// Read the system again when it `told` of a change, and otherwise at most
    /// once a second. True when something changed.
    pub fn changed(&mut self, told: bool) -> Result<bool, String> {
        let mut now = self.poll.origin.elapsed().as_secs_f64() * 1000.;
        if told {
            now = now.max(self.poll.deadline(None).unwrap_or(now));
        }
        let (read, locales) = (self.read, &mut self.locales);
        let mut moved = false;
        let turned = self.poll.changed(now, |origin| {
            let (now, found) = sample(read, origin)?;
            moved = *locales != found;
            *locales = found;
            Ok(now)
        })?;
        Ok(turned || moved)
    }

    pub fn apply(&self, facts: &mut HostFacts) {
        let now = &self.poll.sample;
        facts.epoch_at_zero = now.time.epoch_at_zero;
        facts.utc_offset = now.time.utc_offset;
        facts.time_zone.clone_from(&now.zone);
        facts.locale.clone_from(&self.locales.0);
        facts.resolved_locale.clone_from(&self.locales.0);
        facts.format_locale.clone_from(&self.locales.1);
        facts.preferred_languages.clone_from(&self.locales.2);
    }
}
