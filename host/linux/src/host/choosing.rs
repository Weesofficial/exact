//! Radio groups, selects and file inputs (LLP 1271.002 D5).
use super::*;
pub use exact_core_engine::forms::{Choice, Choices, FileInput, MenuRow, OptionGroup, Picker};

impl<C: Calls, H: Http> Host<C, H> {
    /// Take a file press without consuming a select's request.
    pub fn take_file(&mut self) -> Option<(u32, Picker, FileInput)> {
        let node = self.opened?;
        if self.kind(node) != Some(Kind::File) {
            return None;
        }
        self.opened = None;
        Some((node, self.file_picker(node)?, self.engine.file_input(node)?))
    }

    pub fn file_picker(&self, node: u32) -> Option<Picker> {
        let picker = self.engine.picker(node)?;
        (picker.kind == Kind::File
            && !picker.read_only
            && self.enabled(node)
            && !self.inert(node)
            && self.displayed(node))
        .then_some(picker)
    }

    #[cfg(feature = "app-http")]
    pub fn register_file(
        &self,
        name: &str,
        file: &Arc<std::fs::File>,
        bytes: std::ops::Range<u64>,
    ) {
        self.calls.picked(name, file, bytes);
    }

    pub fn pick_files(&mut self, node: u32, value: Option<&str>) -> Result<bool, String> {
        let heard = self.engine.pick_files(node, value)?;
        if heard {
            self.settle()?;
        }
        Ok(heard)
    }
}

impl<C: Calls, H: Http, const D: bool, const E: bool, const R: bool, const S: u32>
    Host<C, H, D, E, R, S>
{
    /// The options of the select `node`, as the page shows them.
    pub fn choices(&self, node: u32) -> Option<Choices> {
        Choices::read(&self.snapshot, node)
    }

    /// The select that a press or a key has just opened.
    pub fn take_opened(&mut self) -> Option<u32> {
        self.opened.take()
    }

    pub fn choose(&mut self, node: u32, choice: &Choice) -> Result<(), String> {
        if self.enabled(node) && !self.inert(node) {
            self.engine.choose(node, choice)?;
        }
        self.settle_from(true)
    }

    fn radio_group(&self, node: u32) -> Option<&str> {
        if self.kind(node) != Some(Kind::Radio) {
            return None;
        }
        self.companion
            .node(node)?
            .preferences
            .as_ref()?
            .radio_group
            .as_deref()
    }

    pub(super) fn radio_stops<T>(&self, stops: &mut Vec<(T, u32)>, back: bool) {
        let mut groups = std::collections::HashMap::new();
        for &(_, node) in stops.iter() {
            if let Some(group) = self.radio_group(node) {
                let checked = self.radio_checked(node);
                let choice = groups.entry(group).or_insert((node, false));
                if checked || back && !choice.1 {
                    *choice = (node, checked);
                }
            }
        }
        stops.retain(|&(_, node)| {
            self.radio_group(node).is_none_or(|group| {
                groups[&group].0 == node
                    && self.focus.and_then(|id| self.radio_group(id)) != Some(group)
            })
        });
    }

    fn radio_checked(&self, node: u32) -> bool {
        self.snapshot
            .row::<exact_scene::Authored>(node)
            .is_some_and(|(row, _)| row.state & exact_scene::state::CHECKED != 0)
    }

    pub(super) fn radio_key(&mut self, key: &str) -> Result<bool, String> {
        let Some(node) = self.live_focus().filter(|&n| !self.inert(n)) else {
            return Ok(false);
        };
        let forward = match key {
            "ArrowDown" => true,
            "ArrowUp" => false,
            "ArrowRight" | "ArrowLeft" => (key == "ArrowRight") != self.reads_leftward(node),
            _ => return Ok(false),
        };
        let Some(group) = self.radio_group(node) else {
            return Ok(false);
        };
        let order = self.snapshot.all_reading_order();
        let Some(at) = order.iter().position(|&id| id == node) else {
            return Ok(false);
        };
        let next = (1..=order.len())
            .map(|step| {
                let offset = if forward { step } else { order.len() - step };
                order[(at + offset) % order.len()]
            })
            .find(|&id| {
                self.radio_group(id) == Some(group)
                    && self.enabled(id)
                    && !self.inert(id)
                    && self
                        .presented
                        .as_ref()
                        .is_some_and(|p| p.controls.iter().any(|c| c.node == id))
            });
        let Some(next) = next else {
            return Ok(false);
        };
        if next == node && self.radio_checked(node) {
            return Ok(false);
        }
        self.focus_by_key(next);
        self.press(next)?;
        Ok(true)
    }

    /// A focused select takes its own keys before the page hears them.
    pub(super) fn choice_key(&mut self, key: &str, held: Held) -> Result<bool, String> {
        let Some(node) = self.live_focus().filter(|&n| !self.inert(n)) else {
            return Ok(false);
        };
        if self.kind(node) != Some(Kind::Select) {
            return Ok(false);
        }
        let alt = Held {
            alt: true,
            ..Held::default()
        };
        if key == "F4" && held.types() || held == alt && matches!(key, "ArrowDown" | "ArrowUp") {
            self.opened = Some(node);
            return Ok(true);
        }
        if held != Held::default() {
            return Ok(false);
        }
        let Some(all) = self.choices(node) else {
            return Ok(false);
        };
        let at = all.selected;
        let mut open = all.options.iter().enumerate().filter(|(_, c)| c.enabled);
        let next = match key {
            "ArrowDown" => open.find(|(i, _)| at.is_none_or(|n| *i > n)),
            "ArrowUp" => open.rfind(|(i, _)| at.is_none_or(|n| *i < n)),
            "Home" => open.next(),
            "End" => open.next_back(),
            _ => return Ok(false),
        };
        if let Some((_, choice)) = next.filter(|(i, _)| Some(*i) != at) {
            self.choose(node, choice)?;
        }
        Ok(true)
    }
}
