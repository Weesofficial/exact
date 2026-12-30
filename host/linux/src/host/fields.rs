//! What a native editor needs to know about the field it covers (LLP 1271.002).
use super::{Calls, Host, Http};
use crate::paint::field_content;
use crate::Rect;
use exact_scene::{flag, Kind};

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    pub fn composition_start(&mut self, node: u32, text: &str) -> Result<(), String> {
        if self.enabled(node) && !self.inert(node) {
            self.engine.terminal_composition_start(node, text)?;
            self.settle()?;
        }
        Ok(())
    }

    pub fn enter_marked(&mut self, node: u32, text: String) -> Result<(), String> {
        if self.record_text(node, &text) {
            self.engine.terminal_marked(node, &text)?;
        }
        self.settle()
    }

    /// Every mounted field in reading order.
    pub fn mounted_fields(&self) -> Vec<u32> {
        let mut nodes = self.snapshot.all_reading_order();
        nodes.retain(|&id| {
            self.snapshot
                .item(id)
                .is_some_and(|i| Kind::of(i.node.kind) == Some(Kind::Field))
        });
        nodes
    }

    /// The value the app gives a field, if its page gives one.
    pub fn given_value(&self, node: u32) -> Option<&str> {
        self.companion.nodes.get(&node)?.value.as_deref()
    }

    /// The focused field that takes text, if the page still shows one.
    pub fn focused_field(&self) -> Option<u32> {
        let node = self.focus?;
        let flags = self.snapshot.item(node)?.node.flags;
        let open = flags & (flag::EDITABLE | flag::DISABLED) == flag::EDITABLE;
        (open && !self.inert(node)).then_some(node)
    }

    /// Where the shown frame puts a field's text, in layout units.
    pub fn field_box(&self, node: u32) -> Option<(Rect, Rect)> {
        let shown = self.presented.as_ref()?;
        let control = shown.controls.iter().find(|c| c.node == node)?;
        let content = field_content(&self.view(), node, control.rect);
        Some((content, content.intersect(control.clip)))
    }

    /// Scroll an edited field into view, as its editor cannot do that itself.
    pub fn reveal_field(&mut self, node: u32) {
        self.reveal(node);
    }

    /// The editor reports the caret as fractions of its content box.
    pub fn reveal_field_caret(&mut self, node: u32, [x, y, height]: [f32; 3]) {
        let Some(shown) = &self.presented else { return };
        let Some(control) = shown.controls.iter().find(|c| c.node == node) else {
            return;
        };
        let content = field_content(&self.view(), node, control.rect);
        let h = content.h as f32;
        let top = (content.y - control.rect.y) as f32 + y * h;
        let left = (content.x - control.rect.x) as f32 + x * content.w as f32;
        self.reveal_part(node, Some([left, top, height * h]));
    }

    /// The colour a field's text inherits, in RGBA order.
    pub fn text_ink(&self, node: u32) -> u32 {
        let own = |id| self.palette_at(id).text_ink(&self.snapshot, id);
        std::iter::successors(Some(node), |&id| self.snapshot.parent(id))
            .find_map(own)
            .unwrap_or_else(|| self.palette_at(node).canvas_text())
    }
}
