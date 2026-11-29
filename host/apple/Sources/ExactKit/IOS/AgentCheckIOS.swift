// `check` on UIKit (LLP 1116.003 D8): what the presented screen shows, as
// observations the driver judges (scripts/agent-check.mjs) — each view's box
// in the window, a paragraph's text, ink and type and whether it fits its box
// or a clip cuts it, a control and who sized it (UIKit's own controls at
// their own size are the platform's), what a finger at its middle reaches at
// rest (a bar, the keyboard, a sheet, a system alert, another node) and whether a scroller
// could move it clear, a filled box's fill and edge, how far a view runs
// past the viewport's sides, and a percentage width its own padding pushes
// past its parent (LLP 1116.009 D5). UIKit's own labels (a native button's title, a
// segment's, a list cell's) are text too. Read from the view tree, never a
// second model; the background under a text is the nearest fill painted
// under it (LLP 1116.006 D5), else the driver's, from a capture of the
// window, taken at rest (`settleMotion`, AgentMotionIOS.swift).
#if os(iOS) || os(tvOS)
import UIKit

extension Agent {
    func check(_ req: [String: Any]) -> [String: Any] {
        finishCheckPicture()
        if req["release"] as? Bool == true { return [:] }
        let startCheckEpoch = checkEpoch
        let holding = req["capture"] as? Bool == true
        setPictureHold(true)
        if holding {
            let prepared = preparePicture(req)
            guard checkEpoch == startCheckEpoch, prepared.generation == session.generation else {
                finishCheckPicture()
                return ["stale": true, "error": "check: interrupted during preparation"]
            }
            checkPicture = prepared
            CATransaction.flush()
        } else {
            _ = settleForPicture()
            settleMotion()
        }
        presenter.menus.beginCheck()
        defer { if !holding { finishCheckPicture() } }
        let vp = presenter.viewport
        guard let win = vp.window else { finishCheckPicture(); return ["error": "check: the app has no window yet"] }
        win.updateTraitsIfNeeded()
        // What lies over a view is what a finger at its middle lands on, not the cell's widening of its field's
        // target: a touch a grouped row leaves to no control falls to the row's field, which covers nothing the
        // row draws (LLP 1116.009 D5).
        let falls = NodeView.touchFallsToCellField
        NodeView.touchFallsToCellField = false
        defer { NodeView.touchFallsToCellField = falls }
        let port = vp.convert(vp.bounds, to: nil).intersection(win.bounds)
        var controller = win.rootViewController
        var alert: UIAlertController?
        while let current = controller {
            if let presented = current as? UIAlertController { alert = presented }
            controller = current.presentedViewController
        }
        // While a sheet is up, it is what is presented; the screen under it is not.
        let scope: UIView = presenter.modals.coordinateView ?? win
        // A dialog's sheet, and a popover over it, can be above a route's sheet and outside it.
        let roots = [scope] + presenter.presentations().filter { !$0.isDescendant(of: scope) && !presenter.modals.inertBehind($0) }
        let keyboard = keyboardTopForCheck()
        let r2 = { (v: CGFloat) in Agent.r2(v) }
        // The bars drawn over the content: what lies under one, scrolled there, is covered, not presented (LLP 1116.007 D3.8).
        var bars: [(view: UIView, box: CGRect, top: Bool)] = []
        func findBars(_ v: UIView) {
            guard !v.isHidden, v.alpha > 0.01 else { return }
            // A floating bar's glass lies over part of the screen's width, and cuts nothing beside it; what it covers,
            // `cover` judges by its glass. One whose glass is not found is searched for the bars it holds.
            if Agent.isFloatingBar(v) { if !Agent.glass(in: v).isEmpty { return } }
            else if Agent.isBar(v) { let b = v.convert(v.bounds, to: nil); if b.intersects(port) { bars.append((v, b, b.midY < port.midY)) }; return }
            for s in v.subviews { findBars(s) }
        }
        roots.forEach(findBars)
        var items: [[String: Any]] = []
        // A menu UIKit presents to a person, which the system places, sizes and scrolls, is not the page: the painted
        // stand-in the agent drives is left unjudged, and named as advice.
        #if os(iOS)
        let platformMenus = presenter.menus.platformMenus
        #else
        let platformMenus: [(popover: NodeView, context: Bool)] = []
        #endif
        let unjudged = Set(platformMenus.map { ObjectIdentifier($0.popover) })
        func inPlatformMenu(_ v: UIView) -> Bool { sequence(first: v, next: \.superview).contains { unjudged.contains(ObjectIdentifier($0)) } }

        func rgba(_ c: [Double]?) -> [Double]? {
            guard let c, c.count >= 4, c[3] > 0 else { return nil }
            return [c[0].rounded(), c[1].rounded(), c[2].rounded(), Double(r2(CGFloat(c[3] / 255)))]
        }
        func rgba(_ color: UIColor, traits: UITraitCollection) -> [Double]? {
            var r: CGFloat = 0, g: CGFloat = 0, b: CGFloat = 0, a: CGFloat = 0
            guard color.resolvedColor(with: traits).getRed(&r, green: &g, blue: &b, alpha: &a), a > 0 else { return nil }
            return [Double(min(max(r, 0), 1) * 255).rounded(), Double(min(max(g, 0), 1) * 255).rounded(), Double(min(max(b, 0), 1) * 255).rounded(), Double(r2(a))]
        }
        func rect(_ b: CGRect) -> [String: Any] { ["x": r2(b.minX), "y": r2(b.minY), "w": r2(b.width), "h": r2(b.height)] }
        /// A node above `v` that sticks or stays put (`position: sticky|fixed`), below `upTo`.
        func pinned(_ v: UIView, upTo: UIView) -> Bool {
            var at: UIView? = v
            while let cur = at, cur !== upTo {
                if let n = cur as? NodeView, ["sticky", "fixed"].contains(n.style["position"]?.string ?? "") { return true }
                at = cur.superview
            }
            return false
        }
        /// Whether `hit` moves with `sv`'s content: inside it, in a node or a cell, and not stuck in place. A
        /// scroller's own views (its edge effect, its indicators) stay where the scroller is.
        func movesWith(_ hit: UIView, _ sv: UIScrollView) -> Bool {
            guard hit.isDescendant(of: sv), !pinned(hit, upTo: sv) else { return false }
            var at: UIView? = hit
            while let cur = at, cur !== sv {
                if cur is NodeView || cur is UICollectionReusableView { return true }
                at = cur.superview
            }
            return false
        }
        /// Whether a scroller holding `v` could move it `by` points away from the side `above` names: one `hit`
        /// does not move with, with that much room to scroll.
        func reachable(_ v: UIView, hit: UIView?, above: Bool, by: CGFloat = 0, across: Bool = false) -> Bool {
            var at = v.superview
            while let cur = at {
                if let sv = cur as? UIScrollView, sv.isScrollEnabled, !sv.isHidden, !(hit.map { movesWith($0, sv) } ?? false) {
                    let i = sv.adjustedContentInset, now = across ? sv.contentOffset.x : sv.contentOffset.y, start = across ? -i.left : -i.top
                    let end = max(start, across ? sv.contentSize.width + i.right - sv.bounds.width : sv.contentSize.height + i.bottom - sv.bounds.height)
                    let room = max(0.5, by)
                    if above ? now > start + room : now < end - room { return true }
                }
                at = cur.superview
            }
            return false
        }
        // The views that hold a safe area (a route's, a pane's, a sheet's, the session's own), each with its area in the
        // window; an item names its own by its place here.
        var owners: [(view: UIView, rects: [String: Any])] = []
        /// Where `n` stands against the device (LLP 1188 D4): the view whose safe area it is in, whether a scroller holds
        /// it (`scrolls`), the route's own viewport aside, and how far one can move it from each edge (`room`). Nothing of what UIKit's bars and containers place themselves (a bar's
        /// item, a tab accessory), nor under the driver's own bars, which are not the device's.
        func place(_ n: UIView, into item: inout [String: Any]) {
            guard !ExactEnv.authoredChrome,
                  let controller = sequence(first: n as UIResponder, next: \.next).first(where: { $0 is UIViewController }) as? UIViewController,
                  !(controller is UINavigationController || controller is UITabBarController || controller is UISplitViewController),
                  let view = controller.viewIfLoaded, n.isDescendant(of: view) else { return }
            var room: [String: Double] = [:], at = n.superview
            while let cur = at, cur !== view {
                if Agent.isBar(cur) { return }
                if let sv = cur as? UIScrollView, sv.isScrollEnabled, !sv.isHidden, movesWith(n, sv) {
                    if !(sv is Viewport) { item["scrolls"] = true }
                    let i = sv.adjustedContentInset, o = sv.contentOffset
                    for (edge, by) in [("top", o.y + i.top), ("bottom", sv.contentSize.height + i.bottom - sv.bounds.height - o.y),
                                       ("left", o.x + i.left), ("right", sv.contentSize.width + i.right - sv.bounds.width - o.x)] where by > 0.5 {
                        room[edge] = max(room[edge] ?? 0, Double(r2(by)))
                    }
                }
                at = cur.superview
            }
            if !room.isEmpty { item["room"] = room }
            // Where its clips let it be drawn, under a bar or not, as a bar does not move a control
            let b = n.convert(n.bounds, to: nil), clip = clipped(n, .infinite)
            if !clip.isInfinite, !clip.contains(b) || item["ink"] != nil || item["lines"] != nil {
                item["clip"] = rect(clip.isNull ? CGRect(origin: b.origin, size: .zero) : clip)
            }
            let known = owners.firstIndex { $0.view === view }
            item["owner"] = known ?? owners.count
            if known == nil {
                owners.append((view, rect(view.convert(view.bounds, to: nil)).merging(
                    ["safe": rect(view.convert(view.bounds.inset(by: view.safeAreaInsets), to: nil))]) { x, _ in x }))
            }
        }
        /// The part of the screen `v` can show in: each scroller holding it cuts its content at its edges.
        func shown(_ v: UIView) -> CGRect {
            var r = port
            Self.scrollClips(of: v) { _, box in r = r.intersection(box) }
            return r
        }
        /// The part of box `b` (`v`'s, in the window) that is presented: each clipping view above it (a scroller, a list,
        /// a box that hides its overflow) cuts it at its edges (LLP 1116.006 D5), and a bar over the screen's edge cuts
        /// what lies past its inner edge (LLP 1116.007 D3.8).
        func visible(_ v: UIView, _ b: CGRect) -> CGRect {
            var r = clipped(v, b)
            for bar in bars where !r.isNull && !v.isDescendant(of: bar.view) {
                let box = bar.box
                // A bar along a side, the iPhone Duo's, cuts what stands beside it
                let edge: CGRectEdge = box.height <= box.width ? (bar.top ? .minYEdge : .maxYEdge) : box.midX < port.midX ? .minXEdge : .maxXEdge
                if edge == .minXEdge || edge == .maxXEdge, r.minY >= box.maxY || r.maxY <= box.minY { continue }
                let cut = switch edge { case .minXEdge: box.maxX - r.minX; case .maxXEdge: r.maxX - box.minX; case .minYEdge: box.maxY - r.minY; case .maxYEdge: r.maxY - box.minY }
                if cut > 0 { r = r.divided(atDistance: cut, from: edge).remainder }
            }
            return r
        }
        /// The part of box `b` (`v`'s, in the window) that each clipping view above it leaves.
        func clipped(_ v: UIView, _ b: CGRect) -> CGRect {
            var r = b, at = v.superview
            while let cur = at, !r.isNull {
                if cur.clipsToBounds || cur.layer.masksToBounds { r = r.intersection(cur.convert(cur.bounds, to: nil)) }
                at = cur.superview
            }
            return r
        }
        /// `v`'s alpha times its ancestors'. A view's `alpha` is its layer's `opacity`, so each counts once.
        func opacity(_ v: UIView) -> Double {
            var o = 1.0, at: UIView? = v
            while let cur = at { o *= Double(cur.alpha); at = cur.superview }
            return o
        }
        /// Whether `s` or a view in it paints at `p` something a style does not say for certain: a fill, a picture, a
        /// material, a native control's own background.
        func paints(_ s: UIView, at p: CGPoint) -> Bool {
            guard !s.isHidden, s.alpha > 0.01, (s as? NodeView)?.drawnBySurface != true, s.convert(s.bounds, to: nil).contains(p) else { return false }
            if let n = s as? NodeView {
                if n.kind == "image" || n.symbolView != nil || n.style["background_image"] != nil || (n.channels("background_color")?[3] ?? 0) > 0 { return true }
            } else if s.layer.contents != nil || s is UIVisualEffectView || s is UIImageView || (s.backgroundColor.flatMap { rgba($0, traits: s.traitCollection) } != nil) {
                return true
            }
            return s.subviews.contains { paints($0, at: p) }
        }
        /// What a text (`v`, box `b` in the window) stands on (LLP 1116.006 D5): the nearest fill painted under its
        /// middle — its own box's, a bubble's, a card's, the route's or the canvas's — composited over what lies below
        /// where it is translucent, and whose it is (nil: the page's). Nil where something the tree does not say for
        /// certain paints there — a picture, a material, a native control's or a list cell's own background, a view laid
        /// between that is not its ancestor — or nothing opaque is reached: the capture's pixels answer then.
        func backing(_ v: UIView, _ b: CGRect) -> (bg: [Double], by: Int?, solid: Bool)? {
            let p = CGPoint(x: b.midX, y: b.midY)
            var layers: [[Double]] = [], by: Int?, first = true, child: UIView?, at: UIView? = v
            while let cur = at {
                // A view earlier among its parent's children paints under the one the walk came from.
                if let child, let i = cur.subviews.firstIndex(of: child), cur.subviews[..<i].contains(where: { paints($0, at: p) }) { return nil }
                child = cur
                at = cur.superview
                var fill: [Double]?
                if let n = cur as? NodeView {
                    if n.kind == "image" || n.style["background_image"] != nil || n.vibrancyView != nil { return nil }
                    if cur !== v, !n.convert(n.bounds, to: nil).contains(p) { continue }
                    if n.backgroundClip != "text", let c = n.channels("background_color"), c.count >= 4, c[3] > 0 { fill = [c[0], c[1], c[2], c[3] / 255] }
                } else {
                    #if os(iOS)
                    if cur is UIToolbar { return nil }
                    #endif
                    if cur is UIControl || cur is UIVisualEffectView || cur is UICollectionReusableView || cur is UITableViewCell
                        || cur is UIImageView || cur is UINavigationBar || cur is UITabBar { return nil }
                    fill = cur.backgroundColor.flatMap { rgba($0, traits: cur.traitCollection) }
                }
                guard var c = fill else { continue }
                c[3] *= opacity(cur)
                if first { by = (cur as? NodeView).map { Int($0.id) }; first = false }
                layers.append(c)
                if c[3] >= 0.999 {
                    let solid = by != nil && (layers.first?[3] ?? 0) >= 0.999
                    var bg = Array(layers.removeLast().prefix(3))
                    while let top = layers.popLast() { bg = (0..<3).map { top[$0] * top[3] + bg[$0] * (1 - top[3]) } }
                    return (bg.map { $0.rounded() }, by, solid)
                }
            }
            return nil
        }
        /// What lies over the middle of `v` (box `b` in the window) at rest, if anything else does.
        func cover(_ v: UIView, _ b: CGRect, beneath: inout [String: Any]?) -> [String: Any]? {
            // Past the screen's top or bottom, or its scroller's, where nothing scrolls it in: a column taller than
            // the screen, a row past a scroller's end. Whatever is over that point covers nothing the scroller cut
            // away: a row past a tab's scroller, under the tab bar the agent paints there, was one (LLP 1116.003).
            let seen = shown(v)
            let p = CGPoint(x: min(max(b.midX, port.minX + 1), port.maxX - 1), y: min(max(b.midY, port.minY + 1), port.maxY - 1))
            // A card's row over keys its cover holds clear is over no keyboard (KeysCoverIOS.swift)
            let overClearedKeys = KeysCover.takes(v, at: p)
            if !overClearedKeys, seen.isNull || b.midY >= seen.maxY || b.midY < seen.minY {
                let up = seen.isNull ? b.midY < port.midY : b.midY < seen.minY
                let screen = seen.isNull || b.midY >= port.maxY || b.midY < port.minY
                return reachable(v, hit: nil, above: up) ? nil : ["kind": "offscreen", "name": "the \(up ? "top" : "bottom") of \(screen ? "the screen" : "its scroller")"]
            }
            if let top = keyboard, p.y >= top, !overClearedKeys {
                return reachable(v, hit: nil, above: false) ? nil : ["kind": "keyboard", "name": "the software keyboard"]
            }
            guard let hit = win.hitTest(p, with: nil), hit !== v, !hit.isDescendant(of: v), !v.isDescendant(of: hit), !inPlatformMenu(hit) else { return nil }
            if let alert, !v.isDescendant(of: alert.view) {
                // A modal alert's backdrop can lie outside its controller's view.
                let confirmation = presenter.menus.confirmation
                let modal = alert.preferredStyle == .alert || (confirmation?.alert === alert && confirmation?.style == .sheet)
                if modal || hit.isDescendant(of: alert.view) { return ["kind": "alert", "name": "a system alert"] }
            }
            var owner: UIView? = hit, firstNode: NodeView? = nil, topNode: NodeView? = nil, bar: UIView? = nil, barBox: CGRect? = nil
            while let cur = owner, firstNode == nil || !v.isDescendant(of: cur) {
                if let n = cur as? NodeView {
                    if firstNode == nil { firstNode = n }
                    if !v.isDescendant(of: cur) { topNode = n }
                } else if firstNode == nil {
                    if cur.accessibilityIdentifier?.hasPrefix("exact.host.frame-health") == true { return nil }
                    if Agent.isBar(cur), let box = Agent.barBox(cur, holding: p) { bar = cur; barBox = box }
                }
                owner = cur.superview
            }
            // The cover whole — a bar, the node the hit is part of, or a scroller's own view (its edge effect) —
            // is over the shown part's top half or its bottom half, and a scroller clears it by carrying the middle
            // past its far edge. The hit alone misjudged a navigation bar, whose title lies below the middle of a
            // row under the bar, as covering the row from below.
            let own = firstNode?.scroll.map { hit.isDescendant(of: $0) } ?? false
            // UIKit's edge effect under a bar (iOS 26's `ScrollEdgeEffectView`, as AgentNativeIOS.swift knows it), met above a
            // top bar's inner edge or below a bottom one's, where `visible` cuts what lies under the bar: it reaches far past
            // the bar (chat's transcript in landscape: 118 of its 128 points, from the screen's top over a bar 24 points
            // down), and the bar is the cover.
            if own, bar == nil, sequence(first: hit, next: { $0.superview }).prefix(while: { !($0 is UIScrollView) })
                .contains(where: { String(describing: Swift.type(of: $0)) == "ScrollEdgeEffectView" }) {
                bar = bars.first { $0.box.minX <= p.x && p.x <= $0.box.maxX && ($0.top ? p.y < $0.box.maxY : p.y > $0.box.minY) }?.view
            }
            let whole: UIView = bar ?? (own ? hit : firstNode ?? hit)
            if bar == nil, let top = topNode {
                beneath = rect(top.convert(top.bounds, to: nil)).merging(["by": Int(top.id)]) { x, _ in x }
            }
            let cb = barBox ?? whole.convert(whole.bounds, to: nil), side = bar != nil && cb.height > cb.width
            let above = side ? cb.midX < seen.midX : cb.midY < seen.midY
            if reachable(v, hit: hit, above: above, by: side ? (above ? cb.maxX - p.x : p.x - cb.minX) : above ? cb.maxY - p.y : p.y - cb.minY, across: side) { return nil }
            let sheet = presenter.surface(containing: hit).map { ($0.kind == .route || $0.kind == .dialog) && !v.isDescendant(of: $0.view) } ?? false
            let barName = bar.map { Agent.isFloatingBar($0) ? "UIKit's floating bar" : String(describing: Swift.type(of: $0)) }
            var c: [String: Any] = ["kind": barName != nil ? "bar" : sheet ? "sheet" : "node", "name": barName ?? String(describing: Swift.type(of: hit))]
            if bar == nil, let n = firstNode { c["by"] = Int(n.id) }
            return c
        }

        /// A box whose content fits its parent and whose own padding (content-box sizing) pushes it past the parent's content
        /// edge (LLP 1116.009 D5; focus-timer and recipe-finder, round 11: `width="100%"` with padding). The presenter is
        /// never told a width (the kernel sized the box and the frame carries it), so the cause is read from the geometry: the
        /// padding is what the author wrote (`written`), the content is no wider than the parent's, and the border box is.
        /// A parent that scrolls sideways because its author wrote `overflow-x` is on purpose (a `scroll` view's own `auto` is the
        /// platform's: its row is not in `written`), and only a plain box or a scroll view holds the box (a list's rows are the
        /// platform's). The web's `widerThanParent` (host/web-js/check.js) is the same
        /// rule, which there also reads the written percentage.
        func paddedWidth(_ n: NodeView, in p: NodeView) -> [String: Any]? {
            let written = Set(n.style["written"]?.array?.compactMap(\.string) ?? [])
            guard ["view", "scroll"].contains(n.kind), ["view", "scroll"].contains(p.kind),
                  written.contains("padding_left") || written.contains("padding_right"),
                  n.style["box_sizing"]?.string != "border-box",
                  !["absolute", "fixed"].contains(n.layoutPosition),
                  !(["scroll", "auto"].contains(p.style["overflow_x"]?.string ?? "") && (p.style["written"]?.array?.contains(.string("overflow_x")) ?? false)) else { return nil }
            let pad = n.padding("left") + n.padding("right"), room = p.contentBox().width, past = n.bounds.width - room
            guard pad > 0.5, past > 1.5, n.bounds.width - pad <= room + 1.5 else { return nil }
            return ["by": Int(p.id), "dx": Double(r2(past)), "pad": Double(r2(pad))]
        }

        /// Whether `n` lets touches through: `pointer-events: none` on it, or on the nearest ancestor that says one,
        /// as the property inherits (NodeViewIOS.swift's `hitTest` passes such a node by).
        func passesTouches(_ n: NodeView) -> Bool {
            var at: UIView? = n
            while let v = at {
                if let said = (v as? NodeView)?.style["pointer_events"]?.string { return said == "none" }
                at = v.superview
            }
            return false
        }
        /// Whether `n` is in a live region (`aria-live` polite or assertive, a `status` or `alert` role) laid out of
        /// flow, at or above it up to that region.
        func laidOverAsAnnouncement(_ n: NodeView) -> Bool {
            var at: UIView? = n, out = false
            while let v = at {
                if let node = v as? NodeView {
                    out = out || ["absolute", "fixed"].contains(node.layoutPosition)
                    let live = ["polite", "assertive"].contains(node.props["accessibilityLive"] ?? "")
                        || ["status", "alert"].contains(node.props["accessibilityRole"] ?? "")
                    if live { return out }
                }
                at = v.superview
            }
            return false
        }

        /// A flex or grid item past its container's sides within the viewport (a centred word wider than its column runs
        /// out both sides), where neither the container nor an ancestor it lies beyond clips it or scrolls it sideways, and
        /// it is in flow and untransformed. The web's `spill` (host/web-js/check.js) is the same rule.
        func spill(_ n: NodeView, _ b: CGRect, in p: NodeView) -> [String: Any]? {
            guard ["flex", "inline-flex", "grid", "inline-grid"].contains(p.style["display"]?.string ?? ""),
                  !p.clipsToBounds, p.clipBox == nil, !(p.scroll?.scrollsX == true && p.style["written"]?.array?.contains(.string("overflow_x")) == true),
                  !["absolute", "fixed"].contains(n.layoutPosition),
                  n.transform.isIdentity, CATransform3DIsIdentity(n.layer.transform), !pinned(n, upTo: scope) else { return nil }
            let pb = p.convert(p.bounds, to: nil), uniform = p.number("border_width")
            let left = pb.minX + p.number("border_width_left", uniform), right = pb.maxX - p.number("border_width_right", uniform)
            let dx = max(b.maxX - right, left - b.minX)
            guard dx > 1.5 else { return nil }
            // Cut where it runs past a clipping ancestor: the text's own finding (`cut`) says so.
            let vis = visible(n, b)
            guard !vis.isNull, vis.minX <= b.minX + 0.5, vis.maxX >= b.maxX - 0.5 else { return nil }
            return ["by": Int(p.id), "dx": Double(r2(dx))]
        }

        /// A smaller detent can give the port room when raised, unless a fixed-height group in the sheet holds it.
        func sheetCanGrow(_ view: NodeView) -> Bool {
            #if os(iOS)
            for responder in sequence(first: view as UIResponder, next: \.next) {
                guard let controller = responder as? UIViewController,
                      let sheet = controller.presentationController as? UISheetPresentationController, sheet.detents.count > 1 else { continue }
                if controller.transitionCoordinator != nil { return true }
                guard (sheet.selectedDetentIdentifier ?? sheet.detents.first?.identifier) != sheet.detents.last?.identifier else { return false }
                var parent = view.nodeSuperview
                while let n = parent, n.isDescendant(of: controller.view) {
                    if n.style["written"]?.array?.contains(.string("height")) == true,
                       let rows = runnerNode(n.id)["style"] as? [String: [String: Any]], rows["height"]?["value"] is NSNumber { return false }
                    parent = n.nodeSuperview
                }
                return true
            }
            #endif
            return false
        }

        func firstChildSize(_ n: NodeView, vertical: Bool) -> CGFloat? {
            let shown = { (v: NodeView) in !v.isHidden && !v.held && !v.cssVisibilityHidden }
            func children(_ node: NodeView) -> [(id: UInt32, frame: CGRect?)] {
                presenter.laidOutChildren(of: node.id, shown: shown) ?? node.childNodes.filter(shown).map { ($0.id, $0.frame) }
            }
            var rows = children(n)
            if n.kind == "scroll", rows.count == 1, let wrapper = presenter.views[rows[0].id] {
                let nested = children(wrapper)
                if nested.count > 1 { rows = nested }
            }
            return rows.lazy.compactMap(\.frame).first(where: { !$0.isEmpty }).map { vertical ? $0.height : $0.width }
        }

        func observeScroll(_ n: NodeView, _ b: CGRect) {
            guard n.kind == "scroll" || n.kind == "list", n.scrollView != nil || n.scrollDormant else { return }
            let list = presenter.collections.snapshot(n.id)
            if list?.count == 0 { return }
            let size = n.scrollView.map { n.scrollPort($0).size } ?? n.bounds.size
            let content = n.scrollView?.contentSize ?? n.content
            let written = n.style["written"]?.array ?? []
            let overflow = { (axis: String) in ["auto", "scroll"].contains(n.style["overflow_" + axis]?.string ?? "") }
            let x = overflow("x") && written.contains(.string("overflow_x"))
            for axis in ["y", "x"] {
                let y = axis == "y", dimension = y ? "height" : "width"
                guard list.map({ $0.horizontal == !y }) ?? (y ? overflow("y") : x) else { continue }
                let p = y ? size.height : size.width, c = max(y ? content.height : content.width, CGFloat(list?.extent ?? 0))
                guard p < 44, c > p else { continue }
                if list == nil, y, x, !written.contains(.string("overflow_y")), c - p < 44 { continue }
                // A zero-length port may sit on the viewport's edge. A positive-length port past that edge is off screen.
                let clip = visible(n, port)
                guard !clip.isEmpty else { continue }
                let w = min(b.maxX, clip.maxX) - max(b.minX, clip.minX), h = min(b.maxY, clip.maxY) - max(b.minY, clip.minY)
                guard w > 0 || !y && b.width == 0 && w == 0, h > 0 || y && b.height == 0 && h == 0 else { continue }
                let first: CGFloat?
                if let list {
                    // A zero port hides even an unmounted row. For a positive port, read a row the list actually measured.
                    first = p == 0 ? 44 : list.rows.first(where: { $0.measured && $0.size != nil })?.size.map { CGFloat($0) }
                } else { first = firstChildSize(n, vertical: y) }
                guard let first, p < min(44, first), !y || !sheetCanGrow(n) else { continue }
                // Layout-only declarations such as max-height and flex-basis are kept by the runner.
                let rows = runnerNode(n.id)["style"] as? [String: [String: Any]] ?? [:]
                let length = y ? n.layoutBounds.height : n.layoutBounds.width
                var properties = [dimension, "max_" + dimension]
                if let parent = n.nodeSuperview, ["flex", "inline-flex"].contains(parent.style["display"]?.string ?? ""),
                   (parent.style["flex_direction"]?.string ?? "row").hasPrefix("column") == y,
                   rows["flex_grow"]?["value"] as? Double ?? 0 == 0, rows["flex_shrink"]?["value"] as? Double == 0 { properties.append("flex_basis") }
                let sized = properties.contains { key in
                    guard let value = rows[key]?["value"] else { return written.contains(.string(key)) }
                    if let points = value as? Double { return points <= length + 0.5 }
                    return !["auto", "none"].contains(value as? String ?? "")
                }
                if !sized {
                    var item = rect(b)
                    item["id"] = Int(n.id)
                    item["squeezed"] = ["axis": axis, "port": r2(p), "content": r2(c)] as [String: Any]
                    items.append(item)
                }
            }
        }

        // Preorder over what is shown, so a view past the viewport's side (`held`) or its container's (`out`) is named
        // and not each of its children.
        var targetEdges = [CGRect]()
        var visited = Set<ObjectIdentifier>()
        func walk(_ v: UIView, alpha: CGFloat, held: Bool, out: Bool = false, parent: NodeView? = nil, presenting: Bool, layer: Int? = nil) {
            guard visited.insert(ObjectIdentifier(v)).inserted, !v.isHidden, v.alpha > 0.01, (v as? NodeView)?.drawnBySurface != true else { return }
            let box = v.convert(v.bounds, to: win)
            if !box.isEmpty, box.intersects(win.bounds) { targetEdges.append(box) }
            let observing = presenting || roots.contains(v)
            let a = alpha * v.alpha
            var heldBelow = held, outBelow = out
            let layerBelow: Int? = layer ?? (v as? NodeView).flatMap { $0.props["popover"] != nil ? Int($0.id) : nil }
            if observing, let n = v as? NodeView {
                guard !n.inert, !n.cssVisibilityHidden, !presenter.navigation.isInactiveRoute(containing: n), !unjudged.contains(ObjectIdentifier(n)) else { return }
                let b = box
                observeScroll(n, b)
                if b.width > 0, b.height > 0, b.intersects(port) || b.intersects(win.bounds) {
                    var item: [String: Any] = rect(b).merging(["id": Int(n.id)]) { x, _ in x }
                    if let layerBelow { item["layer"] = layerBelow }
                    let past = max(b.maxX - port.maxX, port.minX - b.minX)
                    if !held, past > 1, !pinned(n, upTo: scope) { item["outX"] = r2(past); heldBelow = true; outBelow = true }
                    else if !out, b.minX >= port.minX - 1, b.maxX <= port.maxX + 1, let parent, let s = spill(n, b, in: parent) { item["spill"] = s; outBelow = true }
                    if let parent, let padded = paddedWidth(n, in: parent) { item["padded"] = padded }
                    if n.isParagraph { paragraph(n, b, alpha: a, into: &item) }
                    control(n, b, into: &item)
                    // What lets touches through is no target, and a hit test passes through it to what lies under it, so
                    // cannot say what lies over it; in an announcement laid over the page (a toast) it lies there by design.
                    // The web's `through` and `overlay` (host/web-js/check.js).
                    let through = passesTouches(n)
                    if through, laidOverAsAnnouncement(n) { item["overlay"] = true }
                    if !through, item["control"] != nil || item["text"] != nil {
                        var beneath: [String: Any]?
                        let c = cover(n, b, beneath: &beneath)
                        if let beneath { item["beneath"] = beneath }
                        if let c, item["control"] != nil || c["kind"] as? String != "offscreen" { item["cover"] = c }
                    }
                    if item["text"] == nil, item["control"] == nil { fill(n, b, alpha: a, faded: alpha < 0.999, into: &item) }
                    // A fill's presented part too: a card below the viewport, or past its scroller's edge, is not drawn, and the
                    // pixels there are the page's (LLP 1116.010 D2: trivia's Badge below the viewport was "a card that does not show").
                    if item["text"] != nil || item["control"] != nil || item["fill"] != nil { presented(n, b, into: &item) }
                    if item["text"] != nil || item["control"] != nil { place(n, into: &item) }
                    if item.keys.contains(where: { ["text", "control", "fill", "outX", "spill", "padded"].contains($0) }) { items.append(item) }
                } else if n.isParagraph, b.width < 1, b.height > 0, b.minX >= port.minX - 1, b.minX <= port.maxX + 1, b.maxY > port.minY, b.minY < port.maxY {
                    // Text squeezed to no width (a flex item that may shrink to nothing beside siblings that will not): none of it shows.
                    var item: [String: Any] = rect(b).merging(["id": Int(n.id)]) { x, _ in x }
                    if let layerBelow { item["layer"] = layerBelow }
                    paragraph(n, b, alpha: a, into: &item)
                    if item["text"] != nil { item["squeezed"] = true; items.append(item) }
                } else if b.width > 0, b.height > 0, b.maxX > port.minX, b.minX < port.maxX {
                    // Off the screen: only a control out of reach (past its top or bottom, and nothing scrolls to it) is anything.
                    var item: [String: Any] = rect(b).merging(["id": Int(n.id)]) { x, _ in x }
                    if let layerBelow { item["layer"] = layerBelow }
                    control(n, b, into: &item)
                    var ignored: [String: Any]?
                    if item["control"] != nil, let c = cover(n, b, beneath: &ignored), c["kind"] as? String == "offscreen" { item["cover"] = c; items.append(item) }
                }
                // What scrolls sideways or clips keeps its children's overflow its own. A scroll view does so only where its
                // author wrote its `overflow-x`: a vertical one's x is `auto` by CSS's rule, and UIKit neither pans nor shows
                // what runs past its side, which the screen's edge cuts (LLP 1116.020 D4; round 18's focus-timer and
                // trivia-quiz). The web's `holdsX` (host/web-js/check.js).
                let sideways = n.scroll == nil || n.style["written"]?.array?.contains(.string("overflow_x")) == true
                if sideways && (n.scroll?.scrollsX == true || n.overflowClips || n.clipBox != nil) { heldBelow = true }
            } else if observing, let label = v as? UILabel {
                nativeLabel(label, alpha: a, layer: layerBelow, into: &items)
                return
            } else if observing, v is UITextField || v is UITextView { return }
            for s in v.subviews { walk(s, alpha: a, held: heldBelow, out: outBelow, parent: observing ? (v as? NodeView) ?? parent : nil, presenting: observing, layer: layerBelow) }
        }

        func paragraph(_ n: NodeView, _ b: CGRect, alpha: CGFloat, into item: inout [String: Any]) {
            let spec = n.paragraphSpec()
            let text = spec.runs.filter { !$0.hidden }.map(\.text).joined().split(whereSeparator: \.isWhitespace).joined(separator: " ")
            guard !text.isEmpty else { return }
            item["text"] = text.count > 40 ? String(text.prefix(39)) + "…" : text
            let layout = n.paragraphLayout()
            let box = n.paragraphBox()
            // UTF-16 ranges of glyphs CoreText actually paints inside unclipped lines
            // (excluding truncated/clamped text, the synthetic ellipsis token, and overflow-clipped lines).
            let clipHeight: CGFloat? = (n.overflowClips || n.clipBox != nil) ? n.contentBox().height : nil
            let paintedRanges: [Range<Int>]? = layout.map { p in
                var ranges: [Range<Int>] = []
                for i in p.lines.indices {
                    if let limit = clipHeight, i < p.lineBottoms.count {
                        let lineTop = i == 0 ? 0 : p.lineBottoms[i - 1]
                        if p.lineBottoms[i] <= 0 || lineTop >= limit - 0.5 { continue }
                    }
                    let drawnLine = spec.ellipsis ? p.ellipsized(i, spec: spec, width: box.width) : p.lines[i]
                    for case let ctRun as CTRun in (CTLineGetGlyphRuns(drawnLine) as [AnyObject]) {
                        let attrs = CTRunGetAttributes(ctRun) as NSDictionary
                        if attrs[NSAttributedString.Key.exactTruncation] != nil { continue }
                        let r = CTRunGetStringRange(ctRun)
                        if r.length > 0 { ranges.append(r.location..<(r.location + r.length)) }
                    }
                }
                return ranges
            }
            let runEnds = layout?.shape?.identity.runEnds
            let baseRole = n.systemColor("text_color")
            let baseFg: [Double]? = rgba(spec.color).map { var c = $0; c[3] = Double(r2(CGFloat(c[3]) * alpha)); return c }
            let paraSize = Double(n.number("font_size", PageFacts.defaultRootFontSize))
            let paraWeight = Double(n.number("font_weight", 400))
            let paintedInlines = (n.props["markup"] != "markdown" && n.props["text"] == nil) ? n.inlineText.filter(\.paints) : []
            let under = backing(n, b)
            func composite(_ over: [Double], onto under: [Double]?) -> [Double] {
                let oa = over[3]
                guard let under else { return over }
                let ua = under[3], outA = oa + ua * (1 - oa)
                guard outA > 0.0001 else { return [0, 0, 0, 0] }
                let ch: (Int) -> Double = { i in Double(r2(CGFloat((over[i] * oa + under[i] * ua * (1 - oa)) / outA))) }
                return [ch(0), ch(1), ch(2), Double(r2(CGFloat(outA)))]
            }
            func paintedRunText(_ raw: String, start: Int, end: Int) -> String {
                guard let ranges = paintedRanges else { return raw }
                guard !ranges.isEmpty else { return "" }
                let ns = raw as NSString
                let len = ns.length
                var out = ""
                for r in ranges {
                    let lo = max(r.lowerBound, start), hi = min(r.upperBound, end)
                    if hi > lo {
                        let localLo = lo - start, localLen = min(hi - lo, len - localLo)
                        if localLo >= 0, localLen > 0 {
                            out += ns.substring(with: NSRange(location: localLo, length: localLen))
                        }
                    }
                }
                return out
            }
            // Collect only foregrounds painted by visible non-whitespace runs that survive
            // layout/clamping, with each run's own role, fixed-ink flag, background, size, and weight.
            var visibleRuns: [[String: Any]] = []
            var seenRunKeys = Set<String>()
            var utf16Cursor = 0
            for (idx, run) in spec.runs.enumerated() {
                let runStart = (runEnds != nil && idx < runEnds!.count) ? (idx == 0 ? 0 : runEnds![idx - 1]) : utf16Cursor
                let runEnd = (runEnds != nil && idx < runEnds!.count) ? runEnds![idx] : (utf16Cursor + (run.box != nil ? 1 : run.text.utf16.count))
                utf16Cursor = runEnd
                guard !run.hidden else { continue }
                let surviving = paintedRunText(run.text, start: runStart, end: runEnd)
                let runText = surviving.split(whereSeparator: \.isWhitespace).joined(separator: " ")
                guard !runText.isEmpty, var runFg = rgba(run.color ?? spec.color) else { continue }
                let hasInlineBg = run.background != nil || !run.outerBackgrounds.isEmpty
                // When a run shares an opacity group with its own fill, UIKit composites
                // glyphs onto the fill inside that group and fades the combined group once.
                let commonOpacityCount: Int = {
                    guard hasInlineBg else { return 0 }
                    let bgOpacity = run.background != nil ? run.backgroundOpacity : (run.outerBackgrounds.first?.opacity ?? [])
                    return zip(run.opacity, bgOpacity).prefix(while: { $0.0 == $0.1 }).count
                }()
                let sharedGroupAlpha: CGFloat = hasInlineBg
                    ? run.opacity.prefix(commonOpacityCount).reduce(alpha) { $0 * CGFloat($1.alpha) }
                    : 1.0
                let fgLocalAlpha: CGFloat = hasInlineBg
                    ? run.opacity.dropFirst(commonOpacityCount).reduce(1.0) { $0 * CGFloat($1.alpha) }
                    : run.opacity.reduce(alpha) { $0 * CGFloat($1.alpha) }
                runFg[3] = Double(r2(CGFloat(runFg[3]) * fgLocalAlpha))
                guard runFg[3] * Double(sharedGroupAlpha) > 0.005 else { continue }
                let runRole: String? = {
                    if n.props["markup"] == "markdown" {
                        return (run.color == nil || run.color == spec.color) ? baseRole : nil
                    }
                    if n.props["text"] != nil {
                        return baseRole
                    }
                    if idx < paintedInlines.count, !paintedInlines[idx].fixedInk,
                       case .object(let o)? = paintedInlines[idx].colorRef {
                        return o["sys"]?.string
                    }
                    return run.color == nil ? baseRole : nil
                }()
                let runFixed = runRole == nil && run.fixedInk
                // Inline backgrounds (outer containers outermost-first, then the run's own pill).
                var runBg: [Double]? = nil
                for outer in run.outerBackgrounds.reversed() {
                    if var bg = rgba(outer.color) {
                        let outerAlpha: CGFloat = outer.opacity.count >= commonOpacityCount
                            ? outer.opacity.dropFirst(commonOpacityCount).reduce(1.0) { $0 * CGFloat($1.alpha) }
                            : outer.opacity.reduce(alpha) { $0 * CGFloat($1.alpha) } / max(sharedGroupAlpha, 0.0001)
                        bg[3] = Double(r2(min(1.0, CGFloat(bg[3]) * outerAlpha)))
                        if bg[3] > 0.005 { runBg = composite(bg, onto: runBg) }
                    }
                }
                if let ownBg = run.background, var bg = rgba(ownBg) {
                    let bgLocalAlpha = run.backgroundOpacity.dropFirst(commonOpacityCount).reduce(1.0) { $0 * CGFloat($1.alpha) }
                    bg[3] = Double(r2(CGFloat(bg[3]) * bgLocalAlpha))
                    if bg[3] > 0.005 { runBg = composite(bg, onto: runBg) }
                }
                let groupAlphaVal: Double? = (runBg != nil && sharedGroupAlpha < 0.999) ? Double(r2(sharedGroupAlpha)) : nil
                if runBg == nil && hasInlineBg {
                    runFg[3] = Double(r2(CGFloat(runFg[3]) * sharedGroupAlpha))
                }
                let runSize = Double(r2(run.size)), runWeight = Double(run.weight)
                let runKey = "\(runFg)|\(runBg?.description ?? "")|\(groupAlphaVal?.description ?? "")|\(runSize)|\(runWeight)|\(runRole ?? "")|\(runFixed)"
                guard seenRunKeys.insert(runKey).inserted else { continue }
                var entry: [String: Any] = [
                    "fg": runFg,
                    "size": runSize,
                    "weight": runWeight,
                    "text": runText.count > 40 ? String(runText.prefix(39)) + "…" : runText,
                ]
                if let runRole { entry["role"] = runRole }
                if runFixed { entry["fixed"] = true }
                if let runBg { entry["bg"] = runBg }
                if let groupAlphaVal { entry["groupAlpha"] = groupAlphaVal }
                visibleRuns.append(entry)
            }
            if let first = visibleRuns.first, let firstFg = first["fg"] as? [Double] {
                let firstSize = (first["size"] as? Double) ?? paraSize
                let firstWeight = (first["weight"] as? Double) ?? paraWeight
                item["fg"] = firstFg
                item["size"] = firstSize
                item["weight"] = firstWeight
                if first["fixed"] as? Bool == true { item["fgFixed"] = true }
                if visibleRuns.count > 1 || firstFg != baseFg || (first["role"] as? String) != baseRole
                    || first["bg"] != nil || first["fixed"] != nil
                    || abs(firstSize - paraSize) > 0.05 || firstWeight != paraWeight {
                    item["fgRuns"] = visibleRuns
                }
            } else {
                item["size"] = paraSize; item["weight"] = paraWeight
            }
            if let under {
                item["bg"] = under.bg; item["on"] = under.by == Int(n.id) ? "own" : under.by.map { $0 as Any } ?? "page"
                if under.solid { item["solid"] = true }
                // On the accent's fill (LLP 1116.020 D7): the box that paints it follows the tint.
                var at: UIView? = n
                while let cur = at, under.by != nil {
                    if let fill = cur as? NodeView, Int(fill.id) == under.by { if fill.followsTint("background_color") { item["onAccentFill"] = true }; break }
                    at = cur.superview
                }
            }
            if let role = n.systemColor("text_color") { item["fgRole"] = role }
            if spec.lineClamp > 0 || spec.ellipsis { item["clamp"] = true }
            if spec.ellipsis { item["ellipsis"] = true }
            // A control's own label on the control's own fill (D3's ink rule): the nearest pressable node within three. A
            // disabled one's label is an inactive component's text, which WCAG 1.4.3 does not judge (the web's `inactive`).
            var up = n.superview, k = 0
            while let cur = up, k < 3 {
                if let c = cur as? NodeView {
                    k += 1
                    if c.takesPress || c.actsAsButton {
                        item["of"] = Int(c.id)
                        if rgba(c.channels("background_color")) != nil { item["label"] = true }
                        if c.disabled { item["inactive"] = true }
                        break
                    }
                }
                up = cur.superview
            }
            // Its text against its own box, and the first ancestor that clips part of it away (never one that scrolls).
            if let p = layout {
                let content = n.contentBox()
                let widths = p.lines.map { CGFloat(CTLineGetTypographicBounds($0, nil, nil, nil) - CTLineGetTrailingWhitespaceWidth($0)) }
                let dx = (widths.max() ?? 0) - content.width, dy = p.height - content.height
                if dx > 1 || dy > 1 { item["over"] = [Double(r2(max(0, dx))), Double(r2(max(0, dy)))]; if n.overflowClips || n.clipBox != nil { item["clips"] = true } }
                // Where its lines are drawn, as `TextEngine.draw` places them, where that is not its box: the driver
                // judges two texts running into each other on it (a centred word wider than its column).
                var ink = CGRect.null
                for (i, w) in widths.enumerated() where w > 0 {
                    ink = ink.union(CGRect(x: box.minX + p.origin(i, align: spec.align, width: box.width), y: content.minY, width: w, height: p.height))
                }
                if !ink.isNull {
                    var drawn = n.convert(ink, to: nil)
                    if n.overflowClips || n.clipBox != nil { drawn = drawn.intersection(b) }
                    if !drawn.isNull, abs(drawn.minX - b.minX) > 0.5 || abs(drawn.maxX - b.maxX) > 0.5 || abs(drawn.minY - b.minY) > 0.5 || abs(drawn.maxY - b.maxY) > 0.5 { item["ink"] = rect(drawn) }
                }
            }
            var above = n.superview
            while let cur = above {
                if cur is UIScrollView { break }
                if let c = cur as? NodeView, c.scroll == nil, c.clipsToBounds || c.clipBox != nil {
                    let clip = c.convert(c.bounds, to: nil)
                    if !clip.intersects(b) { break }
                    let dx = max(0, clip.minX - b.minX) + max(0, b.maxX - clip.maxX), dy = max(0, clip.minY - b.minY) + max(0, b.maxY - clip.maxY)
                    if dx >= 2 || dy >= 2 { item["cut"] = ["by": Int(c.id), "dx": Double(r2(dx)), "dy": Double(r2(dy))]; break }
                }
                above = cur.superview
            }
            // The screen's own end cutting it where nothing scrolls it in.
            if item["cut"] == nil, b.intersects(port) {
                if b.maxY - port.maxY >= 2, !reachable(n, hit: nil, above: false) { item["cut"] = ["edge": "bottom", "dx": 0.0, "dy": Double(r2(b.maxY - port.maxY))] }
                else if port.minY - b.minY >= 2, !reachable(n, hit: nil, above: true) { item["cut"] = ["edge": "top", "dx": 0.0, "dy": Double(r2(port.minY - b.minY))] }
            }
        }

        func control(_ n: NodeView, _ b: CGRect, into item: inout [String: Any]) {
            let native = n.subviews.first { $0 is UIControl && !($0 is UITextField) }
            guard n.takesPress || n.actsAsButton || n.field != nil || n.textArea != nil || native != nil else { return }
            item["control"] = n.field != nil || n.textArea != nil ? "field" : native.map { String(describing: Swift.type(of: $0)) } ?? (n.kind == "button" ? "button" : "press")
            // UIKit's control at its own size, or a native field, is the platform's; one squeezed under its own size is the author's.
            var platform = n.isNativeTextControl || (native != nil && !(native is NativeButtonIOS))
            if let button = native as? NativeButtonIOS {
                let natural = button.naturalSize
                platform = button.bounds.width >= natural.width - 1 && button.bounds.height >= natural.height - 1
            }
            item["sized"] = platform ? "platform" : "author"
            if n.disabled { item["disabled"] = true }
            if item["on"] == nil, let under = backing(n, b) {
                item["on"] = under.by == Int(n.id) ? "own" : under.by.map { $0 as Any } ?? "page"
                if under.solid { item["solid"] = true }
            }
        }

        /// What is presented of a text's or a control's box, where a clipping view above cuts it (the driver judges overlap on it).
        func presented(_ v: UIView, _ b: CGRect, into item: inout [String: Any]) {
            let s = visible(v, b)
            let vis = s.isNull || s.width <= 0 || s.height <= 0 ? CGRect(x: b.minX, y: b.minY, width: 0, height: 0) : s
            if abs(vis.minX - b.minX) > 0.5 || abs(vis.minY - b.minY) > 0.5 || abs(vis.width - b.width) > 0.5 || abs(vis.height - b.height) > 0.5 { item["vis"] = rect(vis) }
        }

        /// A card: a filled box, not itself text or a control, that holds a text or a control, its fill what sets that group
        /// apart from the page. None is a box with square corners that reaches a side of the safe area (the page itself, or
        /// a band across it: in landscape the content's sides are the safe area's, 62 points in from the screen's); a list,
        /// whose ground is the page under its rows (a grouped list's grey, its sections the cards); or a shape that holds no
        /// text or control (an illustration's, a map's), whether it shows or not. host/web-js/check.js's is the web's.
        /// `faded`: an ancestor's opacity composites it with what lies behind that ancestor, which the capture cannot separate.
        func fill(_ n: NodeView, _ b: CGRect, alpha: CGFloat, faded: Bool, into item: inout [String: Any]) {
            guard n.kind != "image", n.kind != "list", n.symbolView == nil, n.style["background_image"] == nil, b.width >= 16, b.height >= 16,
                  var fill = rgba(n.channels("background_color")) else { return }
            let radius = n.cornerRadii(in: n.bounds).max() ?? 0
            let page = vp.convert(vp.bounds.inset(by: vp.safeAreaInsets), to: nil).intersection(port)
            guard radius > 0 || (b.minX >= page.minX + 2 && b.maxX <= page.maxX - 2), holdsContent(n) else { return }
            fill[3] = Double(r2(CGFloat(fill[3]) * alpha))
            item["fill"] = fill; item["radius"] = Double(r2(radius))
            if faded { item["faded"] = true }
            if let role = n.systemColor("background_color") { item["fillRole"] = role }
            let sides = ["top", "right", "bottom", "left"]
            let border = sides.contains { n.number("border_width_" + $0, n.number("border_width")) > 0 && rgba(n.channels("border_color_" + $0)) != nil }
            if border || !n.boxShadows.isEmpty { item["edge"] = true }
        }
        /// Whether a view under `v` is a text or a control `walk` observes: a paragraph, a pressable node or a field, or UIKit's
        /// own label or control, with a box, under nothing hidden.
        func holdsContent(_ v: UIView) -> Bool {
            v.subviews.contains { s in
                guard !s.isHidden, s.alpha > 0.01, s.layer.opacity > 0.01, (s as? NodeView)?.drawnBySurface != true else { return false }
                if let n = s as? NodeView {
                    guard !n.inert, !n.cssVisibilityHidden else { return false }
                    if !n.bounds.isEmpty, n.isParagraph || n.takesPress || n.actsAsButton || n.field != nil || n.textArea != nil { return true }
                } else if !s.bounds.isEmpty, s is UILabel || s is UIControl { return true }
                return holdsContent(s)
            }
        }

        /// UIKit's own text: a native button's title, a segment's, a list cell's (a bar's is its own). Named by the node it stands for.
        func nativeLabel(_ label: UILabel, alpha: CGFloat, layer: Int?, into items: inout [[String: Any]]) {
            guard let raw = label.text ?? label.attributedText?.string, !raw.isEmpty, label.window != nil else { return }
            let b = label.convert(label.bounds, to: nil)
            guard b.width > 0, b.height > 0, b.intersects(port) else { return }
            let text = raw.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            var item: [String: Any] = rect(b).merging(["text": text.count > 40 ? String(text.prefix(39)) + "…" : text, "clamp": true, "name": "UILabel"]) { x, _ in x }
            if let layer { item["layer"] = layer }
            if var fg = rgba(label.textColor ?? .label, traits: label.traitCollection) { fg[3] = Double(r2(CGFloat(fg[3]) * alpha)); item["fg"] = fg }
            if let under = backing(label, b) {
                item["bg"] = under.bg; item["on"] = under.by.map { $0 as Any } ?? "page"
                if under.solid { item["solid"] = true }
            }
            presented(label, b, into: &item)
            item["size"] = Double(label.font.pointSize)
            let weight = (label.font.fontDescriptor.object(forKey: .traits) as? [UIFontDescriptor.TraitKey: Any])?[.weight] as? CGFloat ?? 0
            item["weight"] = weight >= 0.4 ? 700.0 : weight >= 0.3 ? 600.0 : weight >= 0.23 ? 500.0 : 400.0
            // A native button's title is its label wherever the button stands, a grouped list's cell included:
            // the cell's part holds for every view in it, so it would claim the title first (judged at 4.5:1,
            // not the 3:1 a control's label on its own fill gets outside a row: countdowns' indigo button in dark).
            // So is the title of any UIKit button, a `select`'s pop-up button (the value it shows, in the accent
            // UIKit tints it with) and a menu's: the platform's own ink for the control, as a hand-built screen
            // draws it (LLP 1116.008 D7: countdowns' and expense-tracker's indigo menu in dark, 3.9:1).
            var held: UIView? = label.superview
            while let cur = held, !(cur is NodeView), !(cur is UIButton) { held = cur.superview }
            var up: UIView? = held is UIButton ? held : label.superview
            while let cur = up {
                // A disabled control's label is an inactive component's text, which WCAG 1.4.3 does not judge.
                if let control = cur as? UIControl, !control.isEnabled { item["inactive"] = true }
                if let button = cur as? NativeButtonIOS {
                    if let o = button.owner { item["of"] = Int(o.id) }
                    item["label"] = true
                    // UIKit's white on a fill of the accent (LLP 1116.019 D3): what reads on it is the accent's choice.
                    if ButtonConfigurationIOS.filledStyles.contains(button.drawn), button.configuration?.baseForegroundColor == nil { item["onAccent"] = true }
                    // UIKit's hue on its own pale fill: the tinted style's label in the button's tint.
                    if button.drawn == "tinted", button.configuration?.baseForegroundColor == nil { item["tinted"] = true }
                    break
                }
                if cur is UIButton {
                    var owner = cur.superview
                    while let o = owner, !(o is NodeView) {
                        if Agent.isBar(o) { return } // a bar's button is the platform's chrome, not judged
                        owner = o.superview
                    }
                    if let node = owner as? NodeView { item["of"] = Int(node.id) }
                    item["label"] = true
                    break
                }
                if cur is UISegmentedControl { item["label"] = true }
                if Agent.isBar(cur) { return } // UIKit's bars draw their own ink, glass and vibrancy: the platform's chrome, not judged
                if let row = GroupedListsLink.part?(cur)?["row"] as? Int { item["of"] = row; break }
                if let n = cur as? NodeView { item["of"] = Int(n.id); break }
                up = cur.superview
            }
            // A list's section header, which a plain list pins over its rows as they scroll under it, on UIKit's
            // own edge effect: a row meeting it is not running into it (contacts at the largest text size, bake-off r28).
            var list: UIView? = label.superview
            while let l = list, !(l is UICollectionView) { list = l.superview }
            if let list = list as? UICollectionView,
               list.visibleSupplementaryViews(ofKind: UICollectionView.elementKindSectionHeader).contains(where: { label.isDescendant(of: $0) }) {
                item["pinned"] = true
            }
            if item["of"] != nil { place(label, into: &item) } // it scrolls with what it is the label of
            items.append(item)
        }

        // A sibling of the presentation can take a strip of its target. Keep its edges, but judge only the presented roots.
        walk(win, alpha: 1, held: false, presenting: false)
        NodeView.touchFallsToCellField = falls
        observeTargetReach(in: win, keyboard: keyboard, edges: targetEdges, items: &items)
        let dark = vp.traitCollection.userInterfaceStyle == .dark
        let space = win.screen.coordinateSpace
        let origin = win.convert(win.bounds.origin, to: space)
        let screen = ["x": r2(origin.x), "y": r2(origin.y), "w": r2(space.bounds.width), "h": r2(space.bounds.height)]
        let capture: [String: Any] = ["window": true, "w": r2(win.bounds.width), "h": r2(win.bounds.height), "screen": screen]
        var reply: [String: Any] = ["viewport": rect(port), "capture": capture,
                                    "scheme": dark ? "dark" : "light", "target": 44, "items": items]
        if let keyboard { reply["keyboard"] = r2(keyboard) }
        if !owners.isEmpty { reply["owners"] = owners.map(\.rects) }
        let folds = (ReservedRegions.divisions(of: win) ?? []).filter(\.active)
        if !folds.isEmpty { reply["divisions"] = folds.map { rect(win.convert($0.frame, to: nil)) } }
        if !platformMenus.isEmpty { reply["advice"] = platformMenus.map { ["kind": "menu", "id": Int($0.popover.id), "context": $0.context] } }
        return reply
    }

    /// UIKit's bars: what a finger at the top or the bottom of a screen meets.
    static func isBar(_ v: UIView) -> Bool {
        #if os(iOS)
        if v is UIToolbar || isFloatingBar(v) { return true }
        #endif
        return v is UINavigationBar || v is UITabBar
    }

    /// iOS 26's floating bar, which holds a bottom search field or a floating toolbar: a container as large as the
    /// window that draws only its glass.
    static func isFloatingBar(_ v: UIView) -> Bool {
        String(describing: Swift.type(of: v)) == "_UIFloatingBarContainerView"
    }

    /// The part of the window bar `v` draws over point `p`: its frame, or for a floating bar the piece of glass under
    /// `p` (nil when none is, and what the touch met is judged without it).
    static func barBox(_ v: UIView, holding p: CGPoint) -> CGRect? {
        guard isFloatingBar(v) else { return v.convert(v.bounds, to: nil) }
        return glass(in: v).first { $0.contains(p) }
    }

    /// Each piece of glass a floating bar shows, in the window: a search field, a group of a toolbar's buttons.
    static func glass(in v: UIView) -> [CGRect] {
        guard !v.isHidden, v.alpha > 0.01 else { return [] }
        if String(describing: Swift.type(of: v)) == "UIPlatformGlassInteractionView" { return [v.convert(v.bounds, to: nil)] }
        return v.subviews.flatMap(glass(in:))
    }

    private static func scrollClips(of v: UIView, clipped: ((UIView) -> Void)? = nil, _ visit: (UIScrollView, CGRect) -> Void) {
        var at = v.superview
        while let cur = at {
            if let sv = cur as? UIScrollView, sv.clipsToBounds {
                let port = sv.pageBounds.inset(by: sv.adjustedContentInset)
                visit(sv, sv.convert(port, to: nil))
            } else { clipped?(cur) }
            at = cur.superview
        }
    }

    /// At each box edge the winner can change. Ask the window between those edges, including the front sibling's
    /// slop and the clipping ancestor's bounds. A descendant's hit belongs to its nearest control.
    private func observeTargetReach(in win: UIWindow, keyboard: CGFloat?, edges boxEdges: [CGRect], items: inout [[String: Any]]) {
        var controls = [UInt32: Int]()
        for (i, item) in items.enumerated() {
            if item["control"] != nil, let id = item["id"] as? Int { controls[UInt32(id)] = i }
        }
        guard !controls.isEmpty else { return }
        let controlViews = Dictionary(uniqueKeysWithValues: controls.keys.compactMap { presenter.views[$0] }.map { ($0 as UIView, $0) })
        func owner(_ v: UIView) -> NodeView? {
            sequence(first: v, next: presenter.pressParent).lazy.compactMap { controlViews[$0] }.first
        }
        var bounds = [UInt32: CGRect](), edges = boxEdges, curved = [CGRect](), clips = [UIView: CGRect](), pinned = Set<UIView>()
        for n in presenter.views.values where n.window === win {
            if ["sticky", "fixed"].contains(n.style["position"]?.string ?? "") { pinned.insert(n) }
            let local = n.hitBounds, b = n.convert(local, to: win)
            if n.overflowClips {
                var clip = n.convert(n.overflowPaddingBox, to: win)
                if n.clipsOneAxis {
                    if n.style["overflow_x"]?.string == "clip" { clip.origin.y = win.bounds.minY; clip.size.height = win.bounds.height }
                    else { clip.origin.x = win.bounds.minX; clip.size.width = win.bounds.width }
                }
                clips[n] = clip; edges.append(clip)
            }
            guard !b.isEmpty, b.intersects(win.bounds) else { continue }
            edges.append(b)
            if let control = owner(n) {
                bounds[control.id] = (bounds[control.id] ?? control.convert(control.bounds, to: win)).union(b)
            }
            let corner = n.convert(local.origin, to: win)
            let across = n.convert(CGPoint(x: local.maxX, y: local.minY), to: win)
            let down = n.convert(CGPoint(x: local.minX, y: local.maxY), to: win)
            if abs(across.y - corner.y) > 0.01 || abs(down.x - corner.x) > 0.01 || n.columnRecord?.fragments.isEmpty == false ||
                n.kind == "svg" || n.inlineText.contains(where: { !$0.handlers.isEmpty || $0.props["href"] != nil }) {
                curved.append(b)
            } else if let path = n.clipPath {
                var rect = CGRect.zero
                if path.isRect(&rect) { edges.append(n.convert(rect, to: win)) }
                else { curved.append(b) }
            }
        }
        let port = win.bounds.intersection(CGRect(x: win.bounds.minX, y: win.bounds.minY,
            width: win.bounds.width, height: (keyboard ?? win.bounds.maxY) - win.bounds.minY))
        for (id, index) in controls {
            guard let n = presenter.views[id] else { continue }
            let box = n.convert(n.bounds, to: win), candidate = bounds[id] ?? box
            let r = candidate.intersection(port)
            func takes(_ point: CGPoint) -> Bool {
                guard let hit = win.hitTest(point, with: nil) else { return false }
                return pressReach(from: hit, at: point).isOwn(n)
            }
            // Once a 44 pt square fits, iOS needs no more samples or spacing geometry.
            var witness: CGRect?
            if r.width >= 88, r.height >= 88, curved.contains(where: { $0.intersects(r) }) {
                let fractions: [(CGFloat, CGFloat)] = [(0.5, 0.5), (0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)]
                for (x, y) in fractions {
                    let square = CGRect(x: r.minX + x * (r.width - 44), y: r.minY + y * (r.height - 44), width: 44, height: 44)
                    if takes(CGPoint(x: square.midX, y: square.midY)), Self.hitStrips(in: square, edges: edges, curved: curved, takes: takes) == [square] {
                        witness = square; break
                    }
                }
            }
            let reach = witness.map { [$0] } ?? Self.hitStrips(in: r, edges: edges, curved: curved, takes: takes)
            var dx: CGFloat = 0, dy: CGFloat = 0, revealable = box
            // Whether a scroller's port cuts it, and each that does and moves it can show it whole
            var cut = false, whole = true, stuck = pinned.contains(n)
            Self.scrollClips(of: n, clipped: { ancestor in
                if let clip = clips[ancestor] { revealable = revealable.intersection(clip) }
                stuck = stuck || pinned.contains(ancestor)
            }) { sv, clip in
                guard sv.isScrollEnabled, !revealable.isEmpty else { return }
                let i = sv.adjustedContentInset, offset = sv.contentOffset, seen = reach.count == 1 ? reach[0] : .null
                let origin = sv.convert(CGPoint.zero, to: win)
                let x = sv.convert(CGPoint(x: 1, y: 0), to: win), y = sv.convert(CGPoint(x: 0, y: 1), to: win)
                guard abs(x.y - origin.y) < 0.001, abs(y.x - origin.x) < 0.001 else { return }
                let sx = x.x - origin.x, sy = y.y - origin.y
                func gain(_ l: CGFloat, _ r: CGFloat, _ lo: CGFloat, _ hi: CGFloat, _ back: CGFloat, _ end: CGFloat) -> CGFloat {
                    let most = min(r - l, hi - lo, r + back - lo, hi - (l - end))
                    if !stuck, l < lo - 0.01 || r > hi + 0.01 { cut = true; whole = whole && most > r - l - 0.01 }
                    return max(0, most - max(0, min(r, hi) - max(l, lo)))
                }
                if sx > 0 {
                    let more = gain(revealable.minX, revealable.maxX, clip.minX, clip.maxX, sx * (offset.x + i.left),
                                    sx * (sv.contentSize.width + i.right - sv.bounds.width - offset.x))
                    if abs(seen.minX - clip.minX) < 0.01 || abs(seen.maxX - clip.maxX) < 0.01 { dx = max(dx, more) }
                }
                if sy > 0 {
                    let more = gain(revealable.minY, revealable.maxY, clip.minY, clip.maxY, sy * (offset.y + i.top),
                                    sy * (sv.contentSize.height + i.bottom - sv.bounds.height - offset.y))
                    if abs(seen.minY - clip.minY) < 0.01 || abs(seen.maxY - clip.maxY) < 0.01 { dy = max(dy, more) }
                }
            }
            if cut, whole, !revealable.isEmpty { items[index]["passing"] = true }
            if dx > 0 || dy > 0 { items[index]["scrollGain"] = [Agent.r2(dx), Agent.r2(dy)] }
            if reach != [box] {
                items[index]["reach"] = reach.map { [$0.minX, $0.minY, $0.maxX, $0.maxY].map(Agent.r2) }
            }
        }
    }

    private static func hitStrips(in r: CGRect, edges: [CGRect], curved: [CGRect], takes: (CGPoint) -> Bool) -> [CGRect] {
        guard !r.isEmpty else { return [] }
        let nearby = edges.filter { $0.intersects(r) }
        let fine = curved.filter { $0.intersects(r) }
        func cuts(_ lo: CGFloat, _ hi: CGFloat, _ values: [CGFloat], _ ranges: [Range<CGFloat>]) -> [CGFloat] {
            var points = Set(values.filter { lo < $0 && $0 < hi })
            for range in ranges {
                let first = ceil(max(lo, range.lowerBound)), end = min(hi, range.upperBound)
                if first < end { points.formUnion(stride(from: first, to: end, by: 1)) }
            }
            points.insert(lo); points.insert(hi)
            return points.sorted()
        }
        let ys = cuts(r.minY, r.maxY, nearby.flatMap { [$0.minY, $0.maxY] }, fine.map { $0.minY..<$0.maxY })
        var rects = [CGRect](), previous = [ClosedRange<CGFloat>: Int]()
        for (top, bottom) in zip(ys, ys.dropFirst()) {
            let y = (top + bottom) / 2
            let atY = { (b: CGRect) in b.minY < y && y < b.maxY }
            let xs = cuts(r.minX, r.maxX, nearby.filter(atY).flatMap { [$0.minX, $0.maxX] }, fine.filter(atY).map { $0.minX..<$0.maxX })
            var row = [ClosedRange<CGFloat>: Int](), start: CGFloat?
            for i in 1...xs.count {
                if i < xs.count, takes(CGPoint(x: (xs[i - 1] + xs[i]) / 2, y: y)) {
                    if start == nil { start = xs[i - 1] }
                } else if let left = start {
                    let end = xs[i - 1], span = left...end
                    if let index = previous[span] {
                        rects[index].size.height = bottom - rects[index].minY
                        row[span] = index
                    } else {
                        row[span] = rects.count
                        rects.append(CGRect(x: left, y: top, width: end - left, height: bottom - top))
                    }
                    start = nil
                }
            }
            previous = row
        }
        return rects
    }

    /// The software keyboard's top in the window, or nil while it is down.
    func keyboardTopForCheck() -> CGFloat? {
        if let top = presenter.keyboardTop { return top }
        guard let container = presenter.keyboardContainer, let top = presenter.keyboardGuideTop(in: container) else { return nil }
        return container.convert(CGPoint(x: 0, y: top), to: nil).y
    }
}

extension Agent {
    /// `boxes` (the test runner's comparison with a fresh build, `rebuild`): each shown node's box in the content of
    /// the nearest scroller around it, so how far a page or a list is scrolled does not count, else in the window.
    /// The box is the view's whole bounds, a reach past its laid-out box included: a reach kept from before is
    /// what the comparison is for.
    func boxes() -> [String: Any] {
        var boxes: [String: [Double]] = [:]
        for (id, v) in presenter.views where v.window != nil {
            let chain = sequence(first: v as UIView, next: { $0.superview })
            guard !chain.contains(where: { $0.isHidden || $0.alpha == 0 }) else { continue }
            let f = v.convert(v.bounds, to: chain.dropFirst().first { $0 is UIScrollView })
            boxes[String(id)] = [f.minX, f.minY, f.width, f.height].map(Agent.r2)
        }
        return ["boxes": boxes]
    }
}
#endif
