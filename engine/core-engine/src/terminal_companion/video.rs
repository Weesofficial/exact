use super::{facts::Columns, *};

/// What the app asks of the player of a `video`.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoFacts {
    pub source: String,
    pub paused: bool,
    pub repeats: bool,
    /// From 0 to 1, and 0 for a muted one.
    pub volume: f64,
    /// `currentTime` in seconds.
    pub time: Option<f64>,
    /// `startTime` and `endTime` in seconds, or the whole file.
    pub part: [f64; 2],
    /// An HLS stream starts at the sharpest rendition that fits the box.
    pub best: bool,
}

impl VideoFacts {
    pub(super) fn read(columns: Columns<'_>) -> Option<Self> {
        let set = columns?;
        let time = |id| carried::number(set, id);
        let [start, end] = [
            time(PropId::StartTime).unwrap_or(0.),
            time(PropId::EndTime).unwrap_or(f64::INFINITY),
        ];
        let paused = match set.get(PropId::Paused as u16) {
            Some(Column::Bool(paused)) => *paused,
            _ => !carried_bool(columns, PropId::Autoplay),
        };
        let level = match carried_bool(columns, PropId::Muted) {
            true => 0.,
            false => time(PropId::Volume).unwrap_or(1.).clamp(0., 1.),
        };
        Some(Self {
            source: carried::column_text(set, PropId::Src)?.try_string().ok()?,
            paused,
            repeats: carried_bool(columns, PropId::Loop),
            volume: level,
            time: time(PropId::CurrentTime).filter(|time| *time >= 0.),
            part: match start >= 0. && end > start {
                true => [start, end],
                false => [0., f64::INFINITY],
            },
            best: carried::column_text(set, PropId::VideoStart).is_some(),
        })
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// Whether the video has an action for `event`.
    pub fn video_hears(&self, node: u32, event: EventKind) -> bool {
        self.mounted_node(node)
            .is_some_and(|(session, slot)| session.handler(slot, event).is_some())
    }

    /// Runs the action that a video has for `event`, unless the video is gone or plays another
    /// file since. `time` is the second or the length that the player reports.
    pub fn video_event(
        &mut self,
        (node, generation): (u32, u32),
        source: &str,
        event: EventKind,
        time: Option<f64>,
    ) -> Result<(), String> {
        let shown = self.shown_row(node, generation);
        if shown
            .and_then(|row| carried_str(&row, PropId::Src))
            .as_deref()
            != Some(source)
        {
            return Ok(());
        }
        let value = match event {
            EventKind::Error => Some(Value::str("error")),
            _ => time.map(Value::Number),
        };
        self.companion_event(node, event, value)
    }
}
