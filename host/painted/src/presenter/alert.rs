//! Authored desktop top-layer boxes, laid out and painted as ordinary subtrees.
//! Alerts keep their title prefix; dialogs add a scrim; popovers anchor to an invoker.
use super::*;
use exact_kernel::{BlockAxis, HostBlock, NodeKey};
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Alert,
    Dialog,
    Popover,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Alert => "alert",
            Self::Dialog => "dialog",
            Self::Popover => "popover",
        }
    }
}
pub(super) struct Open {
    kind: Kind,
    modal: bool,
    invoker: Option<ViewId>,
    anchor: Option<Rect4>,
    reading_anchor: bool,
    point: Option<(f32, f32)>,
    pub(super) serial: u32,
    pub(super) key: NodeKey,
    pub(super) restore: Option<NodeKey>,
    /// Whether the invoker is a programmatic `source` (it invokes nothing
    /// that targets this box), which stays exempt from light dismiss.
    by_source: bool,
    /// A popover's untransformed placement in viewport points, as the
    /// runner's top layer reads it ([`Presenter::alert_popover_frame`]).
    placed: Option<[f64; 4]>,
    title: Option<(String, Rect4)>,
    measured: Option<Inputs>,
    placement: top::area::History,
}
#[derive(PartialEq)]
struct Inputs {
    epoch: u64,
    env: exact_kernel::Env,
    frame: exact_kernel::Frame,
    viewport: (f32, f32),
    root_font: f32,
    scale: f32,
    fonts: usize,
    dark: bool,
    scroll: (f32, f32),
    anchor: Option<Rect4>,
}
impl<D: DataSource> Presenter<D> {
    fn alert_anchor_scroll(&self, invoker: ViewId) -> (f32, f32) {
        let k = self.host.kernel();
        let mut at = k.node(invoker);
        let mut scroll = (0., 0.);
        while let Some(n) = at {
            if k.host_block(n.id).is_some() {
                return scroll;
            }
            at = n.parent.and_then(|id| k.node(id));
            if let Some(parent) = at {
                let offset = self.scroll_of(parent.id);
                scroll.0 += offset.0;
                scroll.1 += offset.1;
            }
        }
        (scroll.0 + self.page.0, scroll.1 + self.page.1)
    }

    fn alert_scroll(&self, id: ViewId) -> (f32, f32) {
        self.host
            .kernel()
            .node(id)
            .filter(|node| {
                let (x, y) = crate::paint::effective_overflow(node);
                x != exact_kernel::Overflow::Visible || y != exact_kernel::Overflow::Visible
            })
            .map_or((0., 0.), |_| self.scroll_of(id))
    }

    pub(crate) fn neutral_alerts(&self) -> bool {
        crate::paint::look::neutral() && !self.has_windows() && !self.has_bars()
    }
    pub(super) fn alert_roots(&self) -> Vec<ViewId> {
        let k = self.host.kernel();
        self.alerts
            .iter()
            .filter_map(|a| k.node_by_key(a.key).map(|n| n.id))
            .collect()
    }
    pub(super) fn is_alert_root(&self, id: ViewId) -> bool {
        let k = self.host.kernel();
        self.alerts
            .iter()
            .any(|a| k.node_by_key(a.key).is_some_and(|n| n.id == id))
    }
    pub(super) fn active_alert(&self) -> Option<&Open> {
        self.alerts
            .iter()
            .rev()
            .find(|a| a.modal)
            .or_else(|| self.dismissible_alert())
            .or_else(|| self.alerts.last())
    }
    pub(super) fn dismissible_alert(&self) -> Option<&Open> {
        let k = self.host.kernel();
        self.alerts
            .iter()
            .rev()
            .find(|a| k.node_by_key(a.key).is_some() && !self.manual_popover(a))
    }
    pub(super) fn alert_root(&self) -> Option<ViewId> {
        self.active_alert()
            .and_then(|a| self.host.kernel().node_by_key(a.key))
            .map(|n| n.id)
    }
    /// Whether the page under the open box takes input: not under a modal
    /// dialog or an alert, and under a popover, as HTML's page stays live.
    pub(crate) fn alert_allows(&self, id: ViewId) -> bool {
        !self.alert_inert() || self.alert_holds(id)
    }
    /// Whether an open box is modal, so the page under it is inert.
    pub(crate) fn alert_inert(&self) -> bool {
        self.alerts.iter().any(|a| a.modal)
    }
    /// Whether the page is inert: under a modal box or a shape surface.
    pub(crate) fn page_inert(&self) -> bool {
        self.shape_surface_open() || self.alert_inert()
    }
    fn open_holds_key(&self, key: NodeKey, id: ViewId) -> bool {
        let mut at = self.host.kernel().node(id);
        while let Some(node) = at {
            if node.key == key {
                return true;
            }
            at = node.parent.and_then(|p| self.host.kernel().node(p));
        }
        false
    }
    /// Whether `id` is inside the active modal box (when modal) or any open popover.
    pub(crate) fn alert_holds(&self, id: ViewId) -> bool {
        if self.alerts.is_empty() {
            return true;
        }
        if let Some(modal) = self.alerts.iter().rev().find(|a| a.modal) {
            return self.open_holds_key(modal.key, id);
        }
        self.alerts
            .iter()
            .any(|open| self.open_holds_key(open.key, id))
    }
    pub(super) fn alert_mode(&self, target: NodeKey) -> Option<bool> {
        self.alerts
            .iter()
            .find(|open| open.key == target)
            .map(|open| open.modal)
    }
    fn sync_shown_popovers(&mut self) -> Result<(), String> {
        let ids: Vec<ViewId> = self
            .alerts
            .iter()
            .filter(|a| !a.modal)
            .filter_map(|a| self.host.kernel().node_by_key(a.key).map(|n| n.id))
            .collect();
        self.host.show_authored_popovers(ids)
    }
    fn alert_kind(&self, id: ViewId, modal: bool) -> Option<Kind> {
        let k = self.host.kernel();
        let n = k.node(id)?;
        if n.props.bool(PropId::Inert) == Some(true)
            || n.parent.is_some_and(|p| self.host.route_visibility(p).1)
        {
            return None;
        }
        if !modal {
            return (n.props.str(PropId::Popover).is_some()
                && (!self.neutral_alerts()
                    || n.props.str(PropId::AccessibilityRole) != Some("menu")))
            .then_some(Kind::Popover);
        }
        if n.props.str(PropId::SemanticTag) != Some("dialog")
            || n.props.get(PropId::NavigationKey).is_some()
        {
            return None;
        }
        Some(
            if n.props.str(PropId::AccessibilityRole) == Some("alertdialog") {
                Kind::Alert
            } else {
                Kind::Dialog
            },
        )
    }
    pub(super) fn alert_present(
        &mut self,
        target: Option<NodeKey>,
        name: &str,
        invoker: Option<ViewId>,
        point: Option<(f32, f32)>,
        modal: bool,
        now: f64,
    ) -> bool {
        let node = target.and_then(|key| self.host.kernel().node_by_key(key));
        let Some((id, key, kind)) =
            node.and_then(|n| self.alert_kind(n.id, modal).map(|kind| (n.id, n.key, kind)))
        else {
            if !modal && self.neutral_alerts() {
                self.host.log(crate::navigation::POPOVER_UNSUPPORTED);
            } else {
                self.host.log(format!(
                    "showModal {name:?} refused: no available dialog has that id"
                ));
            }
            return false;
        };
        if self.alerts.iter().any(|a| a.key == key) {
            return true;
        }
        if modal
            && (self.host.kernel().host_block(id).is_some()
                || self
                    .host
                    .kernel()
                    .arena()
                    .slot_of(id)
                    .is_some_and(|s| self.host.kernel().arena().cover(s).is_some()))
        {
            self.host
                .log("showModal refused: dialog already has a host container");
            return false;
        }
        let anchor = invoker.and_then(|id| self.box_of(id)).map(|b| b.rect);
        let dismissible = modal
            || self
                .host
                .kernel()
                .node(id)
                .is_some_and(|n| n.props.str(PropId::Popover) != Some("manual"));
        let request = if dismissible {
            self.request_back_layer(3)
        } else {
            None
        };
        let restore = if dismissible {
            self.replace_surface(invoker, now)
        } else {
            None
        };
        let mark = self.surface_mark();
        if let Err(e) = self.pointer_cancel(now) {
            self.host.log(e);
        }
        // HTML's popover leaves the focus where it was (its focusing steps
        // move it only to what autofocuses inside); a modal box takes it.
        if modal {
            if let Some(e) = self.set_focus(None, now) {
                self.host.log(e);
            }
        }
        // A surface presented by a synchronous blur handler owns focus and paint.
        if self.surface_mark() != mark {
            self.resolve_back_layer(request);
            return false;
        }
        // A blur handler can destroy or replace the dialog.
        if self.host.kernel().node_by_key(key).is_none() || self.alert_kind(id, modal) != Some(kind)
        {
            let restore = restore
                .and_then(|key| self.host.kernel().node_by_key(key))
                .map(|node| node.id)
                .filter(|id| self.focusable(*id) && self.focus_refusal(*id).is_none());
            if let Some(e) = self.set_focus(restore, now) {
                self.host.log(e);
            }
            self.resolve_back_layer(request);
            return false;
        }
        let serial = request.unwrap_or_else(|| self.next_surface_serial());
        let node = self.host.kernel().node(id);
        let by_source = invoker
            .and_then(|i| self.host.kernel().node(i))
            .is_some_and(|n| {
                exact_kernel::Invocation::of(self.host.kernel(), &n).is_none_or(|i| i.target != key)
            });
        // HTML runs the dialog focusing steps for a `dialog`, modal or a popover.
        let dialog =
            modal || node.is_some_and(|n| n.props.str(PropId::SemanticTag) == Some("dialog"));
        self.alerts.push(Open {
            kind,
            modal,
            invoker,
            anchor,
            reading_anchor: false,
            point,
            serial,
            key,
            restore,
            by_source,
            placed: None,
            title: None,
            measured: None,
            placement: top::area::History::default(),
        });
        self.resolve_back_layer(request);
        if !modal {
            self.host.runner_mut().kernel_mut().measure_dialog(id, true);
            if let Err(e) = self
                .host
                .runner_mut()
                .kernel_mut()
                .set_popover_source_visible(id, anchor.is_some())
            {
                self.host.log(format!("popover source: {e:?}"));
            }
            if let Err(e) = self.sync_shown_popovers() {
                self.host.log(e);
                self.alert_close_key(key, now);
                return false;
            }
        }
        if let Err(e) = self.alert_layout_key(key) {
            self.host.log(e);
            self.alert_close_key(key, now);
            return false;
        }
        self.dirty = true;
        // An attached display still has the page's previous boxes. Initial
        // dialog focus follows its new layout before that picture is acknowledged.
        let mut boxed: BTreeSet<ViewId> = self
            .host
            .preorder()
            .into_iter()
            .filter(|id| self.open_holds_key(key, *id) && !self.alert_message(*id))
            .filter(|id| {
                self.host
                    .kernel()
                    .node(*id)
                    .is_some_and(|n| n.frame.width > 0. && n.frame.height > 0.)
            })
            .collect();
        let autofocus = self.host.preorder().into_iter().find(|id| {
            boxed.contains(id)
                && self.focusable(*id)
                && self.focus_refusal(*id).is_none()
                && self
                    .host
                    .kernel()
                    .node(*id)
                    .is_some_and(|n| n.props.bool(PropId::Autofocus) == Some(true))
        });
        let error = match autofocus {
            Some(id) => self.set_focus(Some(id), now),
            None if dialog => {
                // The dialog is the fallback, even when Windows makes its
                // scroll container a Tab stop.
                boxed.remove(&id);
                self.move_focus_in(false, now, &boxed)
            }
            None => None,
        };
        if let Some(e) = error {
            self.host.log(e);
        }
        // HTML's dialog focusing steps fall back to the dialog itself.
        if dialog
            && self.focus.is_none_or(|f| !self.open_holds_key(key, f))
            && self.alerts.iter().any(|a| a.serial == serial)
        {
            if let Some(e) = self.set_focus(Some(id), now) {
                self.host.log(e);
            }
        }
        self.queue_toggle(key, true);
        self.report_top_layer();
        self.back_changed();
        true
    }
    pub(super) fn alert_close(&mut self, now: f64) {
        if let Some(key) = self
            .dismissible_alert()
            .or_else(|| self.alerts.last())
            .map(|a| a.key)
        {
            self.alert_close_key(key, now);
        }
    }
    pub(super) fn alert_close_non_manual(&mut self, now: f64) {
        let keys: Vec<NodeKey> = self
            .alerts
            .iter()
            .rev()
            .filter(|a| !self.manual_popover(a))
            .map(|a| a.key)
            .collect();
        for key in keys {
            self.alert_close_key(key, now);
        }
    }
    pub(super) fn alert_close_key(&mut self, key: NodeKey, now: f64) {
        // Removed before the cancel: its pointerup can remove, replace or reopen
        // the dialog, and the commit's sync must find nothing left to close.
        let Some(pos) = self.alerts.iter().position(|a| a.key == key) else {
            return;
        };
        let open = self.alerts.remove(pos);
        self.brush.alerts.retain(|p| p.key != open.key);
        let mark_before_cancel = self.surface_mark();
        self.update_hosted_back();
        self.queue_surface_closed(open.key, open.modal);
        if !open.modal {
            self.report_top_layer();
        }
        if let Err(e) = self.pointer_cancel(now) {
            self.host.log(e);
        }
        let reopened = self.alerts.iter().any(|new| new.key == open.key);
        if !reopened {
            if let Some(node) = self.host.kernel().node_by_key(open.key) {
                let id = node.id;
                let k = self.host.runner_mut().kernel_mut();
                if open.kind == Kind::Alert {
                    let _ = k.set_alert_prefix(id, false);
                }
                if !open.modal {
                    k.measure_dialog(id, false);
                    let _ = k.set_popover_source_visible(id, false);
                }
                let _ = k.set_host_block(id, None);
                if let Err(e) = self.host.layout() {
                    self.host.log(e);
                }
            }
        }
        if !open.modal {
            if let Err(e) = self.sync_shown_popovers() {
                self.host.log(e);
            }
        }
        // A new opening triggered during pointer cancel owns its own paint and focus.
        if self.surface_mark() != mark_before_cancel {
            return;
        }
        // A popover gives the focus back only from inside it, and a manual
        // one keeps nothing to give (HTML's hide popover steps); a modal box
        // always does.
        let inside = |p: &Self, id: ViewId| p.open_holds_key(open.key, id);
        if !open.modal && self.focus.is_none_or(|id| !inside(self, id)) {
            self.dirty = true;
            self.back_changed();
            return;
        }
        if let Some(e) = self.set_focus(None, now) {
            self.host.log(e);
        }
        if self.manual_popover(&open) {
            self.dirty = true;
            self.back_changed();
            return;
        }
        let restore = open
            .restore
            .and_then(|key| self.host.kernel().node_by_key(key))
            .map(|n| n.id)
            .filter(|id| self.focusable(*id) && !self.host.route_visibility(*id).1);
        if let Some(e) = self.set_focus(restore, now) {
            self.host.log(e);
        }
        self.dirty = true;
        self.back_changed();
    }
    pub(super) fn alert_close_request(&mut self, now: f64) -> bool {
        let Some(open) = self.dismissible_alert() else {
            return false;
        };
        let (key, serial, modal) = (open.key, open.serial, open.modal);
        let Some(root) = self.host.kernel().node_by_key(key).map(|n| n.id) else {
            return false;
        };
        if self.host.kernel().node(root).is_some_and(|node| {
            if modal {
                node.props.str(PropId::Closedby) != Some("none")
            } else {
                node.props.str(PropId::Popover) != Some("manual")
            }
        }) && (!modal || !self.dialog_close_prevented(root, now))
            && self.alerts.iter().any(|a| a.serial == serial)
        {
            self.alert_close_key(key, now);
        }
        true
    }
    pub(super) fn alert_sync(&mut self) {
        if self.alerts.is_empty() {
            return;
        }
        let snapshot: Vec<_> = self
            .alerts
            .iter()
            .map(|a| (a.key, a.modal, a.kind))
            .collect();
        for (key, modal, kind) in snapshot {
            let valid = self
                .host
                .kernel()
                .node_by_key(key)
                .is_some_and(|n| self.alert_kind(n.id, modal) == Some(kind));
            if !valid {
                self.alert_close_key(key, self.host.now());
            }
        }
        let keys: Vec<_> = self.alerts.iter().map(|a| a.key).collect();
        for key in keys {
            if let Err(e) = self.alert_layout_key(key) {
                self.host.log(e);
                self.alert_close_key(key, self.host.now());
            }
        }
    }
    fn alert_layout_key(&mut self, key: NodeKey) -> Result<(), String> {
        let Some(idx) = self.alerts.iter().position(|a| a.key == key) else {
            return Ok(());
        };
        let Some(id) = self.host.kernel().node_by_key(key).map(|n| n.id) else {
            return Ok(());
        };
        if self.alerts[idx].reading_anchor {
            return Ok(());
        }
        if let Some(invoker) = self.alerts[idx]
            .invoker
            .filter(|_| !self.alerts[idx].modal && self.alerts[idx].point.is_none())
        {
            // box_of may paint fresh geometry, which synchronizes this surface again.
            self.alerts[idx].reading_anchor = true;
            // An attached display keeps its old hit boxes until acknowledgement.
            // During submission, place against the page being painted instead.
            if self.display.submitting() {
                let _ = self.frame_for(crate::paint::FrameTarget::Geometry);
            }
            let anchor = self.box_of(invoker).map(|b| b.rect);
            let Some(open) = self.alerts.iter_mut().find(|a| a.key == key) else {
                return Ok(());
            };
            open.reading_anchor = false;
            open.anchor = anchor.or(open.anchor);
        }
        let Some(idx) = self.alerts.iter().position(|a| a.key == key) else {
            return Ok(());
        };
        if self.alerts[idx].measured.as_ref()
            == self.alert_inputs(id, self.alerts[idx].anchor).as_ref()
        {
            return Ok(());
        }
        let (kind, modal) = (self.alerts[idx].kind, self.alerts[idx].modal);
        if modal {
            self.host
                .runner_mut()
                .kernel_mut()
                .set_host_block(
                    id,
                    Some(HostBlock {
                        tactic: Default::default(),
                        width: BlockAxis::Fit(self.viewport.0),
                        height: BlockAxis::Fit(self.viewport.1),
                    }),
                )
                .map_err(|e| format!("top-layer block: {e:?}"))?;
        }
        let label = self
            .host
            .kernel()
            .node(id)
            .filter(|_| kind == Kind::Alert)
            .and_then(|node| node.props.str(PropId::AccessibilityLabel))
            .map(str::to_owned);
        if kind == Kind::Alert {
            self.host
                .runner_mut()
                .kernel_mut()
                .set_alert_prefix(id, label.is_some())
                .map_err(|e| format!("alert title: {e:?}"))?;
        }
        let anchor = self
            .alerts
            .iter()
            .find(|a| a.key == key)
            .and_then(|open| open.anchor.filter(|_| !modal && open.point.is_none()));
        if !modal && (anchor.is_none() || !self.host.kernel().is_top_layer(id)) {
            self.host
                .runner_mut()
                .kernel_mut()
                .set_host_block(id, None)
                .map_err(|e| format!("top-layer block: {e:?}"))?;
        }
        self.host.layout()?;
        let placement = if let Some(anchor) = anchor {
            let k = self.host.kernel();
            let style = k
                .node(id)
                .ok_or("popover removed during layout")?
                .computed_style(exact_kernel::StyleMask::INHERITED);
            let env = k.env_of(id);
            let frame = k.node(id).unwrap().frame;
            let scroll = self
                .alerts
                .iter()
                .find(|a| a.key == key)
                .and_then(|a| a.invoker)
                .map_or((0., 0.), |invoker| self.alert_anchor_scroll(invoker));
            let Some(pos) = self.alerts.iter().position(|a| a.key == key) else {
                return Ok(());
            };
            let history = &mut self.alerts[pos].placement;
            let placement = if k.host_block(id).is_none() {
                exact_kernel::position_try::area::Placement {
                    origin: top::area::origin(
                        &style,
                        &env,
                        anchor,
                        (frame.width, frame.height),
                        self.viewport,
                        history,
                    ),
                    block: None,
                }
            } else {
                top::area::place(
                    &style,
                    &env,
                    anchor,
                    self.viewport,
                    scroll,
                    history,
                    |block| self.host.runner_mut().kernel_mut().measure_block(id, block),
                )
                .map_err(|e| format!("popover measurement: {e:?}"))?
            };
            let k = self.host.kernel();
            if k.host_block(id) != placement.block
                && (placement.block.is_some() || !k.host_block_implied(id))
            {
                self.host
                    .runner_mut()
                    .kernel_mut()
                    .set_host_block(id, placement.block)
                    .map_err(|e| format!("popover region: {e:?}"))?;
                self.host.layout()?;
            }
            Some(placement)
        } else {
            None
        };
        let k = self.host.kernel();
        let node = k.node(id).ok_or("alert removed during layout")?;
        let key = node.key;
        let style = node.alert_title_style();
        let prefix = k.alert_prefix_frame(id);
        let title = label.filter(|label| !label.is_empty()).map(|label| {
            let shown = style.hyphens.shown(style.text_transform.apply(&label, ""));
            let p = self.text.borrow_mut().paragraph(
                &crate::paint::text_spec(&style, &shown),
                Some(prefix.map_or(0., |frame| frame.width)),
            );
            (label, p)
        });
        let node = self
            .host
            .kernel()
            .node_by_key(key)
            .ok_or("alert removed during title layout")?;
        let f = node.frame;
        let Some(open) = self.alerts.iter().find(|a| a.key == key) else {
            return Ok(());
        };
        let origin = if let Some(point) = open.point {
            top::area::at_point(point, (f.width, f.height), self.viewport)
        } else if let Some(placement) = placement {
            placement.origin
        } else {
            (
                (self.viewport.0 - f.width) / 2.,
                (self.viewport.1 - f.height) / 2.,
            )
        };
        let offset = (f.x - origin.0, f.y - origin.1);
        let dark = self.dark_at(id);
        let backdrop = self.backdrop(id, dark);
        let scroll = self.alert_scroll(id);
        let title = title.map(|(label, p)| {
            let frame = prefix.expect("a nonempty label has a generated item");
            let rect = (frame.x, frame.y, frame.width, frame.height);
            let shown = (
                rect.0 - offset.0 - scroll.0,
                rect.1 - offset.1 - scroll.1,
                rect.2,
                rect.3,
            );
            if let Some(open) = self.alerts.iter_mut().find(|a| a.key == key) {
                open.title = Some((label, shown));
            }
            (
                p,
                rect,
                crate::text::RunPaint {
                    color: crate::paint::rgba(style.text_color.resolve(dark)),
                    source: id,
                },
            )
        });
        if title.is_none() {
            if let Some(open) = self.alerts.iter_mut().find(|a| a.key == key) {
                open.title = None;
            }
        }
        // A forced palette's scrim stays, as forced colours replace an
        // authored background on the web.
        let scrim = modal.then(|| match &self.colors.contrast.palette {
            Some(p) => [p.window[0], p.window[1], p.window[2], 204],
            None => backdrop.unwrap_or_else(|| self.scrim()),
        });
        let picture = crate::paint::AlertPicture {
            key,
            offset,
            title,
            scrim,
        };
        if let Some(existing) = self.brush.alerts.iter_mut().find(|p| p.key == key) {
            *existing = picture;
        } else {
            self.brush.alerts.push(picture);
        }
        // Keep painter pictures in the exact top-layer open order of `self.alerts`.
        let order: Vec<NodeKey> = self.alerts.iter().map(|a| a.key).collect();
        self.brush
            .alerts
            .sort_by_key(|p| order.iter().position(|k| *k == p.key).unwrap_or(usize::MAX));
        let anchor_now = self
            .alerts
            .iter()
            .find(|a| a.key == key)
            .and_then(|a| a.anchor);
        let measured = self.alert_inputs(id, anchor_now);
        // The runner takes a block root's rectangle as its block, the root
        // sitting in it by its frame (margins included): the border box
        // then lands where it is drawn, before its own transform.
        let (bw, bh, fx, fy) = match self.host.kernel().host_block_size(id) {
            Some((w, h)) => (w, h, f.x, f.y),
            None => (f.width, f.height, 0., 0.),
        };
        let placed = [origin.0 - fx, origin.1 - fy, bw, bh].map(f64::from);
        let Some(open) = self.alerts.iter_mut().find(|a| a.key == key) else {
            return Ok(());
        };
        open.measured = measured;
        // Reads see a popover where it is placed, before its own transform.
        let moved = !modal && open.placed.replace(placed) != Some(placed);
        self.dirty = true;
        if moved {
            self.report_top_layer();
        }
        Ok(())
    }
    /// The author's `::backdrop` colour beneath the modal dialog `id`, which
    /// wins over the platform's dim (LLP 1035.001 D11).
    pub(in crate::presenter) fn backdrop(&self, id: ViewId, dark: bool) -> Option<[u8; 4]> {
        let node = self.host.kernel().node(id)?;
        node.style
            .mask
            .has(exact_kernel::StyleId::BackdropColor)
            .then(|| crate::paint::rgba(node.style.rare.backdrop_color.resolve(dark)))
    }
    /// The platform's dim beneath a modal dialog.
    fn scrim(&self) -> [u8; 4] {
        if self.desktop_overlays() {
            return [0, 0, 0, 77];
        }
        let alpha = crate::paint::look::number(exact_kernel::generated::metric::SCRIM_ALPHA);
        [0, 0, 0, (255. * alpha).round() as u8]
    }
    fn alert_inputs(&self, id: ViewId, anchor: Option<Rect4>) -> Option<Inputs> {
        let k = self.host.kernel();
        Some(Inputs {
            epoch: k.epoch(),
            env: k.env_of(id),
            frame: k.node(id)?.frame,
            viewport: self.viewport,
            root_font: k.root_font_size(),
            scale: self.brush.scale,
            fonts: self.host.runner().runtime_font_count(),
            dark: self.dark_at(id),
            scroll: self.alert_scroll(id),
            anchor,
        })
    }
    pub(crate) fn alert_message(&self, id: ViewId) -> bool {
        self.active_alert().is_some_and(|a| a.kind == Kind::Alert)
            && self.alert_root().is_some_and(|root| {
                self.host.kernel().node(id).is_some_and(|node| {
                    node.parent == Some(root)
                        && node.props.str(PropId::AlertPart) == Some("message")
                })
            })
    }

    pub(crate) fn alert_message_overflows(&self, id: ViewId) -> bool {
        self.alert_message(id)
            && self.host.kernel().node(id).is_some_and(|node| {
                let bounds = self.brush.scroll_bounds(
                    self.host.kernel(),
                    self.host.content_region(),
                    &node,
                    None,
                    &|id| self.host.presented(id),
                    self.host.scaled_presented(),
                );
                bounds.max.0 > 0. || bounds.max.1 > 0.
            })
    }

    fn alert_message_key(&mut self, name: &str) -> bool {
        let Some(id) = self.focus.filter(|id| self.alert_message(*id)).or_else(|| {
            (matches!(
                name,
                "ArrowLeft"
                    | "ArrowRight"
                    | "ArrowUp"
                    | "ArrowDown"
                    | "PageUp"
                    | "PageDown"
                    | "Home"
                    | "End"
            ) && !self.focus.is_some_and(|id| {
                self.host
                    .kernel()
                    .node(id)
                    .is_some_and(|n| n.node_type == NodeType::TextInput)
            }))
            .then(|| self.alert_root())
            .flatten()
        }) else {
            return false;
        };
        self.restore_scroll_anchors();
        let kernel = self.host.kernel();
        let Some(node) = kernel.node(id) else {
            return false;
        };
        let bounds = self.brush.scroll_bounds(
            kernel,
            self.host.content_region(),
            &node,
            None,
            &|id| self.host.presented(id),
            self.host.scaled_presented(),
        );
        let border = node
            .computed_style(exact_kernel::StyleMask::EMPTY)
            .border_widths_in(&kernel.env_of(id));
        // Chrome 151: arrows move 40 CSS px; Page and Space move 87.5% of
        // clientHeight (200 -> 175, 400 -> 350, 669 -> 585, 800 -> 700).
        let page = (node.frame.height - border[0] - border[2]).max(0.) * 0.875;
        let (dx, dy) = match name {
            "ArrowLeft" => (-40., 0.),
            "ArrowRight" => (40., 0.),
            "ArrowUp" => (0., -40.),
            "ArrowDown" => (0., 40.),
            "PageUp" => (0., -page),
            "PageDown" => (0., page),
            " " => (0., if self.modifiers().shift { -page } else { page }),
            "Home" => (0., -bounds.max.1),
            "End" => (0., bounds.max.1),
            _ => return false,
        };
        self.scroll_container_by(id, bounds, dx, dy);
        true
    }

    pub(super) fn alert_key(&mut self, name: &str, code: &str, repeat: bool, now: f64) -> bool {
        let Some(open) = self.dismissible_alert() else {
            return false;
        };
        let (opening, kind) = (open.serial, open.kind);
        // Under a popover the page is live: only Escape is the popover's
        // (its close request); every other key takes the page's own path,
        // shortcuts and Back included.
        if !self.alert_inert() && (name != "Escape" || !self.alert_takes_back()) {
            return false;
        }
        let focus = self
            .focus
            .and_then(|id| self.host.kernel().node(id).map(|n| n.key));
        let (error, prevented) = self.key_event(EventKind::Key, name, code, repeat, now);
        if let Some(error) = error {
            self.host.log(error);
        }
        if prevented
            || !self.alerts.iter().any(|a| a.serial == opening)
            || name != "Escape"
                && self
                    .focus
                    .and_then(|id| self.host.kernel().node(id).map(|n| n.key))
                    != focus
        {
            return true;
        }
        if kind != Kind::Alert {
            if name == "Escape" {
                self.alert_close_request(now);
            } else {
                self.key_default(name, code, repeat, now);
            }
            return true;
        }
        if !matches!(name, "Escape" | "Tab") {
            if let Some(id) = self.focus.filter(|id| {
                self.host
                    .kernel()
                    .node(*id)
                    .is_some_and(|n| n.node_type == NodeType::TextInput)
            }) {
                let chord = self.chord_key(name, code);
                self.field_key(id, chord, now);
                return true;
            }
        }
        if self.alert_message_key(name) {
            return true;
        }
        match name {
            "Escape" => {
                self.alert_close_request(now);
            }
            "Tab" => {
                if let Some(e) = self.move_focus(self.modifiers().shift, now) {
                    self.host.log(e);
                }
            }
            "Enter" | " " => {
                if let Some(id) = self
                    .focus
                    .filter(|id| self.alert_holds(*id) && !self.alert_message(*id))
                {
                    self.invoke(id, now, false);
                }
            }
            _ => {}
        }
        true
    }
    /// Whether a press outside the open box closes it: a modal dialog's only
    /// under `closedby="any"`, a popover's unless it is `manual`.
    pub(super) fn alert_light_dismiss(&self) -> bool {
        let Some(open) = self.dismissible_alert() else {
            return false;
        };
        self.host.kernel().node_by_key(open.key).is_some_and(|n| {
            if open.modal {
                n.props.str(PropId::Closedby) == Some("any")
            } else {
                n.props.str(PropId::Popover) != Some("manual")
            }
        })
    }
    pub(super) fn alert_pointer(&mut self, x: f32, y: f32, now: f64) -> bool {
        let Some(open) = self.dismissible_alert() else {
            return false;
        };
        let (key, modal) = (open.key, open.modal);
        let hit = self.hit(x, y);
        if hit.is_some_and(|id| self.open_holds_key(key, id)) {
            return false;
        }
        // A popover's press outside it reaches the live page: one on its
        // invoker leaves it to the invoker's toggle, any other dismisses it
        // first (HTML's light dismiss), where an absorbed press would need a
        // second one.
        if !modal && hit.is_some_and(|id| self.open_invoker_holds(key, id)) {
            return false;
        }
        if self.alert_light_dismiss() {
            self.alert_close_request(now);
        }
        modal
    }
    /// Every open popover's root and placement, in open order, for the runner's
    /// top layer (structural reads); empty while a modal box is open.
    pub(super) fn alert_popover_frames(&self) -> Vec<exact_runner::geometry::TopLayerFrame> {
        if self.alert_inert() {
            return Vec::new();
        }
        let k = self.host.kernel();
        self.alerts
            .iter()
            .filter(|a| !a.modal)
            .filter_map(|a| Some((k.node_by_key(a.key)?.id, a.placed?, None)))
            .collect()
    }
    /// Whether `id` is inside an open popover (a non-modal box).
    pub(super) fn in_popover(&self, id: ViewId) -> bool {
        !self.alert_inert()
            && self
                .alerts
                .iter()
                .any(|a| !a.modal && self.open_holds_key(a.key, id))
    }
    /// Whether Back would close an open box: not a manual popover's.
    pub(crate) fn alert_takes_back(&self) -> bool {
        self.dismissible_alert().is_some()
    }
    /// Whether `open` is a manual popover: no light dismiss, no close
    /// request, no focus back. Read as its node is now.
    fn manual_popover(&self, open: &Open) -> bool {
        !open.modal
            && (self.host.kernel().node_by_key(open.key))
                .is_some_and(|n| n.props.str(PropId::Popover) == Some("manual"))
    }
    /// The sequential focus order, `(tabindex rank, tree position, view)`
    /// entries already sorted, with an open popover's stops, in their own
    /// order, right after where its invoker sorts, a stop or not (HTML's
    /// popover focus scope). Unchanged with no popover, no invoker, or an
    /// invoker inside the popover (Chromium's rule).
    pub(super) fn alert_tab_order(
        &self,
        mut order: Vec<(i64, usize, ViewId)>,
    ) -> Vec<(i64, usize, ViewId)> {
        for open in &self.alerts {
            if open.modal {
                continue;
            }
            let Some(slot) = self.open_tab_scope(open) else {
                continue;
            };
            let inside: Vec<_> = order
                .iter()
                .copied()
                .filter(|o| self.open_holds_key(open.key, o.2))
                .collect();
            order.retain(|o| !self.open_holds_key(open.key, o.2));
            let after = order.partition_point(|o| (o.0, o.1) <= slot);
            order.splice(after..after, inside);
        }
        order
    }
    fn open_tab_scope(&self, open: &Open) -> Option<(i64, usize)> {
        let invoker = open
            .invoker
            .filter(|i| !self.open_holds_key(open.key, *i))?;
        let at = self.host.preorder().iter().position(|id| *id == invoker)?;
        let rank = (self.host.kernel().node(invoker))
            .and_then(|n| n.props.get(PropId::TabIndex).and_then(|v| v.as_int()))
            .filter(|&i| i > 0)
            .unwrap_or(i64::MAX);
        Some((rank, at))
    }
    /// The invoker's rank and tree position, when it owns a popover focus
    /// scope. A popover without an outside invoker stays in the page's scope.
    pub(super) fn alert_tab_scope(&self) -> Option<(i64, usize)> {
        let open = self.active_alert().filter(|a| !a.modal)?;
        self.open_tab_scope(open)
    }
    /// Whether `id` is inside the open popover's invoker or any button that
    /// targets it, whose press is no light dismiss (HTML): its toggle acts.
    fn open_invoker_holds(&self, key: NodeKey, id: ViewId) -> bool {
        let Some(open) = self.alerts.iter().find(|a| a.key == key) else {
            return false;
        };
        let k = self.host.kernel();
        use exact_kernel::invocation::Action;
        // The button's current target, not what opened it; a programmatic
        // `source` stays its invoker.
        std::iter::successors(k.node(id), |n| n.parent.and_then(|p| k.node(p))).any(|n| {
            open.by_source && Some(n.id) == open.invoker
                || exact_kernel::Invocation::of(k, &n).is_some_and(|i| {
                    i.target == open.key
                        && matches!(i.action, Action::Show | Action::Hide | Action::Toggle)
                })
        })
    }
    /// The agent's `tap` on a node under the open box: a press outside it,
    /// which dismisses it where a person's would. Under a modal box it
    /// presses nothing; under a popover it goes on to the page.
    pub(super) fn alert_outside_tap(&mut self, id: ViewId) -> Option<Result<String, String>> {
        let open = self.dismissible_alert()?;
        let (key, serial, modal) = (open.key, open.serial, open.modal);
        if self.open_holds_key(key, id) || !self.alert_light_dismiss() {
            return None;
        }
        // Under a popover the tap goes on to the live page: its press
        // dismisses it where it lands outside it ([`Self::alert_pointer`]),
        // and a page control the popover covers is not reached.
        if !modal {
            return None;
        }
        self.alert_close_request(self.host.now());
        let dismissed = (!self.alerts.iter().any(|a| a.serial == serial)).then_some(serial);
        Some(Ok(
            serde_json::json!({"tapped": id, "dismissed": dismissed}).to_string(),
        ))
    }
    pub(crate) fn alert_json(&self) -> serde_json::Value {
        let Some(open) = self.active_alert() else {
            return serde_json::Value::Null;
        };
        let Some(id) = self.host.kernel().node_by_key(open.key).map(|n| n.id) else {
            return serde_json::Value::Null;
        };
        let title = open
            .title
            .as_ref()
            .map(|(text, rect)| serde_json::json!({"text":text,"rect":rect}));
        let rows: Vec<_> = self
            .boxes
            .iter()
            .filter(|b| self.open_holds_key(open.key, b.id))
            .map(|b| serde_json::json!({"id":b.id,"rect":b.rect}))
            .collect();
        serde_json::json!({"kind":open.kind.name(), "modal":open.modal, "node":id, "title":title, "rows":rows})
    }
}

#[cfg(test)]
#[path = "alert_input_tests.rs"]
mod input_tests;

#[cfg(test)]
#[path = "alert_popover_tests.rs"]
mod popover_tests;

#[cfg(test)]
#[path = "press_point_tests.rs"]
mod press_point_tests;
