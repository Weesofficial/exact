// A page with no native container drawn past its area (LLP 1130): its
// document scrolls under the status bar and the home indicator, and a
// scroller at the area's top or foot reaches into that band, as a
// hand-built screen's scroll view fills the screen. Layout is the area's,
// unchanged: only where the page is drawn moves.
#if os(iOS) || os(tvOS)
import UIKit

extension UIScrollView {
    /// The content point at the top-left of what the page lays out under:
    /// the scroll, and for a page drawn past its area its margins. A content
    /// point less it is a point of the kernel's viewport (a box, `clientX`);
    /// a viewport point plus it is a content point.
    package var pageOrigin: CGPoint {
        let m = (self as? Viewport)?.pageMargins ?? .zero
        return CGPoint(x: contentOffset.x + m.left, y: contentOffset.y + m.top)
    }
    /// What the page lays out under, in content coordinates: the bounds less
    /// those margins, where something is shown clear of the status bar and
    /// the home indicator.
    package var pageBounds: CGRect { bounds.inset(by: (self as? Viewport)?.pageMargins ?? .zero) }
    /// Its size.
    package var pageSize: CGSize { pageBounds.size }
}

extension Presenter {
    /// The bands past the page's area the viewport takes for a page with no
    /// container (D1): the status bar's and the home indicator's, and the
    /// sides' in landscape. The document sits inside them and its content is
    /// that much larger, so its offsets are the area's. Zero where the
    /// viewport is the area (a container, `viewport-fit=cover`, tvOS, the
    /// agent's explicit size).
    package var pageMargins: UIEdgeInsets {
        get { (viewport as? Viewport)?.pageMargins ?? .zero }
        set { (viewport as? Viewport)?.pageMargins = newValue }
    }
    /// The page's area in the viewport's superview, against which the
    /// keyboard's overlap is measured.
    package var pageFrame: CGRect { viewport.frame.inset(by: pageMargins) }

    /// Whether `route`'s side reach and mirrors can be read from one layout: every covers report answered, so the
    /// kernel's boxes are laid out for the covers Exact holds, and the route's own safe area reported. Otherwise the
    /// three readings `sideReach` and `sideExtension` compare (the covers, UIKit's safe area, the boxes) come from two
    /// layouts, and a side they disagree on reads as none: a mirror goes and comes back, or reaches only part of the
    /// way. A pass that finds a route unsettled keeps what is placed, and `releaseHeldSides` runs it again.
    private func sidesSettled(in route: any RouteSurface) -> Bool {
        guard navigation.coversAnswerOwed || route.safeAreaPending else { return true }
        sidesHeld = true
        return false
    }

    /// Runs the edge pass again where one kept a route's sides as they were: called where a covers answer is counted
    /// and where a route's layout has reported its covers, the two moments its readings come to agree. What is still
    /// unsettled then is kept, and held again.
    package func releaseHeldSides() {
        guard sidesHeld else { return }
        sidesHeld = false
        reachPageEdges()
    }

    /// Each scroller's bands (LLP 1130 D3, LLP 1131 D2): at the page's area's
    /// edges, through the status bar's and the home indicator's; through the
    /// control bars between it and its page's or route's edge; none for every
    /// other. After a batch's frames or a change of the viewport or its margins.
    package func reachPageEdges() {
        let m = pageMargins, area = viewportSize
        // Control bars are iOS 26's, where UIKit draws the edge effect over them (LLP 1131 D4).
        var judge: ControlBars? = ControlBars(self)
        #if os(tvOS)
        judge = nil
        #else
        if #unavailable(iOS 26.0) { judge = nil }
        #endif
        var bars: [(bar: NodeView, scroller: NodeView, over: NodeView, edge: UIRectEdge)] = []
        var routes: [ObjectIdentifier: (top: UIScrollView?, bottom: UIScrollView?)] = [:]
        for id in scrollers {
            guard let v = views[id] else { continue }
            var found = Bands(), own = UIEdgeInsets.zero, sides = UIEdgeInsets.zero
            if let sv = v.scrollView, (sv as? ScrollView)?.scrollsY ?? true, v.window != nil {
                if let route = ViewPresentation.controllers(for: v, layout: true).lazy.compactMap({ $0 as? any RouteSurface }).first(where: { $0.hosting === navigation && v.isDescendant(of: $0.node) }) {
                    // Read from one layout, or kept as last read so, with the bars it lifts (`sidesSettled`)
                    let settled = sidesSettled(in: route)
                    if !settled, let read = routeBandsRead[v.id] { found = read } else if let judge { found = routeBands(of: v, sv, in: route, judge) }
                    if settled { routeBandsRead[v.id] = found }
                    #if os(iOS)
                    if route.edgeScroll === v, let top = keyboardTop,
                       abs(route.node.convert(route.node.bounds, to: nil).maxY - top) < 1 {
                        found.band.bottom += keyboardAccessoryHeight
                    }
                    #endif
                    own = found.band
                    // UIKit clips the inherited safe area at the node's layout box,
                    // even though its scroll view draws the band outside that box.
                    if !route.ridingBars.isEmpty { own.top += min(found.band.top, route.surface.safeAreaInsets.top) }
                    var r = routes[ObjectIdentifier(route)] ?? (nil, nil)
                    // The bar follows the route's scroller drawn under it, as UIKit's follows a list that is the controller's
                    // own: the automatic one, which an app's selection overrides until it gives the edge back with nil.
                    if !found.top.isEmpty || found.band.top > 0.5, navigation.automaticContentScroller(of: route) === v { r.top = sv }
                    if !found.bottom.isEmpty || found.band.bottom > 0.5 { r.bottom = sv }
                    routes[ObjectIdentifier(route)] = r
                    sides = settled ? sideReach(of: v, in: route.node) : v.sideInset
                } else if let results = navigation.searchResultsMount, results.root.scrollerAtTop() === v,
                          let area = results.mount.superview {
                    // The scroller at a search's results' top runs under the bars above them to the top of their view and
                    // takes that band as its inset, as a UIKit results controller's list does (LLP 1123 D13, D14)
                    found.band.top = max(0, results.mount.frame.minY - area.bounds.minY)
                    own = found.band
                } else { found = pageBands(of: v, sv, margins: m, area: area, judge); own = found.band }
            } else if v.scrollView != nil, v.window != nil,
                      let route = ViewPresentation.controllers(for: v, layout: true).lazy.compactMap({ $0 as? any RouteSurface }).first(where: { $0.hosting === navigation && v.isDescendant(of: $0.node) }) {
                // A row that scrolls sideways inside the route's scroller runs under the sides that scroller reaches
                sides = sidesSettled(in: route) ? nestedSideReach(of: v, in: route.node) : v.sideInset
            }
            if v.pageBand != found.band || v.bandInset != own { v.setPageBand(found.band, inset: own) }
            v.setSideReach(sides)
            bars += found.topLifts.map { ($0.bar, v, $0.over, .top) } + found.bottomLifts.map { ($0.bar, v, $0.over, .bottom) }
        }
        #if os(iOS)
        // A picture that names edges to mirror on reaches its route's side where the kernel gives it no extension
        for v in NodeView.namesExtension.allObjects where v.presenter === self && v.props["boxExtension"] == nil && v.window != nil {
            let route = ViewPresentation.controllers(for: v, layout: true).lazy.compactMap({ $0 as? any RouteSurface })
                .first(where: { $0.hosting === navigation && v.isDescendant(of: $0.node) })
            if let route, !sidesSettled(in: route) { continue }
            let out = route.map { sideExtension(of: v, in: $0.node) } ?? .zero
            if out != v.extras?.extensionAsked ?? .zero { v.setExtension(out) }
        }
        // The bar's and the bottom bar's own edge effects follow a banded scroller (D2).
        for c in navigation.routeSurfaces.values {
            let r = routes[ObjectIdentifier(c)]
            c.bandEdges(top: r?.top, bottom: r?.bottom)
        }
        #endif
        ControlBars.sync(bars, in: self)
        routeBandsRead = routeBandsRead.filter { views[$0.key] != nil }
    }

    /// A scroller's bands, and the control bars it is drawn through on each
    /// edge, each with the sibling it is lifted over (`ControlBars.lifts`).
    package struct Bands {
        package var band = UIEdgeInsets.zero
        var topLifts: [ControlBars.Lift] = [], bottomLifts: [ControlBars.Lift] = []
        package var top: [NodeView] { topLifts.map(\.bar) }
        package var bottom: [NodeView] { bottomLifts.map(\.bar) }
        package init(band: UIEdgeInsets = .zero) { self.band = band }
        init(band: UIEdgeInsets, top: [ControlBars.Lift], bottom: [ControlBars.Lift]) { (self.band, topLifts, bottomLifts) = (band, top, bottom) }
    }

    /// A page's scroller, laid out in the document with nothing between them
    /// that clips, transforms, scrolls or hides. LLP 1130 D3: an edge at the
    /// area's edge reaches through the margin past it (the bottom one only in
    /// a document no taller than the area). LLP 1131 D2: where only control
    /// bars of its root's are between it and the area's edge, that edge
    /// reaches the area's edge and the margin, provided the other edge is
    /// banded or open too.
    private func pageBands(of v: NodeView, _ sv: UIScrollView, margins m: UIEdgeInsets, area: CGSize, _ judge: ControlBars?) -> Bands {
        var page: NodeView?
        guard Self.climb(from: v, to: root, { c, node in
            // The scroller's own clip gives way to its band where its scroll view holds what it draws (`clipsItself`)
            let clips = c === v ? c.clipsToBounds && !v.scrollHoldsContent : c.clipsToBounds || c is UIScrollView
            page = node
            return !c.isHidden && c.transform.isIdentity && !clips
        }), !root.clipsToBounds, let page else { return Bands() }
        let r = v.convert(v.bounds, to: root), fits = root.bounds.height <= area.height + 0.5
        let atTop = r.minY <= 0.5, atFoot = r.maxY >= area.height - 0.5 && fits
        let margins = Bands(band: UIEdgeInsets(top: atTop ? m.top : 0, left: 0, bottom: atFoot ? m.bottom : 0, right: 0))
        // Bands only with both edges' effects shown: a hidden edge is neither banded nor open, at the area's edge too (LLP 1131 D2)
        guard let judge, !v.edgeEffectHidden(.top), !v.edgeEffectHidden(.bottom) else { return margins }
        guard let top = atTop ? [] : judge.lifts(of: v, in: page, top: true), let bottom = atFoot ? [] : judge.lifts(of: v, in: page, top: false),
              !top.isEmpty || !bottom.isEmpty, page.frame.minY <= 0.5, page.frame.maxY >= area.height - 0.5, fits,
              Self.over(top), Self.over(bottom) else { return margins }
        // Both edges reach the page's: an open one through the root's padding too (D2).
        let band = UIEdgeInsets(top: max(0, r.minY) + m.top, left: 0, bottom: max(0, area.height - r.maxY) + m.bottom, right: 0)
        guard Self.drawn(band, v, sv) else { return margins }
        return Bands(band: band, top: top, bottom: bottom)
    }

    /// Visits `v` and the views above it, below `top`, innermost first, while `visit` answers true; whether it came to `top`.
    static func climb(from v: UIView, to top: UIView, _ visit: (UIView, NodeView?) -> Bool) -> Bool {
        var at: UIView? = v
        while let c = at, c !== top {
            guard visit(c, c as? NodeView) else { return false }
            at = c.superview
        }
        return at === top
    }

    /// A route's scroller (LLP 1131 D2): with its top banded or open, an edge
    /// with control bars between it and the route's edge, or an open one,
    /// reaches the route's edge, the covers included, when either edge has
    /// bars or the open top is under the bar (`controlBands`); an edge the
    /// bar's collapse or the bottom edge already took is there already, so
    /// the collapse scroller is judged as its title's riders are. Under a
    /// large title whose eligible top bars do not ride its safe area, the top
    /// keeps its place, as a hand-built table's under a fixed header does, and
    /// an open foot is still reached (`openFoot`), as it takes no part in the
    /// title. None is reached while riders leave the route a top cover.
    private func routeBands(of v: NodeView, _ sv: UIScrollView, in c: any RouteSurface, _ judge: ControlBars) -> Bands {
        let apart = c.collapseScroll !== v
        #if os(iOS)
        if let nav = c.navigationController, navigation.routeShowsBar(c, in: nav), c.navigationItem.largeTitleDisplayMode == .always, c.ridingBars.isEmpty {
            return openFoot(of: v, sv, in: c.node, judge, apart: apart) ?? Bands()
        }
        #endif
        if !c.ridingBars.isEmpty, navigation.padsTop(c) { return Bands() }
        return controlBands(of: v, in: c.node, judge, apart: apart)
    }

    /// Collapse adoption and banding must agree about both edges and paint
    /// order: a large title's riders (`apart` false) need every edge banded
    /// or open. Otherwise a bottom edge with more than bars under the scroller
    /// (a filled composer) keeps its place and does not keep the top from its
    /// bars or the bar, as a hand-built table runs under its navigation bar
    /// whatever is pinned under it; an open top under the route's cover (the
    /// bar) is reached with no bars at all, as a thread in a box with its
    /// floating button is. A separate scroller with an open foot over the route's
    /// bottom cover draws under the tab bar the same way (#223).
    /// A top with more than bars over the scroller keeps
    /// both edges where they are (a footer under it keeps the bottom cover).
    package func controlBands(of v: NodeView, in route: NodeView, _ judge: ControlBars, apart: Bool = false) -> Bands {
        guard let sv = v.scrollView else { return Bands() }
        let r = v.convert(v.bounds, to: route)
        let top = judge.lifts(of: v, in: route, top: true), bottom = judge.lifts(of: v, in: route, top: false)
        // More than bars over the scroller keeps its top where it is; an open foot still reaches the route's bottom
        if top == nil, let foot = openFoot(of: v, sv, in: route, judge, apart: apart) { return foot }
        guard let top, apart || bottom != nil else { return Bands() }
        let underBar = apart && top.isEmpty && r.minY > 0.5
        var overCover = false
        if apart, bottom?.isEmpty == true, case .edges(let e)? = navigation.covers[route.id] { overCover = e.bottom > 0.5 && route.bounds.height - r.maxY > 0.5 }
        guard !top.isEmpty || bottom?.isEmpty == false || underBar || overCover,
              Self.over(top), Self.over(bottom ?? []) else { return Bands() }
        let band = UIEdgeInsets(top: max(0, r.minY), left: 0, bottom: bottom == nil ? 0 : max(0, route.bounds.height - r.maxY), right: 0)
        return Self.drawn(band, v, sv) ? Bands(band: band, top: top, bottom: bottom ?? []) : Bands()
    }

    /// The band at a scroller's open foot over its route's bottom cover, apart from a title's collapse
    /// (`apart`), as a hand-built table below a fixed header runs under its tab bar (#223).
    private func openFoot(of v: NodeView, _ sv: UIScrollView, in route: NodeView, _ judge: ControlBars, apart: Bool) -> Bands? {
        let r = v.convert(v.bounds, to: route)
        guard apart, judge.lifts(of: v, in: route, top: false)?.isEmpty == true, case .edges(let e)? = navigation.covers[route.id],
              e.bottom > 0.5, route.bounds.height - r.maxY > 0.5 else { return nil }
        let band = UIEdgeInsets(top: 0, left: 0, bottom: route.bounds.height - r.maxY, right: 0)
        return Self.drawn(band, v, sv) ? Bands(band: band) : Bands()
    }

    /// A bar ranked under the sibling it is lifted over by a nonzero `z-index`
    /// written on either cannot be over it (D3). A scroller inside that sibling
    /// is ranked only among its own siblings.
    private static func over(_ lifts: [ControlBars.Lift]) -> Bool {
        let orders = { (n: NodeView) in n.wrote("z_index") && (n.style["z_index"]?.number ?? 0) != 0 }
        return lifts.allSatisfy { $0.bar.paintRank >= $0.over.paintRank || !orders($0.bar) && !orders($0.over) }
    }

    /// A virtualized list draws rows a port past its own (D5): a longer band is not taken. Its port is its box, past it
    /// by its scroll view's outset once it has reach, less the part of its insets it does not draw through
    /// (`ListHosting.drawnThrough`).
    private static func drawn(_ band: UIEdgeInsets, _ v: NodeView, _ sv: UIScrollView) -> Bool {
        guard let lists = v.presenter?.collections, lists.owns(v.id) else { return true }
        let i = sv.adjustedContentInset, o = v.reachesDown ? v.scrollOutset : .zero
        let through = lists.drawnThrough(v.id) ?? v.scrollDrawnThrough(sv)
        let port = v.bounds.height + o.top + o.bottom - (i.top - through.top) - (i.bottom - through.bottom)
        return band.top <= port + 0.5 && band.bottom <= port + 0.5
    }
}

extension NodeView {
    /// The vertical scroller at this box's top, itself or through boxes each at their parent's top (this box's content
    /// box, a deeper box's bounds), as layout put them: what runs under a band above it and takes it as its inset.
    package func scrollerAtTop(root: Bool = true) -> NodeView? {
        if scrollsVertically, scrollView != nil { return self }
        let top = root ? contentBox().minY : bounds.minY
        for case let child as NodeView in container.subviews where !child.isHidden
            && convert(ControlBars.laid(child), from: child.superview).minY <= top + 0.5 {
            if let found = child.scrollerAtTop(root: false) { return found }
        }
        return nil
    }

    /// Reach into `band` past the box: the scroll view's frame grows by it
    /// and its `contentInset` by `inset` (all of it unless said), so the content stays where it was, and
    /// the logical `scrollTop` (`scrollTopInset`) is kept across the change;
    /// a list following its end, or a virtualized list at its end, stays there.
    package func setPageBand(_ band: UIEdgeInsets, inset own: UIEdgeInsets? = nil) {
        // The scroller's frame, insets and offset move as one: inside an animation UIKit has open, only if the last frame showed it
        moveOrPlace { bandScroll(band, inset: own) }
    }
    /// Reach (LLP 1123 D13): the scroll view's frame grows past the box by `reach` on each edge,
    /// as the kernel's terms give it, keeping CSS `scrollTop` and `scrollLeft` unclamped. D14's
    /// writer, called next, measures every term from the reached frame, writes the insets that put
    /// the content back where layout put it, and clamps the offset to the range they make; so
    /// activation applies reach first and the writer after it, as reach grows and as it shrinks.
    package func setReach(_ reach: UIEdgeInsets) {
        guard scrollView != nil else { reachBox(reach); return }
        let changed = !reachGiven || reach != self.reach
        setSideReach(.zero) // the kernel's takes its place
        if !reachGiven { more.reachGiven = true }
        // The scroller's frame and offset move as one: inside an animation UIKit has open, only if the last frame showed it
        moveOrPlace { reachScroll(reach) }
        // A grouped list's geometry, its cards' margins and side safe area among it, follows a new answer now, not at its next batch
        if changed, groupedOwner { presenter?.groupedLists?.geometryChanged(id) }
    }
    /// The scroll view's move, its `contentInset` with it where that holds the reach (`sideInset`).
    func reachScroll(_ reach: UIEdgeInsets) {
        guard let sv = scrollView, reach != self.reach else { return }
        let top = sv.contentOffset.y + scrollTopInset(sv), left = sv.contentOffset.x + scrollLeftInset(sv), held = sideInset
        let mark = presenter?.collections.portMark(id)
        defer { if let mark { presenter?.collections.portMoved(id, since: mark) } }
        more.reach = reach
        if sideInset != held {
            let moved = sideInset.less(held)
            sv.contentInset = sv.contentInset.adding(moved)
            // The horizontal indicator's track keeps inside them, and the vertical indicator takes no side (D14)
            sv.horizontalScrollIndicatorInsets = sv.horizontalScrollIndicatorInsets.adding(moved)
        }
        // A layout transition's surface that took the clip over keeps it until it ends (`endSurface`)
        if surface?.clippedSelf != true, clipsToBounds != clipsItself { clipsToBounds = clipsItself }
        sv.frame = scrollFrame
        syncScrollCorner()
        fitScroll()
        sv.contentOffset = PixelGrid.offset(CGPoint(x: left - scrollLeftInset(sv), y: top - scrollTopInset(sv)), in: sv, clamped: false)
    }
    private func bandScroll(_ band: UIEdgeInsets, inset own: UIEdgeInsets?) {
        guard let sv = scrollView else { return }
        let own = own ?? band
        let end = { max(-sv.adjustedContentInset.top, sv.contentSize.height + sv.adjustedContentInset.bottom - sv.bounds.height) }
        // A virtualized list at its end stays there too. Its runner follows the end
        // (`paragraph.rs` keeps `scrollFollowEnd` from this view), but cannot see a
        // band handed to UIKit's inset: a list that appears in a route mid-push grows
        // under the bar as the push lands, its port keeps its size, and the kept
        // scrollTop would only move the offset, which reads as the reader leaving
        // the end.
        let follows = props["scrollFollowEnd"] == "true" || presenter?.collections.owns(id) == true
        // A list that keeps its end judges by its held end (`ScrollView.endContent`), which no writer before this one
        // moved; another follower, from the offset it finds
        let held = (sv as? ScrollView).flatMap { $0.keepsEnd ? $0 : nil }
        let atEnd = follows && (held.map { $0.restsAtEnd } ?? (sv.contentOffset.y >= end() - 1 && !authorOwnsScroll(sv)))
        let oldOwn = bandInset, top = sv.contentOffset.y + scrollTopInset(sv), mark = presenter?.collections.portMark(id)
        more.pageBand = band; more.bandInset = own
        // A layout transition's surface that took the clip over keeps it until it ends (`endSurface`)
        if surface?.clippedSelf != true, clipsToBounds != clipsItself { clipsToBounds = clipsItself }
        sv.frame = scrollFrame
        syncScrollCorner()
        var inset = sv.contentInset, bars = sv.verticalScrollIndicatorInsets
        inset.top += own.top - oldOwn.top; inset.bottom += own.bottom - oldOwn.bottom
        bars.top += own.top - oldOwn.top; bars.bottom += own.bottom - oldOwn.bottom
        sv.contentInset = inset
        sv.verticalScrollIndicatorInsets = bars
        // UIKit's indicator adjustment would add its own top and bottom to the band; the scroll view adds its safe area
        // instead while it is off (`SafeIndicatorTerm`)
        if let scroll = sv as? any SafeIndicators, scroll.automaticallyAdjustsScrollIndicatorInsets != (own == .zero) {
            scroll.automaticallyAdjustsScrollIndicatorInsets = own == .zero
        }
        fitScroll()
        if atEnd { sv.layoutIfNeeded() }
        let kept = atEnd ? (held?.heldEnd(under: sv.adjustedContentInset) ?? end()) : top - scrollTopInset(sv)
        sv.contentOffset = PixelGrid.offset(CGPoint(x: sv.contentOffset.x, y: kept), in: sv, clamped: !sv.isTracking && !sv.isDragging && !sv.isDecelerating)
        // Offsets a layout in flight saved to restore are native: they move with the inset.
        let moved = own.top - oldOwn.top
        if var saved = beforeLayoutScroll { saved.offset.y -= moved; saved.topInset += moved; beforeLayoutScroll = saved }
        if var followed = followedScroll { followed.top -= moved; followed.port += moved; followedScroll = followed }
        if let mark { presenter?.collections.portMoved(id, since: mark) }
    }
}
#endif
