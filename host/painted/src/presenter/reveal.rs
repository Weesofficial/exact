//! The agent's `reveal` (ledger F7, shop F11): before a tap or a type, a node
//! whose middle is out of view is scrolled to the middle of its nearest
//! scroll containers, then of the page — the web's `scrollIntoView` (block
//! centre), as the web host's `navigation.js` asks of the browser. Offsets
//! move as a wheel's do (`wheel_at`), clamped to each container's travel.
//! An app's `scrollIntoView("element-id", block=, inline=)` (minesweeper F3)
//! walks the same containers, aligning by CSSOM View's rules.
use super::*;
use crate::paint::space::mul3;
use crate::placement::inverse;

pub(super) enum Cause {
    InsetAdjustment,
    FieldNavigation,
    /// A focus command, Tab or a remote arrow moved focus (LLP 1115.001.003 D4).
    FocusMove,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Geometry {
    Presented,
    /// An internal preflight walk; never used to route input to an unshown node.
    Current,
}

impl<D: DataSource> Presenter<D> {
    pub(super) fn reveal_before_paint(&mut self) {
        let arrivals = std::mem::take(&mut self.host.flights.reveal);
        let focus = self.focus_reveal.take().filter(|key| {
            self.focus
                .and_then(|id| self.host.kernel().node(id))
                .is_some_and(|n| n.key == *key)
        });
        for key in arrivals.into_iter().chain(focus) {
            let Some(id) = self.host.kernel().node_by_key(key).map(|n| n.id) else {
                continue;
            };
            self.scroll_into_with(id, false, true, false, Geometry::Current, |t, p| {
                (
                    aligned("nearest", t.0, t.0 + t.2, p.0, p.2) - p.0,
                    aligned("nearest", t.1, t.1 + t.3, p.1, p.3) - p.1,
                )
            });
        }
    }
    /// `{"revealed":id,"scrolled":…}`, with the observed middle before and after the request.
    pub fn reveal(&mut self, id: ViewId) -> Result<String, String> {
        // The page under an open box is not scrolled: a tap there dismisses
        // a light-dismiss box where it lands, and is refused under any other.
        if !self.alert_allows(id) {
            return if self.alert_light_dismiss() {
                Ok(format!("{{\"revealed\":{id},\"scrolled\":false}}"))
            } else {
                Err(format!("view {id} is inert under the open surface"))
            };
        }
        // A row of the top layer's open surface is no box of the page's:
        // it is in view in its window (LLP 1115.001 D10). Nor is what a
        // shell's bar stands for (D11): it is in view in the bar.
        if self.surface_row(id) || self.bar_node(id) {
            return Ok(format!("{{\"revealed\":{id},\"scrolled\":false}}"));
        }
        let middle = |b: &PaintedBox| (b.rect.0 + b.rect.2 / 2.0, b.rect.1 + b.rect.3 / 2.0);
        let inside =
            |(x, y): (f32, f32), r: Rect4| x >= r.0 && y >= r.1 && x < r.0 + r.2 && y < r.1 + r.3;
        let b = self
            .box_of(id)
            .ok_or_else(|| format!("no view {id} on screen"))?;
        let from = middle(&b);
        let (vw, vh) = self.display.viewport().unwrap_or(self.viewport);
        // Offsets can move before an attached display acknowledges their new boxes.
        let scrolled = if inside(from, (0.0, 0.0, vw, vh)) && b.clip.is_none_or(|c| inside(from, c))
        {
            // In view, but perhaps under a sticky box of its own scroller: scrolled clear of it, as a person would.
            if !self.clear_of_sticky(id, from) {
                return Ok(format!("{{\"revealed\":{id},\"scrolled\":false}}"));
            }
            true
        } else {
            let moved = self.scroll_into(id, false, true, delta);
            let at = self.box_of(id).map_or(from, |b| middle(&b));
            self.clear_of_sticky(id, at) || moved
        };
        let to = self.box_of(id).map_or(from, |b| middle(&b));
        Ok(format!(
            "{{\"revealed\":{id},\"scrolled\":{},\"from\":[{},{}],\"to\":[{},{}]}}",
            to != from || scrolled,
            num(r2(from.0)),
            num(r2(from.1)),
            num(r2(to.0)),
            num(r2(to.1))
        ))
    }

    /// Scroll `id` by `dy` points, clamped to its travel; whether it moved (the Canvas host's bench driver's, and a
    /// tap's clear of a sticky box).
    pub(crate) fn scroll_by(&mut self, id: ViewId, dy: f32) -> bool {
        self.restore_scroll_anchors();
        let kernel = self.host.kernel();
        let Some(node) = kernel.node(id) else {
            return false;
        };
        let bounds = self.display.bounds(kernel, id).unwrap_or_else(|| {
            let limits = self.collection_scroll_limits();
            self.brush.scroll_bounds(
                kernel,
                self.host.content_region(),
                &node,
                limits.get(&id).copied(),
                &|id| self.host.presented(id),
                self.host.scaled_presented(),
            )
        });
        let off = self.scroll.get(&id).copied().unwrap_or((0.0, 0.0));
        let ny = (off.1 + dy).clamp(0.0, bounds.max.1.max(0.0));
        let moved = self.anchor_input(id, off, dy, (off.0, ny));
        if ny == off.1 && moved.is_none_or(|dy| dy == 0.) {
            return false;
        }
        self.scroll.insert(id, (off.0, ny));
        self.scroll_end_input(id, off, Completion::Instant);
        self.dirty = true;
        self.collection_scroll_input(id, off);
        self.scroll_timelines();
        if let Some(error) = self.refresh_transform_geometry() {
            self.host.log(error);
        }
        true
    }

    /// A target whose middle (`at`) a sticky box of its own scroller covers, as the tap's own hit test finds it (the
    /// design tool's edit dock; theme2's 14:49 ruling): that scroller (or the page) scrolled so the middle lands in the
    /// band of its port the box leaves. Never a box that holds the target, nor one of another scroller or the top
    /// layer, which no scroll takes away: the tap still refuses there. Whether it scrolled.
    fn clear_of_sticky(&mut self, id: ViewId, at: (f32, f32)) -> bool {
        // (An open surface of the top layer, a popover or an alert, is over the page: no scroll clears it.)
        if self.surface_open() || self.alert_inert() {
            return false;
        }
        let Some((cover, scroller)) = self.sticky_at(id, at) else {
            return false;
        };
        let (_, vh) = self.display.viewport().unwrap_or(self.viewport);
        // The port, what of it the window shows (the page's own, for the root).
        let is_root = self
            .host
            .kernel()
            .node(scroller)
            .is_some_and(|n| n.parent.is_none());
        let port = if is_root { None } else { self.box_of(scroller) }.map_or((0.0, vh), |b| {
            (b.rect.1.max(0.0), (b.rect.1 + b.rect.3).min(vh))
        });
        let (mut top, mut bottom) = port;
        let mid = (top + bottom) / 2.0;
        // Less each cover: the band above one whose middle is in the port's lower half, below one in its upper; its
        // middle hit-tested again, a second box there (a header across from a dock) narrows it too.
        let mut next = Some(cover);
        for _ in 0..4 {
            let Some(c) = next.and_then(|c| self.box_of(c)) else {
                break;
            };
            if c.rect.1 + c.rect.3 / 2.0 > mid {
                bottom = bottom.min(c.rect.1);
            } else {
                top = top.max(c.rect.1 + c.rect.3);
            }
            if bottom <= top {
                return false;
            }
            next = self
                .sticky_at(id, (at.0, (top + bottom) / 2.0))
                .filter(|&(_, s)| s == scroller)
                .map(|(c, _)| c);
        }
        let dy = at.1 - (top + bottom) / 2.0;
        // (A root that scrolls itself moves by its own offset; one that doesn't, by the page's.)
        self.scroll_by(scroller, dy) || (is_root && self.scroll_page_by(dy))
    }

    /// The page scrolled by `dy` points, within its travel, as `scroll_into`'s page step: whether it moved.
    fn scroll_page_by(&mut self, dy: f32) -> bool {
        let (vw, vh) = self.display.viewport().unwrap_or(self.viewport);
        let doc = self.document();
        let max = ((doc.0 - vw).max(0.0), (doc.1 - vh).max(0.0));
        let next = (self.page.0, (self.page.1 + dy).clamp(0.0, max.1));
        let moved = self.anchor_input(PAGE, self.page, dy, next);
        if next == self.page && moved.is_none_or(|dy| dy == 0.) {
            return false;
        }
        self.page = next;
        self.dirty = true;
        if let Some(error) = self.refresh_transform_geometry() {
            self.host.log(error);
        }
        true
    }

    /// The sticky or fixed box a hit at `at` lands in, and its scroller, holding
    /// `id`; none for a hit on `id` itself, a box holding it, or one of the top layer.
    fn sticky_at(&mut self, id: ViewId, at: (f32, f32)) -> Option<(ViewId, ViewId)> {
        let hit = self.hit(at.0, at.1)?;
        if hit == id || self.is_inside(hit, id) {
            return None;
        }
        let kernel = self.host.kernel();
        let mut cover = Some(hit);
        let scroller = loop {
            let node = kernel.node(cover?)?;
            if node.layout_position() == exact_kernel::PositionType::Sticky {
                break kernel.sticky_constraint(node.key)?.scroller;
            }
            if node.layout_position() == exact_kernel::PositionType::Fixed
                && node.props.str(PropId::Popover).is_none()
            {
                let cb = match node.fixed_containing_block()? {
                    exact_kernel::FixedContainingBlock::Viewport => None,
                    exact_kernel::FixedContainingBlock::Block(b)
                    | exact_kernel::FixedContainingBlock::Ancestor(b) => Some(b),
                };
                if cb.is_some_and(|b| !self.is_inside(id, b)) {
                    return None;
                }
                let mut cur = kernel.node(id)?.parent;
                let mut found = None;
                let mut root = None;
                while let Some(a) = cur {
                    if cb == Some(a) {
                        break;
                    }
                    let an = kernel.node(a)?;
                    if an.parent.is_none() {
                        root = Some(a);
                    }
                    let (ox, oy) = effective_overflow(&an);
                    if matches!(ox, Overflow::Scroll | Overflow::Auto)
                        || matches!(oy, Overflow::Scroll | Overflow::Auto)
                    {
                        found = Some(a);
                        break;
                    }
                    cur = an.parent;
                }
                break found.or(root)?;
            }
            cover = node.parent;
        };
        let cover = cover?;
        (!self.is_inside(id, cover) && self.is_inside(id, scroller)).then_some((cover, scroller))
    }

    /// An app's `scrollIntoView("element-id", block=, inline=, behavior=)`:
    /// the node with that HTML `id`, aligned in each scroll container above
    /// it, then the page, gliding there unless it lands at once (`glide.rs`).
    pub(super) fn scroll_element_into_view(&mut self, args: &[exact_plan::Value]) {
        // The author's scroll wins over a fragment's, held or still armed.
        self.fragment_anchor = None;
        self.fragment_armed = None;
        let text = |i: usize| args.get(i).and_then(exact_plan::Value::as_str);
        let name = text(0).unwrap_or_default();
        let kernel = self.host.kernel();
        let Some(id) = kernel
            .find_by_id(name)
            .first()
            .and_then(|key| kernel.node_by_key(*key))
            .map(|n| n.id)
        else {
            self.host.log(format!(
                "scrollIntoView \"{name}\" refused: no live node with that id"
            ));
            return;
        };
        let (block, inline) = (text(1).unwrap_or("start"), text(2).unwrap_or("nearest"));
        let glide = self.reveal_glides(text(3));
        self.scroll_into_with(id, true, true, glide, Geometry::Presented, |t, p| {
            (
                aligned(inline, t.0, t.0 + t.2, p.0, p.2) - p.0,
                aligned(block, t.1, t.1 + t.3, p.1, p.3) - p.1,
            )
        });
    }

    /// The runner's `scrollToFragment(visit, fragment, activation)`, once a
    /// route's data has arrived (LLP 1153 D5): the node with that HTML `id`
    /// in the visit's own route (a route beneath may hold the same id) at
    /// the start of each scroll container above it, as `scrollIntoView` with
    /// `block="start"`, then the starting point of the next Tab, and held
    /// there while the pictures load (`hold_fragment`); `top`, or no such
    /// node, the route's scrollers at their tops and the route's start in
    /// view. A scroll by the person since the router change that made the
    /// activation arrived cancels it.
    pub(super) fn scroll_to_fragment(&mut self, args: &[exact_plan::Value]) {
        let visit = args.first().and_then(exact_plan::Value::as_number);
        let fragment = args
            .get(1)
            .and_then(exact_plan::Value::as_str)
            .unwrap_or_default();
        let activation = args.get(2).and_then(exact_plan::Value::as_number);
        // The activation this command makes, armed when its router change
        // arrived; taken once. One armed before and not now was taken or
        // superseded: it leaves the current hold and scroll alone.
        let armed = self
            .fragment_armed
            .filter(|(a, _)| Some(*a as f64) == activation);
        if armed.is_none() && activation.is_some_and(|a| a > 0. && a <= self.fragment_seen as f64) {
            return;
        }
        self.fragment_anchor = None;
        if armed.is_some() {
            self.fragment_armed = None;
        }
        if armed.is_some_and(|(_, scrolls)| scrolls != self.person_scrolls) {
            self.host.log(format!(
                "fragment #{fragment}: the person scrolled first; the route stays where it is"
            ));
            return;
        }
        let key = visit.map(|v| format!("{v}")).unwrap_or_default();
        let kernel = self.host.kernel();
        let Some(route) = kernel
            .preorder_where(&self.host.roots(), |_, props| {
                props.str(PropId::NavigationKey) == Some(key.as_str())
                    && props.str(PropId::NavigationBack).is_none()
            })
            .first()
            .copied()
        else {
            self.host.log(format!(
                "fragment #{fragment}: no route of visit {key} is on the screen"
            ));
            return;
        };
        let id = exact_route::fragment_id(fragment);
        let target = [Some(fragment), id.as_deref()]
            .into_iter()
            .flatten()
            .filter(|name| !name.is_empty())
            .find_map(|name| {
                (kernel.find_by_id(name).into_iter())
                    .filter_map(|key| kernel.node_by_key(key).map(|n| n.id))
                    .find(|n| self.is_inside(*n, route))
            });
        if let Some(target) = target {
            self.scroll_into(target, true, true, at_start);
            self.fragment_anchor = self
                .images
                .pending()
                .then_some((target, self.person_scrolls));
            // HTML moves the sequential focus navigation starting point to
            // the target; a focus elsewhere would take the next Tab instead.
            self.blur();
            self.focus_start = Some(target);
            return;
        }
        if !fragment.is_empty() && !id.is_some_and(|id| id.eq_ignore_ascii_case("top")) {
            self.host.log(format!("fragment #{fragment}: no element in the route of visit {key} has that id; the route goes to its top"));
        }
        if fragment.is_empty() {
            return self.open_arrived(route);
        }
        let scrolled: Vec<_> = (self.scroll.iter())
            .filter(|(id, off)| {
                **off != (0.0, 0.0) && (**id == route || self.is_inside(**id, route))
            })
            .map(|(id, off)| (*id, *off))
            .collect();
        for (id, off) in scrolled {
            self.scroll.insert(id, (0.0, 0.0));
            self.scroll_end_input(id, off, Completion::Instant);
            self.collection_scroll_input(id, off);
            self.dirty = true;
        }
        // The scrollers that present the route, the page's among them.
        self.scroll_into(route, true, true, at_start);
    }

    /// @ref LLP 1153 D5.1 — no fragment: each scroller in the route starts
    /// over, at the offsets its `scrollTop` and `scrollLeft` give, the end of
    /// a list that opens there, else its start; one under
    /// `scroll-restoration="manual"` stays where it is.
    fn open_arrived(&mut self, route: ViewId) {
        let limits = self.collection_scroll_limits();
        let kernel = self.host.kernel();
        let scrolls = |o| matches!(o, Overflow::Scroll | Overflow::Auto);
        let opening: Vec<_> = (kernel.preorder_where(&[route], |_, props| {
            props.str(PropId::ScrollRestoration) != Some("manual")
        }))
        .into_iter()
        .filter_map(|id| {
            let node = kernel.node(id)?;
            let (x, y) = effective_overflow(&node);
            if !scrolls(x) && !scrolls(y) {
                return None;
            }
            let bounds = self.display.bounds(kernel, id).unwrap_or_else(|| {
                self.brush.scroll_bounds(
                    kernel,
                    self.host.content_region(),
                    &node,
                    limits.get(&id).copied(),
                    &|id| self.host.presented(id),
                    self.host.scaled_presented(),
                )
            });
            let (min_x, rx, ry) = (bounds.min.0, bounds.max.0, bounds.max.1);
            let authored = |p| {
                (node.props.get(p))
                    .and_then(exact_kernel::PropValue::as_float)
                    .filter(|n| n.is_finite())
                    .unwrap_or(0.) as f32
            };
            let at = if node.props.str(PropId::ScrollStart) == Some("end") {
                (self.scroll_of(id).0, ry)
            } else {
                (
                    authored(PropId::ScrollLeft).clamp(min_x, rx),
                    authored(PropId::ScrollTop).clamp(0., ry),
                )
            };
            Some((id, at))
        })
        .collect();
        for (id, at) in opening {
            let before = self.scroll_of(id);
            if before == at {
                continue;
            }
            self.scroll.insert(id, at);
            self.scroll_end_input(id, before, Completion::Instant);
            self.collection_scroll_input(id, before);
            self.dirty = true;
        }
        self.scroll_into(route, true, true, at_start);
    }

    /// While the route's pictures load, the fragment's target stays at the
    /// start of its scrollers, as a browser holds its fragment in view while
    /// its document loads, until the person scrolls; whether it moved.
    pub(crate) fn hold_fragment(&mut self) -> bool {
        let Some((target, scrolls)) = self.fragment_anchor else {
            return false;
        };
        if scrolls != self.person_scrolls || self.host.kernel().node(target).is_none() {
            self.fragment_anchor = None;
            return false;
        }
        let (page, scroll) = (self.page, self.scroll.clone());
        self.scroll_into(target, true, true, at_start);
        if !self.images.pending() {
            self.fragment_anchor = None;
        }
        self.page != page || self.scroll != scroll
    }

    /// An app's `scrollBy("element-id", x, y)`: that scroll container moves
    /// by the pixels given, clamped to its travel, as the web's
    /// `Element.scrollBy`; an element that does not scroll does not move.
    pub(super) fn scroll_element_by(&mut self, args: &[exact_plan::Value]) {
        self.restore_scroll_anchors();
        self.fragment_anchor = None;
        let name = args
            .first()
            .and_then(exact_plan::Value::as_str)
            .unwrap_or_default();
        let by = |i: usize| {
            args.get(i)
                .and_then(exact_plan::Value::as_number)
                .unwrap_or(0.0) as f32
        };
        let collection_limits = self.collection_scroll_limits();
        let kernel = self.host.kernel();
        let Some(node) = kernel
            .find_by_id(name)
            .first()
            .and_then(|key| kernel.node_by_key(*key))
        else {
            self.host.log(format!(
                "scrollBy \"{name}\" refused: no live node with that id"
            ));
            return;
        };
        let id = node.id;
        let bounds = self.display.bounds(kernel, id).unwrap_or_else(|| {
            self.brush.scroll_bounds(
                kernel,
                self.host.content_region(),
                &node,
                collection_limits.get(&id).copied(),
                &|id| self.host.presented(id),
                self.host.scaled_presented(),
            )
        });
        let scrolls = |o| matches!(o, Overflow::Scroll | Overflow::Auto);
        let (ox, oy) = bounds.axes;
        let dx = if self
            .brush
            .field_text
            .get(&id)
            .is_some_and(|field| field.scrolls_from_right())
        {
            -by(1)
        } else {
            by(1)
        };
        let off = self.scroll.get(&id).copied().unwrap_or((0.0, 0.0));
        let next = (
            if scrolls(ox) {
                (off.0 + dx).clamp(bounds.min.0, bounds.max.0)
            } else {
                off.0
            },
            if scrolls(oy) {
                (off.1 + by(2)).clamp(bounds.min.1, bounds.max.1)
            } else {
                off.1
            },
        );
        let moved = self.anchor_input(id, off, if scrolls(oy) { by(2) } else { 0. }, next);
        if next != off || moved.is_some_and(|dy| dy != 0.) {
            self.scroll.insert(id, next);
            self.scroll_end_input(id, off, Completion::Instant);
            self.dirty = true;
            self.collection_scroll_input(id, off);
        }
    }

    /// Move each scroll container above `id`, then the page, only as far as
    /// it must to show the field: `scrollIntoView` with `nearest` on both axes.
    pub(super) fn keep_in_view(&mut self, id: ViewId, cause: Cause) {
        self.scroll_into(
            id,
            false,
            matches!(cause, Cause::FieldNavigation | Cause::FocusMove),
            |t, p| {
                (
                    aligned("nearest", t.0, t.0 + t.2, p.0, p.2) - p.0,
                    aligned("nearest", t.1, t.1 + t.3, p.1, p.3) - p.1,
                )
            },
        );
    }

    /// Each scroll container above `id`, innermost first, then the page,
    /// moves by what `by(target, port)` asks in its scroll coordinates, clamped
    /// to its travel. Returns whether any offset moved.
    fn scroll_into(
        &mut self,
        id: ViewId,
        spacing: bool,
        completion: bool,
        by: impl Fn(Rect4, Rect4) -> (f32, f32),
    ) -> bool {
        self.scroll_into_with(id, spacing, completion, false, Geometry::Presented, by)
    }

    /// [`Self::scroll_into`], each move a glide when `glide` says so: the
    /// destinations are found as for a jump, then each port is put back
    /// where it was and glides there from it.
    fn scroll_into_with(
        &mut self,
        id: ViewId,
        spacing: bool,
        completion: bool,
        glide: bool,
        geometry: Geometry,
        by: impl Fn(Rect4, Rect4) -> (f32, f32),
    ) -> bool {
        self.restore_scroll_anchors();
        let mut glides = Vec::new();
        if self.reveal_box(id, geometry).is_none() {
            return false;
        }
        let mut scrolled = false;
        let (vw, vh) = if geometry == Geometry::Current {
            self.viewport
        } else {
            self.display.viewport().unwrap_or(self.viewport)
        };
        // The scroll containers above it, innermost first, with their axes and travel.
        let mut scrollers = Vec::new();
        let collection_limits = self.collection_scroll_limits();
        let kernel = self.host.kernel();
        let margin = kernel
            .node(id)
            .map(|n| {
                let r = &n.style.rare;
                [
                    r.scroll_margin_top.clone(),
                    r.scroll_margin_right.clone(),
                    r.scroll_margin_bottom.clone(),
                    r.scroll_margin_left.clone(),
                ]
                .map(|d| d.at_basis(&kernel.env_of(n.id), 0.0))
            })
            .unwrap_or([0.0; 4]);
        let mut at = self.reveal_parent(id, geometry);
        while let Some(a) = at {
            let Some(node) = kernel.node(a) else { break };
            let bounds = (geometry == Geometry::Presented)
                .then(|| self.display.bounds(kernel, a))
                .flatten()
                .unwrap_or_else(|| {
                    self.brush.scroll_bounds(
                        kernel,
                        self.host.content_region(),
                        &node,
                        collection_limits.get(&a).copied(),
                        &|id| self.host.presented(id),
                        self.host.scaled_presented(),
                    )
                });
            // `auto` scrolls as `scroll` does (a `scroll`'s default, `wheel_at`).
            let scrolls = |o| matches!(o, Overflow::Scroll | Overflow::Auto);
            let (ox, oy) = bounds.axes;
            if scrolls(ox) || scrolls(oy) {
                let r = &node.style.rare;
                let padding = [
                    r.scroll_padding_top.clone(),
                    r.scroll_padding_right.clone(),
                    r.scroll_padding_bottom.clone(),
                    r.scroll_padding_left.clone(),
                ];
                scrollers.push((
                    a,
                    scrolls(ox),
                    scrolls(oy),
                    bounds.min,
                    bounds.max,
                    padding,
                    node.style.border_widths(),
                ));
            }
            if self.is_alert_root(a) {
                break;
            }
            at = self.reveal_parent(a, geometry);
        }
        for (a, sx, sy, min, max, padding, borders) in scrollers {
            let (Some((target_map, target)), Some((port_map, port))) = (
                self.reveal_geometry(id, geometry),
                self.reveal_geometry(a, geometry),
            ) else {
                continue;
            };
            let Some(to_port) = inverse(port_map) else {
                continue;
            };
            let Some(target) = target.scroll_bounds(&mul3(&to_port, &target_map)) else {
                continue;
            };
            let port = inset(self.brush.split_port(a, port.scroll_rect()), borders);
            // A claimed scroller aligns what it reveals in its clear region, its reached port less its insets (D14). This
            // geometry places content at the CSS offset, which under the claim lies `insets - reach` below where it is
            // painted, so the region begins at the port's laid-out start and is as long as the clear region.
            let port = match self.host.presented(a).scroll {
                Some(c) => {
                    let [t, r, b, l] = std::array::from_fn(|i| c.insets[i] - c.reach[i]);
                    inset(port, [0.0, l + r, t + b, 0.0])
                }
                None => port,
            };
            let basis = [port.3, port.2, port.3, port.2];
            let padding = std::array::from_fn(|i| {
                padding[i]
                    .at_basis(&self.host.kernel().env_of(a), basis[i])
                    .max(0.0)
            });
            let off = self.scroll.get(&a).copied().unwrap_or((0.0, 0.0));
            let (area, port) = if spacing {
                (inset(target, margin.map(|n| -n)), inset(port, padding))
            } else {
                (target, port)
            };
            let (dx, dy) = by(area, port);
            let next = (
                if sx {
                    (off.0 + dx).clamp(min.0, max.0)
                } else {
                    off.0
                },
                if sy {
                    (off.1 + dy).clamp(min.1, max.1)
                } else {
                    off.1
                },
            );
            // A new request, or a jump, replaces a glide under way.
            self.stop_glide(a);
            if glide {
                if next != off {
                    scrolled = true;
                    self.scroll.insert(a, next);
                    glides.push((a, off, next));
                }
                continue;
            }
            let moved = self.anchor_input(a, off, if sy { dy } else { 0. }, next);
            if next != off || moved.is_some_and(|dy| dy != 0.) {
                scrolled = true;
                self.scroll.insert(a, next);
                if completion {
                    self.scroll_end_input(a, off, Completion::Instant);
                }
                self.dirty = true;
                self.collection_scroll_input(a, off);
            }
        }
        // The page under an open box does not move; the scrollers above
        // still glide (below).
        let page = (!self.alert_inert())
            .then(|| self.reveal_rect(id, geometry))
            .flatten();
        if let Some(target) = page {
            let doc = if geometry == Geometry::Current {
                self.live_document()
            } else {
                self.document()
            };
            let max = ((doc.0 - vw).max(0.0), (doc.1 - vh).max(0.0));
            let target = if spacing {
                inset(target, margin.map(|n| -n))
            } else {
                target
            };
            let (dx, dy) = by(target, (0.0, 0.0, vw, vh));
            let next = (
                (self.page.0 + dx).clamp(0.0, max.0),
                (self.page.1 + dy).clamp(0.0, max.1),
            );
            self.stop_glide(PAGE);
            if glide {
                if next != self.page {
                    scrolled = true;
                    glides.push((PAGE, self.page, next));
                }
            } else {
                let moved = self.anchor_input(PAGE, self.page, dy, next);
                if next != self.page || moved.is_some_and(|dy| dy != 0.) {
                    scrolled = true;
                    self.page = next;
                    self.dirty = true;
                }
            }
        }
        // Each container's port back where it was, to glide from there.
        for (a, from, to) in glides {
            if a != PAGE {
                self.scroll.insert(a, from);
            }
            self.begin_glide(a, from, to);
        }
        if let Some(error) = self.refresh_transform_geometry() {
            self.host.log(error);
        }
        scrolled
    }

    /// Geometry for a new scroll intent, projected through offsets already queued
    /// by earlier input. Hit testing keeps the acknowledged picture.
    fn reveal_rect(&mut self, id: ViewId, geometry: Geometry) -> Option<Rect4> {
        let (mapping, b) = self.reveal_geometry(id, geometry)?;
        b.scroll_bounds(&mapping)
    }

    pub(super) fn reveal_box(&mut self, id: ViewId, geometry: Geometry) -> Option<PaintedBox> {
        match geometry {
            Geometry::Presented => self.box_of(id),
            Geometry::Current => self
                .boxes
                .iter()
                .find(|b| b.id == id)
                .cloned()
                .or_else(|| self.inline_box(id)),
        }
    }

    fn reveal_parent(&self, id: ViewId, geometry: Geometry) -> Option<ViewId> {
        match geometry {
            Geometry::Presented => self.scroll_parent(id),
            Geometry::Current => self.geometry_parent(id),
        }
    }

    fn reveal_geometry(
        &mut self,
        id: ViewId,
        geometry: Geometry,
    ) -> Option<([f32; 9], PaintedBox)> {
        let b = self.reveal_box(id, geometry)?;
        let mut mapping = b.scroll_mapping()?;
        let page = self.boxes_page;
        let mut page_shift = (page.0 - self.page.0, page.1 - self.page.1);
        let mut at = self.reveal_parent(id, geometry);
        while let Some(a) = at {
            at = self.reveal_parent(a, geometry);
            let Some(scroller) = self.reveal_box(a, geometry) else {
                continue;
            };
            if let Some(before) = scroller.scroll {
                let after = self.scroll_of(a);
                if before != after {
                    mapping = self.reveal_shift(
                        id,
                        a,
                        mapping,
                        scroller.scroll_mapping()?,
                        (before, after),
                        geometry,
                    )?;
                }
            } else if at.is_none() && page != self.page {
                mapping =
                    self.reveal_shift(id, a, mapping, IDENTITY, (page, self.page), geometry)?;
                page_shift = (0., 0.);
            }
        }
        mapping = shifted(mapping, IDENTITY, page_shift)?;
        Some((mapping, b))
    }

    fn reveal_shift(
        &mut self,
        id: ViewId,
        scroller: ViewId,
        mut mapping: [f32; 9],
        space: [f32; 9],
        (before, after): ((f32, f32), (f32, f32)),
        geometry: Geometry,
    ) -> Option<[f32; 9]> {
        let mut at = Some(id);
        while let Some(id) = at.filter(|id| *id != scroller) {
            let kernel = self.host.kernel();
            let constraint = kernel
                .node(id)
                .and_then(|n| kernel.sticky_constraint(n.key));
            at = self.reveal_parent(id, geometry);
            if let Some(c) = constraint.filter(|c| c.scroller == scroller) {
                let old = c.offset(before);
                let new = c.offset(after);
                // Sticky placement precedes the box's own transform in the painter.
                let parent = at
                    .and_then(|parent| self.reveal_box(parent, geometry))
                    .map_or(Some(IDENTITY), |b| b.scroll_mapping())?;
                mapping = shifted(mapping, parent, (new.0 - old.0, new.1 - old.1))?;
            }
        }
        shifted(mapping, space, (before.0 - after.0, before.1 - after.1))
    }
}

const IDENTITY: [f32; 9] = [1., 0., 0., 0., 1., 0., 0., 0., 1.];

/// Move in the scroller's plane, then return to the viewport, retaining perspective.
fn shifted(mapping: [f32; 9], space: [f32; 9], (x, y): (f32, f32)) -> Option<[f32; 9]> {
    if x == 0. && y == 0. {
        return Some(mapping);
    }
    let translation = [1., 0., x, 0., 1., y, 0., 0., 1.];
    Some(mul3(
        &space,
        &mul3(&translation, &mul3(&inverse(space)?, &mapping)),
    ))
}

/// How far a port's offset moves to show `target`'s middle, as the web's
/// `scrollIntoView({block: "center", inline: "nearest"})`: down, to its
/// middle; across, only as far as its box takes. Zero on an axis whose
/// middle is in the port already.
fn delta(target: Rect4, port: Rect4) -> (f32, f32) {
    let (mx, my) = (target.0 + target.2 / 2.0, target.1 + target.3 / 2.0);
    let dx = if mx < port.0 {
        target.0 - port.0
    } else if mx >= port.0 + port.2 {
        target.0 + target.2 - (port.0 + port.2)
    } else {
        0.0
    };
    let dy = if my < port.1 || my >= port.1 + port.3 {
        my - (port.1 + port.3 / 2.0)
    } else {
        0.0
    };
    (dx, dy)
}

/// Where a port starting at `p0`, `size` long, goes on one axis to align the
/// target `t0..t1` by CSS's `start`, `center`, `end` or `nearest` (CSSOM
/// View, "scroll an element into view"), before clamping.
fn aligned(align: &str, t0: f32, t1: f32, p0: f32, size: f32) -> f32 {
    let (p1, length) = (p0 + size, t1 - t0);
    match align {
        "start" => t0,
        "end" => t1 - size,
        "center" => (t0 + t1) / 2.0 - size / 2.0,
        // Nothing when it shows whole or covers the port; else the edge it
        // is past, or the far one when it is larger than the port.
        _ if (t0 >= p0 && t1 <= p1) || (t0 < p0 && t1 > p1) => p0,
        _ if (t0 < p0 && length <= size) || (t1 > p1 && length > size) => t0,
        _ => t1 - size,
    }
}

fn inset(rect: Rect4, [top, right, bottom, left]: [f32; 4]) -> Rect4 {
    (
        rect.0 + left,
        rect.1 + top,
        (rect.2 - left - right).max(0.0),
        (rect.3 - top - bottom).max(0.0),
    )
}

/// `scrollIntoView`'s `block="start"`, `inline="nearest"`: the offsets that
/// put the target `t` at the start of the port `p`.
fn at_start(t: Rect4, p: Rect4) -> (f32, f32) {
    (
        aligned("nearest", t.0, t.0 + t.2, p.0, p.2) - p.0,
        aligned("start", t.1, t.1 + t.3, p.1, p.3) - p.1,
    )
}

#[cfg(test)]
#[path = "fragment_tests.rs"]
mod fragment_tests;
