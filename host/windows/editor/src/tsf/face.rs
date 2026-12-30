//! A field keeps its author's type while the editor is over it (LLP 1271.002 D1).
use super::{caret, format::Format, text_change, FontList, History, Reveal, Store};
use crate::{Document, Field, Top};
use std::cell::RefMut;
use windows::Win32::Graphics::DirectWrite::*;
use windows_core::{Result, PCWSTR};

/// One font and one uniform line box, in layout units.
#[derive(Clone, PartialEq)]
pub struct Typeface {
    pub family: PCWSTR,
    /// The fonts that draw the text in place of `family`, in an app that packs its own.
    pub list: Option<FontList>,
    pub size: f32,
    pub weight: i32,
    pub italic: bool,
    pub rtl: bool,
    pub spacing: f32,
    pub tabular: bool,
    pub height: f32,
    pub baseline: f32,
    /// The width at which a multiline field breaks its lines. The painter
    /// breaks them at the same one, whatever the window's pixels round to.
    pub wrap: Option<f32>,
}

impl Typeface {
    pub(super) unsafe fn format(&self, factory: &IDWriteFactory, scale: f32) -> Result<Format> {
        let slant = match self.italic {
            true => DWRITE_FONT_STYLE_ITALIC,
            false => DWRITE_FONT_STYLE_NORMAL,
        };
        let (family, collection, weight, slant) = match &self.list {
            Some(list) => list.lead().asked(),
            None => (self.family, None, DWRITE_FONT_WEIGHT(self.weight), slant),
        };
        let text = factory.CreateTextFormat(
            family,
            collection,
            weight,
            slant,
            DWRITE_FONT_STRETCH_NORMAL,
            self.size * scale,
            windows_core::w!(""),
        )?;
        if self.rtl {
            text.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT)?;
        }
        text.SetLineSpacing(
            DWRITE_LINE_SPACING_METHOD_UNIFORM,
            self.height * scale,
            self.baseline * scale,
        )?;
        Ok(Format {
            text,
            spacing: self.spacing * scale,
            tabular: self.tabular,
            list: self.list.clone(),
        })
    }
}

/// A field's state while another field has the editor.
pub struct Parked {
    document: Document,
    history: Option<History>,
}

impl Parked {
    pub fn new(field: Field, text: &str) -> std::result::Result<Self, crate::Refused> {
        let mut document = Document::new(field, 0, text)?;
        document.select(document.units()..document.units())?;
        Ok(Self {
            document,
            history: None,
        })
    }
}

impl Store {
    #[cfg(feature = "decorations")]
    pub fn decorate(&self, text: &str, mut runs: Vec<crate::Decoration>) -> Result<bool> {
        if !self.multiline {
            for run in &mut runs {
                run.bold = false;
                run.italic = false;
                if let Some(style) = &mut run.source {
                    style.normal = false;
                    style.weight = None;
                }
            }
        }
        let changed = self
            .document
            .borrow_mut()
            .decorate(text, runs)
            .map_err(super::position)?;
        if changed {
            self.invalidate_layout();
            self.request_repaint()?;
        }
        Ok(changed)
    }

    pub fn typeface(&self) -> Option<Typeface> {
        self.typeface.borrow().clone()
    }

    pub fn set_typeface(&self, face: Option<Typeface>) -> Result<()> {
        if *self.typeface.borrow() != face {
            self.typeface.replace(face);
            self.request_repaint()?;
            self.invalidate_layout();
        }
        Ok(())
    }

    /// Where the painted field is scrolled to. None while a paint is due.
    pub fn top(&self) -> Result<Option<Top>> {
        let Some(view) = self.painted_layout() else {
            return Ok(None);
        };
        view.top().map(Some)
    }

    /// The painted caret x, y and height as fractions of the editor bounds.
    pub fn field_caret(&self) -> Result<Option<[f32; 3]>> {
        let (Some(view), Some((_, at))) = (self.painted_layout(), self.painted_selection()) else {
            return Ok(None);
        };
        let height = (view.bounds.bottom - view.bounds.top) as f32;
        let width = (view.bounds.right - view.bounds.left) as f32;
        Ok(view
            .caret(at)?
            .map(|(x, y, h)| [x / width, y / height, h / height]))
    }

    /// Whether the wheel can move the painted text. True while a paint is due.
    pub fn scrolls(&self, up: bool) -> bool {
        self.painted_layout().is_none_or(|view| view.scrolls(up))
    }

    /// Scroll to a row that `top` gave for the same text, wherever the caret is.
    pub fn scroll_to(&self, top: Top) -> Result<()> {
        let at = {
            let doc = self.document.borrow();
            let at = top.at.min(doc.units());
            doc.text.char_to_utf16_cu(doc.text.utf16_cu_to_char(at))
        };
        self.request_repaint()?;
        self.reveal.set(Reveal::Row(Top { at, ..top }));
        Ok(())
    }

    /// Take the text and its undo history. The store is empty afterwards.
    pub fn park(&self) -> Result<Parked> {
        self.begin_host_action()?;
        self.stop_group();
        let mut document = self.document.borrow_mut();
        let empty = Document::new(document.field, 0, "").map_err(super::position)?;
        let mut history = self.history.take();
        if let Some(history) = &mut history {
            history.saved = [None, None];
        }
        Ok(Parked {
            document: std::mem::replace(&mut *document, empty),
            history,
        })
    }

    pub fn resume(&self, parked: Parked) {
        self.document.replace(parked.document);
        self.history.replace(parked.history);
    }

    /// Show the app's text in place of the person's, with a new undo history.
    /// Drain the edits first. False means that a text service is still writing.
    pub fn rewrite(&self, text: &str, caret_at: usize) -> Result<bool> {
        if self.edit_target().is_none() || self.has_pending_edits() {
            return Ok(false);
        }
        self.finish_appends()?;
        let change = {
            let mut doc: RefMut<'_, Document> = self.document.borrow_mut();
            let units = doc.units();
            let limit = std::mem::replace(&mut doc.limit, i32::MAX as usize);
            let edit = doc.replace(0..units, text);
            doc.limit = limit;
            let edit = edit.map_err(super::position)?;
            doc.select(caret_at..caret_at).map_err(super::position)?;
            edit.map(|_| text_change(&(0..units), doc.units()))
        };
        if let Some(history) = self.history.borrow_mut().as_mut() {
            *history = History::default();
        }
        self.place_caret(caret());
        self.notify(change, true)?;
        self.request_repaint()?;
        Ok(true)
    }
}
