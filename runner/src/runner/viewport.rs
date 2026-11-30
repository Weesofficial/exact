//! Host-owned viewport answers; never baked or carried device data.
//! @ref LLP 1039 D1–D3; LLP 1061 D4; LLP 1078 D2
use super::{DataError, DataSource, Runner, RunnerError};
use crate::viewport::{Fold, Preferences, Viewport, SOURCE};
use exact_kernel::CommitReceipt;
use exact_plan::{TypeKind, Value};

impl<D: DataSource> Runner<D> {
    /// The current validated layout viewport.
    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    /// Re-answer every viewport resource in one commit. Invalid sizes are
    /// journaled without changing the fact or poisoning the runner. The
    /// display preferences stay as they were.
    pub fn set_viewport(
        &mut self,
        width: f64,
        height: f64,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        self.set_view(Some((width, height)), None, None)
    }

    /// The software keyboard's overlap with the layout viewport, CSS's
    /// `env(keyboard-inset-height)` (LLP 1039 D9): every viewport reader in
    /// one commit; the same overlap commits nothing.
    pub fn set_keyboard_height(
        &mut self,
        height: f64,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        self.set_view(None, Some(height), None)
    }

    /// The size, keyboard overlap and fold, with the kernel's insets
    /// and segments as the host has just set them: what changes of a window
    /// at once, one commit, so no reader sees the keys without the viewport
    /// they shrank or a rotation's insets without its size (LLP 1039 D9).
    /// Anything invalid is journaled and refused, changing nothing.
    pub fn set_view(
        &mut self,
        size: Option<(f64, f64)>,
        keyboard: Option<f64>,
        fold: Option<Fold>,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let fold = fold.unwrap_or(self.viewport.fold);
        fold.validate()?;
        let (width, height) = size.unwrap_or((self.viewport.width, self.viewport.height));
        let viewport = Viewport {
            width,
            height,
            keyboard_height: keyboard.unwrap_or(self.viewport.keyboard_height),
            fold,
            ..self.viewport
        };
        if let Err(error) = viewport.validate() {
            let (width, height) = (exact_num::Shortest(width), exact_num::Shortest(height));
            let keyboard = exact_num::Shortest(viewport.keyboard_height);
            self.log(format!(
                "viewport {width} × {height}, keyboard {keyboard} refused: {error:?}"
            ));
            return Err(error);
        }
        let shown = !self.page.hidden;
        self.as_shown(shown, |r| r.replace_viewport(viewport, "viewport"))
    }

    /// The user's display preferences changed (LLP 1061 D4): re-answer
    /// every viewport resource in one commit. A Bold Text change also commits
    /// when no resource reads the preferences, since it changes font metrics.
    pub fn set_preferences(
        &mut self,
        preferences: Preferences,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let viewport = Viewport {
            preferences,
            ..self.viewport
        };
        let bold = self.kernel.set_bold_text(preferences.bold_text);
        let shown = !self.page.hidden;
        self.as_shown(shown, |r| r.set_preferences_as(viewport, preferences, bold))
    }

    fn set_preferences_as(
        &mut self,
        viewport: Viewport,
        preferences: Preferences,
        bold: bool,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let appearance =
            !self.surface_colors.is_empty() && self.viewport.preferences != preferences;
        self.replace_fact(
            |r| &mut r.viewport,
            viewport,
            SOURCE,
            |r, _, readers| {
                let result = r.recommit(readers, "preferences").and_then(|receipt| {
                    if (bold || appearance) && receipt.is_none() {
                        r.commit_again(Vec::new(), "appearance").map(Some)
                    } else {
                        Ok(receipt)
                    }
                });
                if bold && result.is_err() {
                    let _ = r.kernel.set_bold_text(!preferences.bold_text);
                }
                result
            },
        )
    }

    /// The device's posture or the segments a fold makes changed (LLP 1078
    /// D2): re-answer every viewport resource in one commit; the same fold
    /// again, or no reader, commit nothing. A grid without a column or a
    /// row is refused before anything changes.
    pub fn set_fold(&mut self, fold: Fold) -> Result<Option<CommitReceipt>, RunnerError> {
        fold.validate()?;
        let viewport = Viewport {
            fold,
            ..self.viewport
        };
        let shown = !self.page.hidden;
        self.as_shown(shown, |r| r.replace_viewport(viewport, "fold"))
    }

    fn replace_viewport(
        &mut self,
        viewport: Viewport,
        why: &str,
    ) -> Result<Option<CommitReceipt>, RunnerError> {
        let geometry = crate::viewport::Geometry::of(&self.kernel);
        let changed = self.viewport_geometry != geometry;
        let media_changed = self
            .plan
            .media_matches_differ(self.viewport.width, viewport.width);
        let previous = std::mem::replace(&mut self.viewport_geometry, geometry);
        let result = self.replace_fact(
            |r| &mut r.viewport,
            viewport,
            SOURCE,
            |r, _, mut readers| {
                if media_changed {
                    r.ids.media_changed = true;
                }
                if changed && readers.is_empty() {
                    readers = r
                        .resource_rows()
                        .enumerate()
                        .filter_map(|(i, row)| (r.plan.str(row.source) == SOURCE).then_some(i))
                        .collect();
                }
                let receipt = r.recommit(readers, why)?;
                if media_changed && receipt.is_none() {
                    r.commit_again(Vec::new(), why).map(Some)
                } else {
                    Ok(receipt)
                }
            },
        );
        if result.is_err() {
            self.ids.media_changed = false;
            previous.restore(&mut self.kernel);
            self.viewport_geometry = previous;
        }
        result
    }

    /// Publish what the host's latest update of the kernel environment, or
    /// its latest layout, changed of the geometry facts: the document's
    /// insets and segment rectangles first, and where they did not change,
    /// every geometry resource whose answer the layout moved (LLP 1123 D6,
    /// [`Runner::deliver_geometry`]). A host calls it after an environment
    /// update and after each layout, laying out again while it commits;
    /// a page that lays out, as on the web's wasm target, after each of its
    /// layouts, which the facts count in place of the kernel's (LLP 1123 D6).
    /// Unchanged geometry commits nothing.
    pub fn refresh_geometry(&mut self) -> Result<Option<CommitReceipt>, RunnerError> {
        self.count_page_layout();
        match self.replace_viewport(self.viewport, "viewport geometry")? {
            Some(receipt) => Ok(Some(receipt)),
            None => self.deliver_geometry(),
        }
    }

    pub(super) fn viewport_answer(&self, i: usize) -> Result<Value, DataError> {
        let row = self.resource_row(i);
        if row.args.len > 0 {
            return Err(DataError::BadArguments(format!(
                "{SOURCE} takes no arguments"
            )));
        }
        let ty = self.plan.type_(row.ty);
        if ty.kind != TypeKind::Record {
            return Err(DataError::Unavailable(format!(
                "{SOURCE} answers a record; this one is declared `{}`",
                self.plan.str(ty.name)
            )));
        }
        let mut fields = Vec::with_capacity(ty.fields.len as usize);
        for f in ty.fields.iter() {
            let name = self.plan.str(self.plan.field(f).name);
            let value = if name == "gpuTier" {
                Some(Value::str(self.page.gpu_tier()))
            } else if name == "accessibilityTextSize" {
                Some(Value::Bool(self.accessibility_text_size()))
            } else {
                self.viewport_geometry
                    .field(&self.plan, self.plan.field(f).ty, name, self.viewport)?
                    .or_else(|| self.viewport.field(name))
            };
            match value {
                Some(v) => fields.push(v),
                None => {
                    return Err(DataError::Unavailable(format!(
                        "{SOURCE} has no field `{name}`"
                    )))
                }
            }
        }
        Ok(Value::record(fields))
    }
}
