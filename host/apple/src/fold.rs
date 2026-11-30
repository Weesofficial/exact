//! The page's environment as the host sets it (LLP 1001 §2; LLP 1078 D4):
//! the safe-area insets, the layout regions, the title-bar area and the
//! viewport segments a fold makes, each a call
//! that re-sends the dictionaries of the nodes whose style reads the
//! environment and lays out again.

use super::{Batch, Host, Timed};
use exact_kernel::Env;
use exact_runner::DataSource;

#[cfg(test)]
#[path = "regions_tests.rs"]
mod regions_tests;

impl<D: DataSource> Host<D> {
    /// The safe-area insets changed (a boot under `viewport-fit=cover`, a
    /// rotation): the kernel's environment is set, every node whose style
    /// holds an `env()` length gets its dictionary re-sent with the new
    /// points and is laid out again; the batch carries what moved. Empty
    /// when nothing reads the insets, or they did not change.
    pub fn set_insets(&mut self, top: f32, right: f32, bottom: f32, left: f32) -> String {
        let env = self
            .runner
            .kernel()
            .env()
            .with_insets(top, right, bottom, left);
        self.set_environment(env)
    }

    /// The layout regions' insets (LLP 1123 D10), five regions of four
    /// edges each, top right bottom left, in [`exact_kernel::style::Region`]'s
    /// order; `None`: every region is the safe area. As for the insets, every
    /// node whose style reads the environment is re-sent and laid out again.
    pub fn set_regions(&mut self, regions: Option<[[f32; 4]; 5]>) -> String {
        let env = self.runner.kernel().env().with_regions(regions);
        self.set_environment(env)
    }

    /// The layout regions from the ABI's flat list (`exact_regions`): twenty
    /// values, region by region, each top right bottom left; anything else
    /// is none, when every region is the safe area.
    pub fn regions_from(insets: &[f32]) -> Option<[[f32; 4]; 5]> {
        (insets.len() == 20)
            .then(|| std::array::from_fn(|r| std::array::from_fn(|e| insets[r * 4 + e])))
    }

    /// The title-bar area beside the window's controls (Window Controls
    /// Overlay), what `env(titlebar-area-*)` reads: `None` where the window
    /// gives none, so each is undefined and its fallback applies. As for
    /// the insets, every node whose style reads the environment is re-sent
    /// and laid out again.
    pub fn set_titlebar_area(&mut self, area: Option<exact_kernel::Rect>) -> String {
        let env = self.runner.kernel().env().with_titlebar_area(area);
        self.set_environment(env)
    }

    /// The title-bar area from the ABI's flat list (`exact_titlebar_area`):
    /// x, y, width, height; anything else is none.
    pub fn titlebar_area_from(rect: &[f32]) -> Option<exact_kernel::Rect> {
        match *rect {
            [x, y, width, height] => Some(exact_kernel::Rect::new(x, y, width, height)),
            _ => None,
        }
    }

    /// The window's own size, whatever is presented in it (LLP 1075.003
    /// §9.11): what every viewport unit (`vw`, `vh`, `vmin`, `vmax` and kin) resolves
    /// against everywhere, root and every sheet, never a sheet's viewport,
    /// so no length follows a sheet's height. `None`: the layout viewport.
    pub fn set_screen(&mut self, screen: Option<(f32, f32)>) -> String {
        self.set_view(Some(screen), None, None, None, None, None, &[], &[])
    }

    /// What the runner answers `exactViewport()` and media queries from: the
    /// window's width where the host told one (`Env::screen`), over the layout
    /// viewport's height, which a keyboard trims (LLP 1039 D9). A page laid
    /// out in one column of its window reads the window's width, as its `vw`
    /// does (LLP 1115.002 D8.2 item 7).
    fn read_size(&self, (width, height): (f32, f32)) -> (f64, f64) {
        let screen = self.runner.kernel().env().screen;
        let width = screen.map_or(width, |(w, _)| if w > 0.0 { w } else { width });
        (f64::from(width), f64::from(height))
    }

    pub(super) fn set_environment(&mut self, env: Env) -> String {
        let previous = self.runner.kernel().env();
        let mut batch = Batch::new();
        let changed = self.environment_into(env, None, &mut batch);
        let mut error = changed.as_ref().err().cloned();
        if error.is_none() {
            match self.runner.refresh_geometry() {
                Ok(Some(receipt)) => {
                    return self.commit_into(
                        &[Timed {
                            at_ms: self.now_ms,
                            receipt,
                        }],
                        None,
                        batch,
                    )
                }
                Err(e) => {
                    return self.geometry_refused(
                        Batch::new(),
                        format!("viewport geometry: {e:?}"),
                        Some(previous),
                    )
                }
                Ok(None) => {}
            }
            if changed == Ok(true) {
                error = self.layout(&mut batch).err();
            }
        }
        self.finish(batch, error)
    }

    /// Restore a refused environment while keeping any operations already
    /// committed into `batch` (whose state `self.mirror` has already observed).
    pub(super) fn geometry_refused(
        &mut self,
        mut batch: Batch,
        mut error: String,
        previous: Option<Env>,
    ) -> String {
        if let Some(env) = previous {
            let kernel = self.runner.kernel_mut();
            let _ = kernel.set_env(env.clone());
            let _ = kernel.set_segments(env.cols, env.rows, env.segments);
        }
        // Rebuild dictionaries after the runner restores a refused environment.
        for id in self.preorder() {
            self.update(id, &mut batch);
        }
        self.emit_paragraphs(&mut batch);
        if let Err(layout) = self.layout(&mut batch) {
            error.push_str(&format!("; restored layout: {layout}"));
        }
        self.finish(batch, Some(error))
    }

    /// The viewport's change into `batch`, after what it holds (`set_view`),
    /// with the keyboard's overlap when told.
    pub(super) fn resize_inner(
        &mut self,
        width: f32,
        height: f32,
        keyboard: Option<f64>,
        mut batch: Batch,
        error: Option<String>,
        previous: Option<Env>,
    ) -> String {
        let _roles = self.runner.bind_roles(); // Its own (LLP 1121 stage 5).
                                               // @ref LLP 1039 D2 — merge re-answer and relayout, once.
        let size = Some(self.read_size((width, height)));
        let receipt = match self.runner.set_view(size, keyboard, None) {
            Ok(receipt) => receipt,
            Err(e) => {
                return self.geometry_refused(
                    batch,
                    join_error(error, format!("viewport: {e:?}")),
                    previous,
                )
            }
        };
        self.viewport = (width, height);
        self.height_targets_dirty = true;
        self.presence.snap = true;
        if let Some(receipt) = receipt {
            let at_ms = self.now_ms;
            return self.commit_into(&[Timed { at_ms, receipt }], error, batch);
        }
        let laid_out = self.layout(&mut batch).err();
        if let Some(canvas) = self.turn.canvas {
            (canvas.turn)(self, &mut batch);
        }
        self.finish(batch, error.or(laid_out))
    }

    /// `env` set, and the segments' rects on the kernel's grid when given,
    /// and when either changed, what reads them re-sent into `batch`, not yet
    /// laid out.
    fn environment_into(
        &mut self,
        env: Env,
        segments: Option<Vec<exact_kernel::Rect>>,
        batch: &mut Batch,
    ) -> Result<bool, String> {
        let _roles = self.runner.bind_roles(); // Its own (LLP 1121 stage 5).
        let kernel = self.runner.kernel_mut();
        let moved = match segments {
            Some(rects) => {
                let (cols, rows) = (kernel.env().cols, kernel.env().rows);
                kernel
                    .set_segments(cols, rows, rects)
                    .map_err(|e| format!("view: segments: {e:?}"))?
            }
            None => false,
        };
        let changed = kernel.set_env(env).map_err(|e| format!("insets: {e:?}"))? || moved;
        if changed {
            self.presence.unauthored = true;
            self.height_targets_dirty = true;
            for id in self.preorder() {
                self.update(id, batch);
            }
            self.emit_paragraphs(batch);
        }
        Ok(changed)
    }

    /// What changed of the view at once, each part only when given: the
    /// window's size (`None` in it clears it), the safe-area insets, the
    /// layout regions, the viewport, the segments' rects on the grid the
    /// kernel has, the software keyboard's overlap and native containing
    /// blocks and placements, in one batch under one layout and one commit,
    /// as the calls one by one would leave them.
    /// An iOS boot's view takes the whole window as its tab bar comes (LLP
    /// 1123 D1), which changes the first four (`ExactView.fit`); a keyboard
    /// changes the viewport, the segments' extents and its overlap together
    /// (LLP 1078, the keyboard; LLP 1039 D9).
    #[allow(clippy::too_many_arguments)]
    pub fn set_view(
        &mut self,
        screen: Option<Option<(f32, f32)>>,
        insets: Option<[f32; 4]>,
        regions: Option<Option<[[f32; 4]; 5]>>,
        size: Option<(f32, f32)>,
        segments: Option<Vec<exact_kernel::Rect>>,
        keyboard: Option<f32>,
        blocks: &[(exact_kernel::ViewId, Option<exact_kernel::HostBlock>)],
        placements: &[(exact_kernel::ViewId, Option<exact_runner::BlockPlacement>)],
    ) -> String {
        self.set_view_at(
            screen,
            insets,
            regions,
            size,
            segments,
            keyboard,
            None,
            blocks,
            placements,
            crate::host::OwnerReports::default(),
            None,
        )
    }

    /// A combined view change at the presenter's sampled time. Due timers
    /// see the previous viewport, as they do through `resize_at`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn set_view_at(
        &mut self,
        screen: Option<Option<(f32, f32)>>,
        insets: Option<[f32; 4]>,
        regions: Option<Option<[[f32; 4]; 5]>>,
        size: Option<(f32, f32)>,
        segments: Option<Vec<exact_kernel::Rect>>,
        keyboard: Option<f32>,
        fit: Option<Option<[f32; 4]>>,
        blocks: &[(exact_kernel::ViewId, Option<exact_kernel::HostBlock>)],
        placements: &[(exact_kernel::ViewId, Option<exact_runner::BlockPlacement>)],
        owners: crate::host::OwnerReports,
        now_ms: Option<f64>,
    ) -> String {
        let keyboard = keyboard.map(f64::from);
        self.route_overflow.dirty |=
            keyboard.is_some_and(|height| height != self.runner.viewport().keyboard_height);
        let previous = self.runner.kernel().env();
        let mut env = previous.clone();
        if let Some(screen) = screen {
            env = env.with_screen(screen);
        }
        if let Some([top, right, bottom, left]) = insets {
            env = env.with_insets(top, right, bottom, left);
        }
        if let Some(regions) = regions {
            env = env.with_regions(regions);
        }
        if !env.is_finite() {
            return self.finish(Batch::new(), Some("view: invalid environment".into()));
        }
        if size.is_some() || keyboard.is_some() {
            let now = self.runner.viewport();
            let (width, height) =
                size.map_or((now.width, now.height), |(w, h)| (w as f64, h as f64));
            let candidate = exact_runner::Viewport {
                width,
                height,
                keyboard_height: keyboard.unwrap_or(now.keyboard_height),
                ..now
            };
            if let Err(e) = candidate.validate() {
                return self.finish(Batch::new(), Some(format!("viewport: {e:?}")));
            }
        }
        // Rects off the kernel's grid are refused before anything changes.
        if let Some(rects) = &segments {
            let next = env.with_segments(env.cols, env.rows, rects.clone());
            if !next.segments_consistent() || !next.is_finite() {
                return self.finish(Batch::new(), Some("view: segments off the grid".into()));
            }
        }
        if let Some(why) = self.refused_report(&owners) {
            return self.finish(Batch::new(), Some(why));
        }
        // The window's aspect-fit guide for the first root (LLP 1123 D16): the kernel refuses a
        // malformed rectangle before it changes anything, and so before the blocks are applied
        let fitted = match (fit, self.runner.roots().first().copied()) {
            (Some(fit), Some(root)) => match self.runner.kernel_mut().set_root_fit(root, fit) {
                Ok(fitted) => fitted,
                Err(e) => {
                    return self.finish(
                        Batch::new(),
                        Some(format!("view: the aspect-fit guide is refused: {e:?}")),
                    )
                }
            },
            _ => false,
        };
        // A window that widens beside a page that keeps its width is a resize to
        // what reads the width: due timers see the old one, and motion snaps
        let told = screen.map(|s| f64::from(s.map_or(self.viewport.0, |(w, _)| w)));
        let widens = size.is_none() && told.is_some_and(|w| w != self.runner.viewport().width);
        self.presence.snap |= widens;
        let (mut batch, error) = if size.is_some() || widens {
            if let Some(now) = now_ms {
                self.now_ms = now.max(self.now_ms);
            }
            self.settle_resize_clock(Batch::new(), None)
        } else {
            (Batch::new(), None)
        };
        // A refusal past here keeps the blocks and reports applied: only the
        // environment's change and the viewport's geometry can still refuse,
        // each checked above for what it can refuse alone
        let (blocked, owed) = self.blocks_into(blocks, placements, owners);
        let error = error.or(blocked);
        let changed = self.environment_into(env, segments, &mut batch);
        if let Err(env_error) = changed {
            return self.geometry_refused(batch, join_error(error, env_error), Some(previous));
        }
        match size {
            Some((width, height)) => {
                self.resize_inner(width, height, keyboard, batch, error, Some(previous))
            }
            None => {
                // A window that widened beside a page that did not: the width read follows it
                let read = screen.is_some().then(|| self.read_size(self.viewport));
                match self.runner.set_view(read, keyboard, None) {
                    Ok(Some(receipt)) => {
                        return self.commit_into(
                            &[Timed {
                                at_ms: self.now_ms,
                                receipt,
                            }],
                            error,
                            batch,
                        )
                    }
                    Err(e) => {
                        return self.geometry_refused(
                            batch,
                            join_error(error, format!("viewport geometry: {e:?}")),
                            Some(previous),
                        )
                    }
                    Ok(None) => {}
                }
                if changed != Ok(true) && blocks.is_empty() && !owed && !fitted {
                    return self.finish(batch, error);
                }
                let laid_out = self.layout(&mut batch).err();
                if let Some(canvas) = self.turn.canvas {
                    (canvas.turn)(self, &mut batch);
                }
                self.finish(batch, error.or(laid_out))
            }
        }
    }

    /// The device's posture and the viewport segments a fold makes (LLP
    /// 1078 D4): the kernel's grid and `exactViewport`'s three fields in one
    /// batch — the nodes whose style reads the environment get their
    /// dictionaries re-sent and are laid out again, as for the insets, and
    /// every reader of the fields recommits. Empty when nothing changed. A
    /// malformed grid (the kernel's refusal, or a count past 255) is an
    /// error on the batch and changes nothing.
    pub fn set_segments(
        &mut self,
        posture: u32,
        cols: u32,
        rows: u32,
        rects: Vec<exact_kernel::Rect>,
    ) -> String {
        let _roles = self.runner.bind_roles(); // Its own (LLP 1121 stage 5).
        let (Ok(c), Ok(r)) = (u8::try_from(cols), u8::try_from(rows)) else {
            return self.finish(
                Batch::new(),
                Some(format!("segments: {cols}x{rows} is past the kernel's grid")),
            );
        };
        let mut batch = Batch::new();
        let restyled = match self.runner.kernel_mut().set_segments(c, r, rects) {
            Ok(changed) => changed,
            Err(e) => return self.finish(batch, Some(format!("segments: {e:?}"))),
        };
        if restyled {
            self.presence.unauthored = true;
            self.height_targets_dirty = true;
            for id in self.preorder() {
                self.update(id, &mut batch);
            }
            self.emit_paragraphs(&mut batch);
        }
        let fold = exact_runner::Fold {
            posture: exact_runner::Posture::from_bits(posture),
            cols,
            rows,
        };
        match self.runner.set_fold(fold) {
            Ok(Some(receipt)) => self.commit_into(
                &[Timed {
                    at_ms: self.now_ms,
                    receipt,
                }],
                None,
                batch,
            ),
            Ok(None) if restyled => {
                let error = self.layout(&mut batch).err();
                self.finish(batch, error)
            }
            Ok(None) => self.finish(batch, None),
            Err(e) => self.geometry_refused(Batch::new(), format!("segments: {e:?}"), None),
        }
    }
}

fn join_error(prior: Option<String>, next: String) -> String {
    match prior {
        Some(mut prior) => {
            prior.push_str("; ");
            prior.push_str(&next);
            prior
        }
        None => next,
    }
}

impl<D: exact_runner::DataSource> crate::Host<D> {
    /// Change only the control text part of the existing environment and relayout.
    pub fn set_control_text_styles(&mut self, styles: exact_kernel::ControlTextStyles) -> String {
        let env = self.runner.kernel().env();
        self.measuring_traits_changed(Some((styles, env.button_fonts, env.bar_item_font)))
    }
    /// The text engine's line boxes round to another scale (LLP 1008 §3):
    /// every paragraph is measured again, and the auto heights running
    /// transitions target with them.
    pub(crate) fn text_scale_changed(&mut self) -> String {
        self.presence.unauthored = true;
        self.height_targets_dirty = true;
        self.runner.kernel_mut().remeasure_text();
        let mut batch = Batch::new();
        let error = self.layout(&mut batch).err();
        self.finish(batch, error)
    }
    /// The traits text and symbols are measured under changed (a scale, a
    /// content size, legibility, an appearance), with the control fonts they
    /// give when the host has them: everything is laid out again whether or
    /// not a control reads those fonts, and the auto heights running
    /// transitions target are measured again.
    pub(crate) fn measuring_traits_changed(
        &mut self,
        fonts: Option<(
            exact_kernel::ControlTextStyles,
            Option<exact_kernel::ButtonFonts>,
            Option<exact_kernel::ControlFont>,
        )>,
    ) -> String {
        let mut env = self.runner.kernel().env().clone();
        if let Some((styles, button_fonts, bar_item_font)) = fonts {
            env.control_text_styles = Some(styles);
            env.button_fonts = button_fonts;
            env.bar_item_font = bar_item_font;
        }
        self.presence.unauthored = true;
        self.height_targets_dirty = true;
        let mut batch = Batch::new();
        let error = match self.runner.kernel_mut().set_env(env) {
            Ok(changed) => {
                if changed {
                    for id in self.preorder() {
                        self.update(id, &mut batch);
                    }
                    self.emit_paragraphs(&mut batch);
                }
                self.layout(&mut batch).err()
            }
            Err(e) => Some(format!("control fonts: {e:?}")),
        };
        self.finish(batch, error)
    }
}
