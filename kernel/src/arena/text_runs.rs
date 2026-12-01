//! The text runs a box's leaves make (LLP 1064 D5, LLP 1011.002): their text as shown, their
//! leaves in order, and a reservation's text.

use super::NodeArena;
use crate::generated::{FieldSizing, NodeType, PropId, StyleId};
use crate::text::TextRun;

impl NodeArena {
    pub(crate) fn reservation_text<'a>(
        &self,
        slot: u32,
        text: &'a str,
    ) -> std::borrow::Cow<'a, str> {
        let rows = crate::text::RunRows::from_rows(self.style(slot), |rows, take| {
            self.copy_inherited(slot, rows, take)
        });
        rows.hyphens.shown(crate::text::case::shown(
            rows.transform,
            text,
            Default::default(),
        ))
    }

    /// [`Self::text_runs`] at `scale` of their size (a fit's measurement).
    pub(crate) fn text_runs_at<'a>(&'a self, slot: u32, scale: f32, out: &mut Vec<TextRun<'a>>) {
        let start = out.len();
        let rows = crate::text::RunRows::from_rows(&self.styles[slot as usize], |rows, take| {
            self.copy_inherited(slot, rows, take)
        });
        self.text_runs_after(
            slot,
            rows,
            out,
            &mut crate::text::case::WordBoundary::default(),
        );
        if scale != 1.0 {
            for run in &mut out[start..] {
                run.style = run.style.scaled(scale);
                run.edges = run.edges.scaled(scale);
            }
        }
    }

    fn text_runs_after<'a>(
        &'a self,
        slot: u32,
        rows: crate::text::RunRows,
        out: &mut Vec<TextRun<'a>>,
        boundary: &mut crate::text::case::WordBoundary,
    ) {
        let rows = if self.strong_text(slot) {
            rows.stronger()
        } else {
            rows
        };
        let s = slot as usize;
        match self.node_types[s] {
            NodeType::TextInput => {
                let mut style = rows.style();
                self.embolden(slot, &mut style);
                // An input has a line box even when empty (the web's
                // `<input>`): its value, else its placeholder, else one space.
                let props = &self.props[s];
                // Fixed controls have a preferred size independent of their
                // current value. HTML's default character width is 20; a
                // textarea's default is two rows. Explicit CSS dimensions
                // still win in layout. Content sizing measures the live value.
                let textarea = props.str(PropId::SemanticTag) == Some("textarea");
                let content_sizing = self.styles[s].field_sizing == FieldSizing::Content;
                let text = if content_sizing {
                    let value = crate::control::bound_field_value(props);
                    if value.is_empty() {
                        props
                            .str(PropId::Placeholder)
                            .filter(|p| !p.is_empty())
                            .unwrap_or(" ")
                            .into()
                    } else {
                        value
                    }
                } else if textarea {
                    "00000000000000000000\n00000000000000000000".into()
                } else {
                    "00000000000000000000".into()
                };
                let caret_line = content_sizing && textarea && text.ends_with('\n');
                out.push(TextRun::new(text, style));
                // Shapers can omit a terminal break. Keep the final caret line in the measurement.
                if caret_line {
                    out.push(TextRun::new("\u{200b}", style));
                }
            }
            _ => {
                if let Some(text) = self.props[s].str(PropId::Text) {
                    let shown = if self.markup(slot) == crate::text::Markup::Markdown {
                        text.into()
                    } else {
                        rows.hyphens.shown(crate::text::case::shown(
                            rows.transform,
                            text,
                            *boundary,
                        ))
                    };
                    boundary.push(text);
                    let mut style = rows.style();
                    // Bold Text (LLP 1115.000 D12.3), as `text_style` reads it.
                    self.embolden(slot, &mut style);
                    out.push(TextRun::new(shown, style));
                } else {
                    for child in &self.children[s] {
                        match self.node_types[*child as usize] {
                            NodeType::Text if self.is_shown_run(*child) => {
                                let rows = self.run_style_rows(*child, rows);
                                let first = out.len();
                                self.text_runs_after(*child, rows, out, boundary);
                                // Its box's edges beside its first and last runs; an
                                // inner box's are already there.
                                let edges = crate::text::inline_box::inline_edges(self, *child);
                                if out.len() > first {
                                    out[first].edges.start += edges.start;
                                    let last = out.len() - 1;
                                    out[last].edges.end += edges.end;
                                }
                            }
                            // Its alignment reads its parent's font (CSS 2
                            // §10.8.1), so its run is in the paragraph's style.
                            NodeType::Image if self.is_run_image(*child) => {
                                out.push(TextRun {
                                    text: crate::text::inline_box::INLINE_BOX_TEXT.into(),
                                    style: rows.style(),
                                    edges: Default::default(),
                                    inline: Some(
                                        crate::text::inline_box::inline_image(self, *child)
                                            .reserved,
                                    ),
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    /// The string the `Text` leaf at `slot` shows: its `text` prop as its
    /// paragraph's runs carry it ([`Self::text_runs`]), for a host that
    /// paints from props rather than from runs. `capitalize` reads the
    /// runs before this one, so it asks the whole paragraph.
    pub fn shown_text(&self, slot: u32) -> Option<std::borrow::Cow<'_, str>> {
        let text = self.props[slot as usize].str(PropId::Text)?;
        let transform = self
            .computed_source(slot, StyleId::TextTransform)
            .text_transform;
        let hyphens = self.computed_source(slot, StyleId::Hyphens).hyphens;
        if self.node_types[slot as usize] != NodeType::Text
            || self.markup(slot) == crate::text::Markup::Markdown
        {
            return Some(text.into());
        }
        if transform != crate::TextTransform::Capitalize {
            return Some(hyphens.shown(transform.apply(text, "")));
        }
        let mut owner = slot;
        while self.is_inline_run(owner) {
            owner = self.parents[owner as usize]?;
        }
        let (mut runs, mut leaves) = (Vec::new(), Vec::new());
        self.text_runs(owner, &mut runs);
        self.text_leaves(owner, &mut leaves);
        let at = leaves.iter().position(|leaf| *leaf == slot)?;
        runs.into_iter().nth(at).map(|run| run.text)
    }

    /// The leaves [`Self::text_runs`] makes a run of, in its order: its
    /// texts, and its images (LLP 1011.002).
    pub fn text_leaves(&self, slot: u32, out: &mut Vec<u32>) {
        if self.props[slot as usize].str(PropId::Text).is_some() {
            return out.push(slot);
        }
        for child in &self.children[slot as usize] {
            match self.node_types[*child as usize] {
                NodeType::Text if self.is_shown_run(*child) => self.text_leaves(*child, out),
                NodeType::Image if self.is_run_image(*child) => out.push(*child),
                _ => {}
            }
        }
    }
}
