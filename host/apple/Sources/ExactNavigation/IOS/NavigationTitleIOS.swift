// @ref LLP 1075.003 §9.10 — what a route's authored header and the root's
// tablist say about the bars beyond a title and items, declared, with no
// module: the heading's group as a richer title (an avatar, a subtitle, a
// press), and the tab bar hidden for a route pushed while the authored
// tablist is. The web, macOS, Linux and the agent paint what is authored,
// which is where each rule comes from.
// @ref LLP 1115.000 D5.2, D5.3 — which routes show the bar (`routeShowsBar`,
// by `NavigationRules.bar`): each route's own header, the system Back alone
// on a pushed route with none, and no bar where the route says so.
#if os(iOS) || os(tvOS)
import UIKit
import ExactKit

/// The heading's group in a header-shaped route: the element around the
/// heading that holds no bar item, search field or tablist — or the
/// pressable element around it, which a tap on the title presses — else
/// the header itself (LLP 1116 D2). Before the heading, a filled box
/// holding a text or a symbol is the title's avatar (in a wrapper group
/// only: a box beside the heading in the header is no avatar); after it,
/// the first text is its subtitle.
struct HeaderTitle: Equatable {
    let id: UInt32, testId: String?
    let heading: NodeView
    let titleLabel: String?
    /// The projected font for equality; the view resolves unsaid metrics
    /// again in its own traits when Dynamic Type changes.
    let font: UIFont?
    let family: Int?
    /// The heading's own tint where its colour is the tint: the `accent-color` written at or above
    /// it below its route. Nil where it draws the bar's.
    let accent: UIColor?
    let avatar: BadgeFace?
    let subtitle: String
    /// The nodes the title shows besides the heading: the avatar's box and
    /// the subtitle's text or glyph line (`HeaderShape.placed`).
    let placed: [NodeView]
    /// The subtitle as a line of symbols and texts, in order, when it is one
    /// (a box of symbol images and texts after the heading): Signal's "🔕 Muted
    /// ⏱ 1w". Empty for a plain text subtitle.
    let glyphs: [Glyph]
    let titleGlyphs: [TitleGlyph]
    struct TitleGlyph: Equatable {
        let name: String
        let before: Bool
        let light: [Double]?, dark: [Double]?
        var source: String { "\(name)/\(before)/\(light ?? [])/\(dark ?? [])" }
    }
    /// What VoiceOver reads for the subtitle: the glyph line's `aria-label`
    /// when it has one (a timer's "1w" means little alone), else its spoken
    /// words, else the words it draws.
    let spoken: String
    /// The glyph line's authored direction is right to left.
    let rtl: Bool
    struct Glyph: Equatable { let symbol: String?; let text: String }
    /// The element a tap on the title presses.
    let tap: UInt32?
    let accessibilityDisabled: Bool
    /// Nodes strictly below `header` whose presented opacity mirrors onto the
    /// title view (`content`, `avatar`, `title`, `subtitle`; LLP 1075.003 §9.10).
    let groupOpacityNodes: [NodeView]
    let avatarOpacityNodes: [NodeView]
    let headingOpacityNodes: [NodeView]
    let subtitleOpacityNodes: [NodeView]
    let opacityNodeIDs: [UInt32]
    let tracksOpacity: Bool

    /// `apart`: the nodes the title never reads (the items, the readouts, the
    /// search field, the tablist); `kept`: the opted-out nodes, which stay in
    /// the page.
    init?(header: NodeView, heading: NodeView, tap: NodeView?, apart: [NodeView], kept: [NodeView] = [], family: Int? = nil) {
        // The heading's ancestors below the header, innermost first.
        var chain: [NodeView] = [], at = heading.superview
        while let view = at, view !== header {
            if let node = view as? NodeView { chain.append(node) }
            at = view.superview
        }
        // No wrapper qualifies (the heading is the header's own child, or
        // what wraps it holds a bar item): the header is the group, whose
        // walk passes over the items, the search field and the tablist as
        // controls (LLP 1116 D2, amending LLP 1075.003 §9.10).
        // Inside, in the authored tree: a readout the bar lifted is still in its box.
        func inside(_ node: NodeView, _ box: NodeView) -> Bool {
            node.presenter?.logicalAncestry(of: node).contains { $0 === box } ?? node.isDescendant(of: box)
        }
        let wrapper = tap ?? chain.last(where: { a in !apart.contains { inside($0, a) } })
        let group = wrapper ?? header
        // An `accent-color` at or above the route is the bar's to take (`showNavigationBar`), which
        // a hatch's tint replaces; one below it is the title's own. The header is the route's first
        // child (`HeaderRule`).
        let barOwner = header.authoredLine.first { $0 !== header } ?? header
        var avatar: BadgeFace?, avatarNode: NodeView?, subtitle = "", subtitleNode: NodeView?, glyphs: [Glyph] = [], passed = false, spoken = "", rtl = false
        var placed: [NodeView] = []
        // A hosted element the bar lifted is read at its place: the title may take it.
        func shown(_ node: NodeView) -> [NodeView] {
            node.authoredChildNodes.filter { $0.style["display"]?.string != "none" }
        }
        /// A passive box: no button, no press, no fill (a pill or badge
        /// keeps its own look, so it is no line of glyphs).
        func passive(_ node: NodeView) -> Bool {
            !node.isButton && !node.actsAsButton && !node.handlers.contains("press") && node.channels("background_color") == nil
        }
        func words(_ node: NodeView) -> String? {
            guard node.isParagraph else { return nil }
            let text = node.drawnContent
            return text.unicodeScalars.allSatisfy(\.properties.isWhitespace) ? nil : text
        }
        var titleGlyphs: [TitleGlyph] = [], headingImages: [NodeView] = []
        if let row = heading.superview as? NodeView, row.style["display"]?.string == "flex",
           (row.style["flex_direction"]?.string ?? "row") == "row" {
            let children = shown(row).filter { child in !apart.contains { $0 === child } }
            if children.allSatisfy({ $0 === heading || passive($0) && $0.kind == "image" && $0.faceSymbol != nil }) {
                var before = true
                for child in children {
                    if child === heading { before = false; continue }
                    guard let name = child.faceSymbol else { continue }
                    headingImages.append(child)
                    let tinted = child.ownColor("tint_color") != nil
                    titleGlyphs.append(TitleGlyph(name: name, before: before,
                        light: tinted ? child.carriedChannels("tint_color", dark: false) : nil,
                        dark: tinted ? child.carriedChannels("tint_color", dark: true) : nil))
                }
            }
        }
        /// A passive box of symbol images and texts only, one of each at
        /// least: a glyph line. A symbol with no name or an empty text adds
        /// nothing and costs the line nothing; any other child is not one.
        /// With the line, the children it is drawn from and the words it says.
        func line(_ node: NodeView) -> (glyphs: [Glyph], drawn: [NodeView], spoken: String)? {
            guard !node.isParagraph, passive(node) else { return nil }
            var out: [Glyph] = [], drawn: [NodeView] = [], spokenWords: [String] = [], symbols = false
            for child in shown(node) {
                // A readout beside the glyphs is its own item.
                if apart.contains(where: { $0 === child }) { continue }
                guard passive(child) else { return nil }
                drawn.append(child)
                if child.kind == "image", child.props["imageSource"]?.hasPrefix("symbol:") == true {
                    // A symbol source counts toward the shape even while its
                    // name is blank, so the line keeps its texts and label.
                    symbols = true
                    if let name = child.faceSymbol { out.append(Glyph(symbol: name, text: "")) }
                } else if child.isParagraph {
                    if let text = words(child) {
                        out.append(Glyph(symbol: nil, text: text))
                        let spoken = child.spokenContent
                        if !spoken.isEmpty { spokenWords.append(spoken) }
                    }
                } else { return nil }
            }
            guard symbols, out.contains(where: { $0.symbol == nil }) else { return nil }
            return (out, drawn, spokenWords.joined(separator: "  "))
        }
        /// A control or a link is its own (a bar item), not the title's to
        /// read, unless it holds the heading (the pressable group).
        func control(_ node: NodeView) -> Bool {
            (node.isButton || node.actsAsButton || node.handlers.contains("press")) && !heading.isDescendant(of: node)
        }
        func take(_ child: NodeView, _ line: (glyphs: [Glyph], drawn: [NodeView], spoken: String)) {
            let pieces = line.glyphs
            glyphs = pieces
            subtitleNode = child
            // The line, unless an opted-out node in it stays in the page: then
            // what the title draws of it, which the bar hides, and not the rest.
            if kept.contains(where: { inside($0, child) }) { placed += line.drawn } else { placed.append(child) }
            subtitle = pieces.compactMap { $0.symbol == nil ? $0.text : nil }.joined(separator: "  ")
            spoken = child.authoredLabel ?? line.spoken
            rtl = child.style["direction"]?.string == "rtl"
        }
        func walk(_ node: NodeView) {
            for child in shown(node) {
                if child === heading { passed = true; continue }
                if headingImages.contains(where: { $0 === child }) { placed.append(child); continue }
                // A bar item, a readout among them, is not the title's to read.
                if control(child) || apart.contains(where: { $0 === child }) { continue }
                // A box holding one is no avatar; a row of glyphs beside a
                // readout is still the glyph line, without it; else what it
                // holds is read alone.
                if apart.contains(where: { inside($0, child) }) {
                    if passed, subtitle.isEmpty, let pieces = line(child) { take(child, pieces); continue }
                    if !(passed && child.channels("background_color") != nil) { walk(child) }
                    continue
                }
                if wrapper != nil, !passed, avatar == nil, !heading.isDescendant(of: child),
                   let face = BadgeFace(box: child, authored: true, barOwner: barOwner) {
                    avatar = face; avatarNode = child; placed.append(child); continue
                }
                if passed, subtitle.isEmpty, let text = words(child) {
                    subtitle = text
                    spoken = child.authoredLabel ?? child.spokenContent
                    subtitleNode = child
                    placed.append(child)
                    continue
                }
                if passed, subtitle.isEmpty, let pieces = line(child) { take(child, pieces); continue }
                // After the heading, a filled box (a pill, a badge) keeps its
                // own look: nothing in it is the subtitle.
                if passed, child.channels("background_color") != nil { continue }
                walk(child)
            }
        }
        walk(group)
        func chainWithinTitle(from node: NodeView) -> [NodeView] {
            guard let wrapper else { return [node] }
            var out: [NodeView] = []
            for n in node.authoredLine {
                if n === header { break }
                out.append(n)
                if n === wrapper { break }
            }
            return out
        }
        let headingChain = chainWithinTitle(from: heading)
        let avatarChain = avatarNode.map(chainWithinTitle) ?? []
        let subtitleChain = subtitleNode.map(chainWithinTitle) ?? []
        var partChains: [[NodeView]] = [headingChain]
        if avatarNode != nil { partChains.append(avatarChain) }
        if subtitleNode != nil { partChains.append(subtitleChain) }
        let groupOpacityNodes = headingChain.filter { candidate in
            partChains.allSatisfy { part in part.contains { $0 === candidate } }
        }
        let avatarOpacityNodes = avatarChain.filter { candidate in !groupOpacityNodes.contains { $0 === candidate } }
        let headingOpacityNodes = headingChain.filter { candidate in !groupOpacityNodes.contains { $0 === candidate } }
        let subtitleOpacityNodes = subtitleChain.filter { candidate in !groupOpacityNodes.contains { $0 === candidate } }
        var seenOpacity = Set<UInt32>(), allOpacityNodes: [NodeView] = []
        for node in groupOpacityNodes + avatarOpacityNodes + headingOpacityNodes + subtitleOpacityNodes where seenOpacity.insert(node.id).inserted {
            allOpacityNodes.append(node)
        }
        let tracksOpacity = allOpacityNodes.contains { $0.wrote("opacity") || $0.wrote("animation") || $0.presentedOpacity < 0.999 }
        // A wrapper around the heading alone adds nothing to the title unless
        // it or its heading tracks opacity (LLP 1075.003 §9.10).
        guard tap != nil || avatar != nil || !subtitle.isEmpty || !titleGlyphs.isEmpty || tracksOpacity else { return nil }
        id = group.id
        testId = group.props["testId"]
        self.family = family
        self.heading = heading
        let spokenHeading = heading.spokenContent
        titleLabel = heading.authoredLabel ?? (spokenHeading.isEmpty ? nil : spokenHeading)
        font = heading.authoredTitleFont(over: .preferredFont(forTextStyle: .headline, compatibleWith: heading.traitCollection))
        accent = heading.ownColor("text_color")?.tintAlpha == nil ? nil : heading.accent(below: barOwner)
        self.avatar = avatar
        self.subtitle = subtitle
        self.placed = placed
        self.glyphs = glyphs
        self.titleGlyphs = titleGlyphs
        self.spoken = spoken.isEmpty ? subtitle : spoken
        self.rtl = rtl
        self.tap = tap?.id
        accessibilityDisabled = tap?.ariaUnavailable == true
        self.groupOpacityNodes = groupOpacityNodes
        self.avatarOpacityNodes = avatarOpacityNodes
        self.headingOpacityNodes = headingOpacityNodes
        self.subtitleOpacityNodes = subtitleOpacityNodes
        opacityNodeIDs = allOpacityNodes.map(\.id)
        self.tracksOpacity = tracksOpacity
    }

    /// Whether the title is a drawn title view rather than UIKit's own
    /// title and subtitle: an avatar, a press, a glyph line, tracked opacity,
    /// or any subtitle before iOS 26, which has no `navigationItem.subtitle`.
    var drawn: Bool {
        var subtitled = false
        if #available(iOS 26.0, *) { subtitled = true }
        return avatar != nil || tap != nil || !glyphs.isEmpty || !titleGlyphs.isEmpty || tracksOpacity || !subtitled
    }

    /// Everything the title is drawn and named from but `accent`: what a route's projection compares.
    var source: String {
        let typography = font.map { "\($0.fontName)/\($0.pointSize)/\(TextEngine.controlWeight($0))" } ?? ""
        return "\(id):\(avatar?.source ?? ""):\(titleLabel ?? ""):\(subtitle):\(spoken):\(rtl):\(glyphs.map { "\($0.symbol ?? "")/\($0.text)" }.joined(separator: "\u{1F}")):\(tap ?? 0):\(accessibilityDisabled):\(titleGlyphs.map(\.source).joined(separator: "\u{1F}")):\(typography):\(tracksOpacity)"
    }
    static func == (a: HeaderTitle, b: HeaderTitle) -> Bool {
        a.source == b.source && a.font == b.font && a.family == b.family && a.accent === b.accent
    }

    static func holdsHeading(_ node: NodeView) -> Bool {
        node.container.subviews.contains { child in
            guard let child = child as? NodeView else { return false }
            return child.isHeading || holdsHeading(child)
        }
    }
}

extension HeaderShape {
    /// The header a route's bar is projected from in the app: its shape,
    /// unless the route says it has no bar (`navigationBar="none"`, LLP
    /// 1115.000 D5.2), where its header paints in the page as written, or
    /// its header is hidden as authored (`display: none`): a header the web
    /// does not show is no bar's (§9.10), and its route is one with no
    /// header. Both are the shared rule's (`HeaderRule`, `projected`).
    static func bar(of route: NodeView, back: String? = nil, backIsUIKits: Bool = true) -> HeaderShape? {
        HeaderShape(route: route, back: back, backIsUIKits: backIsUIKits, projected: true, routeFamily: true)
    }

    /// The heading's group as the bar shows it (§9.10). A tablist's
    /// segments take the title view first (§9.8): beside them a group
    /// shows only as UIKit's own subtitle (iOS 26), never drawn.
    static func presented(_ group: HeaderTitle?, segments: NodeView?) -> HeaderTitle? {
        guard let group else { return nil }
        return segments == nil || !group.drawn ? group : nil
    }

    /// Whether the bar shows `node`, a node of the header it replaces, or
    /// stands for it (LLP 1116 D2): a node it places, one inside such a
    /// node (a button's face), or one holding one (the header, a wrapper).
    /// Everything else in the header is hidden with it on iOS, which the
    /// agent says under its own chrome (`unshownByBar`). A node outside the
    /// header, or one the web does not show either (`display: none`), is
    /// not the bar's to judge.
    func presents(_ node: NodeView) -> Bool {
        if authored.contains(where: { Self.inside(node, $0) }) { return true }
        guard node === header || node.isDescendant(of: header) else { return true }
        var at: UIView? = node
        while let view = at, view !== header.superview {
            if (view as? NodeView)?.style["display"]?.string == "none" { return true }
            // A menu or dialog written in the header is the top layer's, as
            // the shared rule reads it (`fact::LAYER`): shown when opened.
            if let box = view as? NodeView, box.props["popover"] != nil || box.props["semanticTag"] == "dialog" { return true }
            at = view.superview
        }
        // A hosted element the bar lifted is still in its box in the authored tree.
        return placed.contains { node === $0 || node.isDescendant(of: $0) || $0.isDescendant(of: node) }
            || hosted.contains { node.isDescendant(of: $0) || Self.inside($0, node) }
    }
}

/// A title drawn from the heading's group: the avatar, the heading in its
/// authored font or the bar's headline over a footnote subtitle, a tap
/// pressing the group.
final class HeaderTitleView: UIControl {
    private weak var hostRef: NavigationHost?
    private var host: NavigationHost? {
        get { hostRef?.livePresenter != nil ? hostRef : nil }
        set { hostRef = newValue }
    }
    private var tap: UInt32?
    #if os(iOS)
    /// The pressable group the title stands for, as mounted when the title last updated
    private weak var source: NodeView?
    #endif
    #if EXACT_INSPECT
    /// The heading's group this title is drawn from (inspect mode selects it).
    private(set) var groupId: UInt32?
    #endif
    let avatar = UIImageView(), title = UILabel(), subtitle = UILabel()
    /// Inner container that carries authored/presented group opacity so UIKit
    /// keeps owning `self.alpha` and press highlight keeps owning `stack.alpha`.
    let content = UIView()
    private let stack = UIStackView(), texts = UIStackView()
    /// The avatar's box, its face's size: the image's own size is not to be
    /// trusted, as its dark variant from the asset came back at 1x and drew
    /// the avatar three times too large in dark mode.
    private lazy var avatarWidth = avatar.widthAnchor.constraint(equalToConstant: BadgeFace.size)
    private lazy var avatarHeight = avatar.heightAnchor.constraint(equalToConstant: BadgeFace.size)

    /// The theme's `secondary-label` on the subtitle, set again when a live
    /// edit moves the roles (LLP 1121 stage 5).
    func retheme() {
        guard let host else { return }
        subtitle.textColor = ThemeRoles.color("secondary-label", in: host.presenter.root, or: .secondaryLabel)
    }

    init(host: NavigationHost) {
        self.hostRef = host
        super.init(frame: CGRect(x: 0, y: 0, width: 200, height: 44))
        title.textColor = .label
        title.font = .preferredFont(forTextStyle: .headline)
        subtitle.font = .preferredFont(forTextStyle: .footnote)
        retheme()
        for label in [title, subtitle] { label.adjustsFontForContentSizeCategory = true; label.lineBreakMode = .byTruncatingTail }
        avatar.contentMode = .scaleAspectFit
        texts.axis = .vertical
        texts.addArrangedSubview(title)
        texts.addArrangedSubview(subtitle)
        stack.axis = .horizontal
        stack.alignment = .center
        stack.spacing = 8
        stack.addArrangedSubview(avatar)
        stack.addArrangedSubview(texts)
        NSLayoutConstraint.activate([avatarWidth, avatarHeight])
        content.isUserInteractionEnabled = false
        content.translatesAutoresizingMaskIntoConstraints = false
        stack.isUserInteractionEnabled = false
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(content)
        content.addSubview(stack)
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: leadingAnchor), content.trailingAnchor.constraint(equalTo: trailingAnchor),
            content.topAnchor.constraint(equalTo: topAnchor), content.bottomAnchor.constraint(equalTo: bottomAnchor),
            stack.leadingAnchor.constraint(greaterThanOrEqualTo: content.leadingAnchor), stack.trailingAnchor.constraint(lessThanOrEqualTo: content.trailingAnchor),
            stack.centerXAnchor.constraint(equalTo: content.centerXAnchor), stack.centerYAnchor.constraint(equalTo: content.centerYAnchor),
        ])
        addTarget(self, action: #selector(pressed), for: .touchUpInside)
        // Symbols are sized from their line's font: rebuild them and resolve
        // the heading's unsaid metrics when the text size changes.
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (view: HeaderTitleView, _: UITraitCollection) in
            guard let (group, text) = view.shown else { return }
            view.shown = nil
            view.subtitle.font = .preferredFont(forTextStyle: .footnote, compatibleWith: view.traitCollection)
            view.update(group, title: text, ink: view.shownInk ?? .label)
        }
        registerForTraitChanges(UITraitCollection.systemTraitsAffectingColorAppearance) { (view: HeaderTitleView, _: UITraitCollection) in
            view.drawAvatar(tintChanged: true)
        }
        isAccessibilityElement = true
    }
    required init?(coder: NSCoder) { nil }

    override var intrinsicContentSize: CGSize {
        let fitted = stack.systemLayoutSizeFitting(UIView.layoutFittingCompressedSize)
        return CGSize(width: fitted.width, height: max(44, fitted.height))
    }
    override var isHighlighted: Bool { didSet { stack.alpha = isHighlighted ? 0.5 : 1 } }
    /// Effective opacity currently drawn by the title's visible parts,
    /// independent of UIKit's `self.alpha` and press highlight's `stack.alpha`.
    var visibleOpacity: CGFloat {
        var part: CGFloat = 0
        if !avatar.isHidden { part = max(part, avatar.alpha) }
        if !texts.isHidden {
            part = max(part, title.alpha)
            if !subtitle.isHidden { part = max(part, subtitle.alpha) }
        }
        return content.alpha * part
    }

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        visibleOpacity >= 0.01 && super.point(inside: point, with: event)
    }

    /// Mirrors tracked heading/wrapper/avatar/subtitle opacities without
    /// invalidating layout or touching `self.alpha` or `stack.alpha` (LLP 1075.003 §9.10).
    func refreshPresentedOpacity() {
        func product(_ nodes: [NodeView]) -> CGFloat {
            nodes.reduce(CGFloat(1)) { acc, node in acc * min(max(node.presentedOpacity, 0), 1) }
        }
        let groupAlpha = opacityGroup.map { product($0.groupOpacityNodes) } ?? 1
        let avatarAlpha = opacityGroup.map { product($0.avatarOpacityNodes) } ?? 1
        let titleAlpha = opacityGroup.map { product($0.headingOpacityNodes) } ?? 1
        let subtitleAlpha = opacityGroup.map { product($0.subtitleOpacityNodes) } ?? 1
        if content.alpha != groupAlpha { content.alpha = groupAlpha }
        if avatar.alpha != avatarAlpha { avatar.alpha = avatarAlpha }
        if title.alpha != titleAlpha { title.alpha = titleAlpha }
        if subtitle.alpha != subtitleAlpha { subtitle.alpha = subtitleAlpha }
        let accessible = visibleOpacity >= 0.01
        if isAccessibilityElement != accessible { isAccessibilityElement = accessible }
    }
    /// An original bitmap follows no tint: the avatar's tint parts are drawn again when the bar's
    /// tint changes, when UIKit greys it behind a modal and when it returns.
    override func tintColorDidChange() {
        super.tintColorDidChange()
        drawAvatar(tintChanged: true)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window != nil { drawAvatar(tintChanged: true) }
    }

    /// The avatar drawn in the tint the title has in its bar. `tintChanged`: only a face with a
    /// tint part, which is all a change of tint or of colour appearance redraws.
    private func drawAvatar(tintChanged: Bool = false) {
        guard let face = shown?.0.avatar else { avatar.image = nil; return }
        // Out of a window the title is in no bar: the face keeps the tint its nodes carry until
        // one holds it.
        let view = window == nil ? nil : self
        let dimmed = tintAdjustmentMode == .dimmed
        if let image = tintChanged ? face.redrawn(dimmed: dimmed, in: view) : face.image(dimmed: dimmed, in: view) { avatar.image = image }
    }

    /// The subtitle as drawn: its glyph line's symbols inline at the text's
    /// size and colour, an item two spaces from the next, or its text.
    static func line(_ group: HeaderTitle, font: UIFont, colour: UIColor) -> NSAttributedString {
        let paragraph = NSMutableParagraphStyle()
        paragraph.baseWritingDirection = group.rtl ? .rightToLeft : .natural
        paragraph.lineBreakMode = .byTruncatingTail
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: colour, .paragraphStyle: paragraph]
        guard !group.glyphs.isEmpty else { return NSAttributedString(string: group.subtitle, attributes: attributes) }
        let out = NSMutableAttributedString()
        for (i, glyph) in group.glyphs.enumerated() {
            if i > 0, group.glyphs[i - 1].symbol == nil { out.append(NSAttributedString(string: "  ", attributes: attributes)) }
            if let name = glyph.symbol {
                // A template symbol in the run's font: TextKit tints it with
                // the run's (dynamic) colour, so it follows the appearance.
                guard let image = FaceSymbol.image(name, points: font.pointSize, configuration: UIImage.SymbolConfiguration(font: font))?.withRenderingMode(FaceSymbol.isOriginal(name) ? .alwaysOriginal : .alwaysTemplate) else { continue }
                let attachment = NSTextAttachment(image: image)
                // An svg-only icon's path (stage 9 A2) is no symbol TextKit
                // seats on the line: its em square centred on the cap height.
                if FaceSymbol.isCustom(name) {
                    attachment.bounds = CGRect(x: 0, y: (font.capHeight - image.size.height) / 2, width: image.size.width, height: image.size.height)
                }
                let symbol = NSMutableAttributedString(attachment: attachment)
                symbol.addAttributes(attributes, range: NSRange(location: 0, length: symbol.length))
                out.append(symbol)
                out.append(NSAttributedString(string: "\u{2009}", attributes: attributes))
            } else {
                out.append(NSAttributedString(string: glyph.text, attributes: attributes))
            }
        }
        return out
    }

    private static func titleLine(_ group: HeaderTitle, text: String, font: UIFont, colour: UIColor) -> NSAttributedString {
        let out = NSMutableAttributedString()
        func append(_ glyph: HeaderTitle.TitleGlyph) {
            guard let image = FaceSymbol.image(glyph.name, points: font.pointSize,
                configuration: UIImage.SymbolConfiguration(font: font))?.withRenderingMode(FaceSymbol.isOriginal(glyph.name) ? .alwaysOriginal : .alwaysTemplate) else { return }
            let attachment = NSTextAttachment(image: image)
            if FaceSymbol.isCustom(glyph.name) {
                attachment.bounds = CGRect(x: 0, y: (font.capHeight - image.size.height) / 2, width: image.size.width, height: image.size.height)
            }
            let symbol = NSMutableAttributedString(attachment: attachment)
            symbol.addAttribute(.foregroundColor, value: colour, range: NSRange(location: 0, length: symbol.length))
            if let light = glyph.light, let dark = glyph.dark {
                symbol.addAttribute(.foregroundColor, value: UIColor { TextEngine.color($0.userInterfaceStyle == .dark ? dark : light) },
                    range: NSRange(location: 0, length: symbol.length))
            }
            out.append(symbol)
        }
        for glyph in group.titleGlyphs where glyph.before { append(glyph); out.append(NSAttributedString(string: "\u{2009}", attributes: [.foregroundColor: colour])) }
        out.append(NSAttributedString(string: text, attributes: [.foregroundColor: colour]))
        for glyph in group.titleGlyphs where !glyph.before { out.append(NSAttributedString(string: "\u{2009}", attributes: [.foregroundColor: colour])); append(glyph) }
        out.addAttribute(.font, value: font, range: NSRange(location: 0, length: out.length))
        return out
    }

    private var shown: (HeaderTitle, String)?
    private var opacityGroup: HeaderTitle?
    private var shownInk: UIColor?

    /// The title drawn from `group`, `text` in the heading's colour `ink`.
    /// `ink` reaches the label only as its line is built: assigning a
    /// label's `textColor` recolours all of its attributed text (Apple,
    /// `UILabel.textColor`), so a coloured symbol in the line would take it.
    func update(_ group: HeaderTitle, title text: String, ink: UIColor = .label) {
        tap = group.tap
        opacityGroup = group
        #if os(iOS)
        source = group.tap.flatMap { host?.presenter.views[$0] }
        // The group's menu can come or go without a change to the title's drawing
        host?.presenter.syncGroupedMenu(on: self)
        #endif
        // Every batch projects the routes again: an unchanged title is left
        // alone, since invalidating its size relaid the whole navigation
        // bar out each time (~1 ms a batch, a fling's every frame).
        if let shown, shown.0 == group, shown.0.testId == group.testId, shown.1 == text, shownInk?.isEqual(ink) == true {
            refreshPresentedOpacity()
            return
        }
        shown = (group, text)
        shownInk = ink
        title.tintColor = group.accent
        title.textColor = ink
        #if EXACT_INSPECT
        groupId = group.id
        #endif
        drawAvatar()
        avatar.isHidden = group.avatar == nil
        avatarWidth.constant = group.avatar?.size ?? 0
        avatarHeight.constant = group.avatar?.size ?? 0
        let base = UIFont.preferredFont(forTextStyle: .headline, compatibleWith: traitCollection)
        title.font = group.heading.authoredTitleFont(over: base) ?? base
        #if os(iOS)
        if let id = group.family, let engine = group.heading.text, group.heading.authoredFontFamily == nil {
            title.font = HeaderFamily(id: id, engine: engine).font(title.font)
        }
        #endif
        title.attributedText = group.titleGlyphs.isEmpty ? nil : Self.titleLine(group, text: text, font: title.font, colour: title.textColor)
        if group.titleGlyphs.isEmpty { title.text = text }
        subtitle.attributedText = Self.line(group, font: subtitle.font, colour: subtitle.textColor)
        subtitle.isHidden = group.subtitle.isEmpty
        texts.isHidden = text.isEmpty && group.titleGlyphs.isEmpty && group.subtitle.isEmpty
        texts.alignment = group.avatar == nil ? .center : .leading
        isEnabled = group.tap != nil
        accessibilityLabel = group.titleLabel ?? text
        accessibilityValue = group.subtitle.isEmpty ? nil : group.spoken
        accessibilityTraits = group.tap == nil ? .header : group.accessibilityDisabled ? [.button, .notEnabled] : .button
        accessibilityIdentifier = group.testId
        refreshPresentedOpacity()
        invalidateIntrinsicContentSize()
    }

    #if os(iOS)
    func applyHeaderFont(_ family: HeaderFamily) {
        guard let (group, _) = shown else { return }
        let base = UIFont.preferredFont(forTextStyle: .headline, compatibleWith: traitCollection)
        let authored = group.heading.authoredTitleFont(over: base) ?? base
        let font = group.heading.authoredFontFamily == nil ? family.font(authored) : authored
        guard let text = title.attributedText else {
            if title.font != font { title.font = font }
            return
        }
        let range = NSRange(location: 0, length: text.length)
        var updated: NSMutableAttributedString?
        text.enumerateAttribute(.font, in: range) { value, run, _ in
            guard value as? UIFont != font else { return }
            if updated == nil { updated = NSMutableAttributedString(attributedString: text) }
            updated?.addAttribute(.font, value: font, range: run)
        }
        if title.font != font {
            title.font = font
            title.attributedText = updated ?? text
        } else if let updated {
            title.attributedText = updated
        }
    }
    #endif

    @objc private func pressed() {
        if let tap { host?.presenter.pressFromBar(tap, origin: NavigationMarks.shared.personNow()) }
    }
}

#if os(iOS)
extension HeaderTitleView: TitleMenuSurface {
    var menuSource: NodeView? {
        guard let source, host?.presenter.views[source.id] === source else { return nil }
        return source
    }
    var showsSource: Bool { menuSource.map { host?.projectedTitle(for: $0) === self } ?? false }
    var avatarLift: (view: UIView, outline: UIBezierPath)? {
        guard let face = shown?.0.avatar, !avatar.isHidden else { return nil }
        return (avatar, UIBezierPath(cgPath: face.outline(in: avatar.bounds)))
    }
}

extension NavigationHost {
    /// The title a bar shows now for `node`, the pressable group the page
    /// hides for it: on top of its stack's bar, which may be a collapsed
    /// split column's own (`barShowing`).
    func projectedTitle(for node: NodeView) -> HeaderTitleView? {
        controllers.values.lazy.compactMap { c -> HeaderTitleView? in
            guard let title = c.titleView, c.navigationItem.titleView === title, title.menuSource === node, title.window != nil, !title.isHidden, title.alpha > 0, title.visibleOpacity >= 0.01,
                  let bar = Self.barShowing(title), bar.topItem === c.navigationItem, !bar.isHidden, bar.alpha > 0 else { return nil }
            return title
        }.first
    }

    /// The bar a title view is shown in: a collapsed split shows a route
    /// pushed in its column in that column's own bar, not its navigation
    /// controller's `navigationBar`.
    static func barShowing(_ title: UIView) -> UINavigationBar? {
        sequence(first: title.superview, next: { $0?.superview }).lazy.compactMap { $0 as? UINavigationBar }.first
    }
}
#endif

extension NavigationHost {

    /// The authored header nodes the iOS navigation bar would not show
    /// (LLP 1116 D2), by id. Under the agent's own chrome the header paints
    /// as on the web, so such a node still answers `expect` and shows in a
    /// screenshot; the agent marks it, and refuses a tap on it, by this.
    /// Each shown header of a route whose stack has a bar in the app (not
    /// as the agent's chrome draws it) is judged by `HeaderShape.presents`.
    func unshownByBar() -> [UInt32: String] {
        var out: [UInt32: String] = [:]
        let back = container?.props["navigationBack"]
        for routes in barStackRoutes {
            for (index, controller) in routes.enumerated() {
                guard let c = controller as? RouteController,
                      let shape = HeaderShape.bar(of: c.node, back: back, backIsUIKits: index > 0) else { continue }
                func walk(_ node: NodeView) {
                    for case let child as NodeView in node.container.subviews {
                        if !shape.presents(child) { out[child.id] = RouteGeometry.unshownReason }
                        walk(child)
                    }
                }
                walk(shape.header)
            }
        }
        return out
    }

    /// Under the agent's chrome, what is painted in the page that the app's
    /// bars stand for: each route's header its navigation bar projects, and
    /// the tablist its tab bar does. Empty under `--chrome platform`.
    func paintedForBars() -> [NodeView] {
        guard ExactEnv.authoredChrome else { return [] }
        var out: [NodeView] = []
        let back = container?.props["navigationBack"]
        for routes in barStackRoutes {
            for (index, controller) in routes.enumerated() {
                if let c = controller as? RouteController, let shape = HeaderShape.bar(of: c.node, back: back, backIsUIKits: index > 0) { out.append(shape.header) }
            }
        }
        if let list = adoptedTablist.flatMap({ presenter.views[$0] }) ?? container.flatMap({ NavigationTabs.of($0, presenter)?.tablist }) { out.append(list) }
        return out.filter { $0.window != nil && !$0.isHidden }
    }

    /// Whether the platform's bar has a Back button for a pushed route to
    /// show alone: tvOS's has none (its Back is the remote's Menu).
    #if os(tvOS)
    static let barHasBackButton = false
    #else
    static let barHasBackButton = true
    #endif

    /// What a route shows of the bar, where its stack's routes may show it
    /// (`NavigationRules.bar`, LLP 1115.000 D5.2): its header, the system
    /// Back alone, or nothing.
    func bar(of route: NodeView, pushed: Bool) -> NavigationRules.Bar {
        if HeaderRule.keepsAuthoredHeader(route) { return .hidden }
        return NavigationRules.bar(asked: route.props["navigationBar"], header: HeaderShape.bar(of: route) != nil,
                                   pushed: pushed, backButton: Self.barHasBackButton)
    }

    /// Whether a route shows the bar: its stack's routes may, and the route
    /// has something to show in it.
    func routeShowsBar(_ c: RouteController, in nav: UINavigationController) -> Bool {
        barShows(nav) && bar(of: c.node, pushed: c.pushed) != .hidden
    }

    /// Whether the bar is UIKit's for now on a route's account: its header
    /// search is active or being presented or dismissed, and UIKit hides and
    /// shows the bar for it (`hidesNavigationBarDuringPresentation`, §9.6).
    func searching(_ c: RouteController?) -> Bool {
        guard let search = c?.search?.controller else { return false }
        return search.isActive || search.isBeingPresented || search.isBeingDismissed
    }

    /// Whether the bar shows for the route on top of a stack.
    func topShowsBar(_ nav: UINavigationController) -> Bool {
        barTop(nav).map { routeShowsBar($0, in: $0.navigationController ?? nav) } ?? barShows(nav)
    }

    /// The route whose item a stack's bar shows: its top, or the top of a
    /// stack nested in it (a collapsed split's detail column, LLP 1127 D7).
    func barTop(_ nav: UINavigationController) -> RouteController? {
        nav.topViewController as? RouteController ?? (nav.topViewController as? UINavigationController)?.topViewController as? RouteController
    }

    /// Runs a hatch over `nav`, noting a tint it gave the bar (`NavigationStack.hatchTintsBar`), which
    /// Exact then leaves: one the bar shows after it and did not before, where Exact gave the bar none
    /// meanwhile (in a push the hatch made) and UIKit did not dim it (behind what the hatch presented)
    @discardableResult func hatching<T>(_ nav: UINavigationController?, _ run: () -> T) -> T {
        guard let nav, let stack = stacks[ObjectIdentifier(nav)] else { return run() }
        let bar = nav.navigationBar, tint = bar.tintColor, mode = bar.tintAdjustmentMode, written = stack.barTint
        let result = run()
        if bar.tintColor != tint, bar.tintAdjustmentMode == mode, stack.barTint === written { stack.hatchTintsBar = true }
        return result
    }

    /// Show or hide a stack's bar and bottom toolbar for `c` (its top by default), on change.
    /// Called from `willShow`, UIKit's place for it: the bar moves with the
    /// transition, an interactive pop's included, and back on a cancel.
    func showBar(_ nav: UINavigationController, for c: RouteController? = nil, animated: Bool) {
        // Nested in a split's list column, the detail's column has its bar
        // hidden by UIKit, which shows its top in the list's: the route on top
        // decides that bar, under its own column's opt-outs (LLP 1127 D7)
        let nesting = (split?.detail === nav ? split : tabSplits.values.first { $0.detail === nav }).flatMap { $0.nested ? $0.list : nil }
        #if os(iOS)
        // It decides both columns' toolbars as well (LLP 1123 C11b): UIKit draws its toolbar in the list's view and
        // shows it by the detail's `isToolbarHidden`, and the list's, which `bottomItem` reads, is set with it at
        // every change, a row's in place included
        let top = c ?? barTop(nav)
        showBottomToolbar(nav, for: top, animated: animated)
        if let nesting { showBottomToolbar(nesting, for: top, animated: animated) }
        #endif
        showNavigationBar(nesting ?? nav, for: c, animated: animated)
    }

    private func showNavigationBar(_ nav: UINavigationController, for route: RouteController?, animated: Bool) {
        let c = route ?? barTop(nav)
        guard let stack = stacks[ObjectIdentifier(nav)] else { return }
        // The bar's tint is the route's accent, as a hand-built app tints its bar for the screen it shows:
        // its title, items and field in the tint draw it and grey behind a sheet or an alert. A tint a
        // hatch gave the bar stays (`NavigationStack.hatchTintsBar`).
        // More's list is no route: its bar takes back UIKit's tint.
        if c != nil || nav === more, !stack.hatchTintsBar, c?.node.ownAccent != stack.barTint {
            nav.navigationBar.tintColor = c?.node.ownAccent
            stack.barTint = c?.node.ownAccent
        }
        let shows = c.map { routeShowsBar($0, in: $0.navigationController ?? nav) } ?? barShows(nav)
        let inSearch = searching(c)
        // UIKit owns bar visibility while a route's search is active (`hidesNavigationBarDuringPresentation`),
        // except when Exact itself hid the bar for a bar-less route pushed over that search and is restoring it.
        if inSearch { guard shows, stack.hidBar else { return } }
        stack.hidBar = !shows
        guard nav.isNavigationBarHidden == shows else { return }
        nav.setNavigationBarHidden(!shows, animated: animated)
        // A zoom's cancelled pop leaves the bar it hid at alpha 0, shown again but invisible.
        if shows, nav.transitionCoordinator?.isCancelled == true { nav.navigationBar.alpha = 1 }
        // A bar that comes back for a large title (a route with no bar turned
        // into a sign-in form) opens it over a scroller at its start, as a
        // first screen's opens; left to UIKit, it came back inline.
        #if !os(tvOS)
        guard shows, !inSearch, let c, c.navigationItem.largeTitleDisplayMode == .always else { return }
        let open = { [weak self, weak presenter = livePresenter, weak c] in
            guard let self, presenter != nil, let c, let sv = self.contentScrollView(of: c), sv.contentOffset.y <= 0.5 - sv.adjustedContentInset.top else { return }
            self.restAtTop(sv, in: c)
        }
        if let transition = nav.transitionCoordinator { transition.animate(alongsideTransition: nil) { _ in open() } } else { DispatchQueue.main.async(execute: open) }
        #endif
    }

    /// The heading's group as the item's title (§9.10). A subtitle alone is
    /// UIKit's own (`navigationItem.subtitle`, iOS 26); an avatar or a press,
    /// or a subtitle before iOS 26, is a drawn title view. A tablist's
    /// segments take the title view first (§9.8). What a hatch set instead —
    /// another title view, its own subtitle — is left alone.
    func richTitle(_ shape: HeaderShape?, in c: RouteController) {
        let item = c.navigationItem
        let group = HeaderShape.presented(shape?.group, segments: shape?.segments)
        let drawn = group?.drawn ?? false
        // tvOS's navigation item has no subtitle.
        #if !os(tvOS)
        if #available(iOS 26.0, *) {
            let subtitle = drawn ? nil : group?.subtitle
            if subtitle != c.subtitle {
                if item.subtitle == c.subtitle { item.subtitle = subtitle }
                c.subtitle = subtitle
            }
        }
        #endif
        guard drawn, let group, let shape else {
            titleOpacity.unbind(route: c)
            if let old = c.titleView, item.titleView === old { item.titleView = nil }
            c.titleView = nil
            return
        }
        let view = c.titleView ?? HeaderTitleView(host: self)
        view.update(group, title: shape.title, ink: shape.heading?.ownUIColor("text_color") ?? .label)
        titleOpacity.bind(route: c, nodeIDs: group.opacityNodeIDs)
        if c.titleView !== view {
            c.titleView = view
            if item.titleView == nil { item.titleView = view }
        }
    }

    func presentOpacity(_ id: UInt32, _ value: CGFloat) {
        titleOpacity.presentOpacity(id)
    }

    /// A route pushed while the root's authored tablist is hidden hides the
    /// tab bar (`hidesBottomBarWhenPushed`), as the web hides the tablist.
    /// UIKit reads it at the push and keeps the bar hidden for the routes
    /// above. The route the root names follows the tablist; routes pushed
    /// with it in one batch (a cold launch's) take the same. Written on
    /// change, so a hatch's own value stands till then. The root itself
    /// follows too (LLP 1075.003 §3.7, amended 2026-10-05): its tablist
    /// hidden hides the bar, shown shows it, with UIKit's `setTabBarHidden`
    /// (iOS 18), as Signal hides its tab bar for the chat
    /// list's multi-select.
    func followTablist(_ routes: [RouteController], in stack: UIViewController) {
        guard !ExactEnv.authoredChrome, let key = selectedKey,
              let list = adoptedTablist.flatMap({ presenter.views[$0] }) ?? container.flatMap({ NavigationTabs.of($0, presenter)?.tablist })
        else { return }
        let hidden = list.style["display"]?.string == "none"
        if let root = routes.first, root.key == key {
            // A move owed to a pushed route is moot once the root is selected
            tablistOwed = nil
            followTablistAtRoot(root, hidden: hidden, in: stack)
            return
        }
        guard let nav = stack as? UINavigationController, let at = routes.indices.dropFirst().first(where: { routes[$0].key == key }) else { return }
        // A pushed route selected: the root, back on top later, arrives anew,
        // and a move owed to another route is moot.
        if nav.tabBarController === tabController { tablistRoot = nil }
        if tablistOwed !== routes[at] { tablistOwed = nil }
        for (index, c) in routes.enumerated() where index > 0 && index <= at && (index == at || c.tablistHidden == nil)
            && (c.tablistHidden != hidden || c === tablistOwed) {
            // The flags on change only: a hatch's own, set since, stands
            if c.tablistHidden != hidden {
                c.tablistHidden = hidden
                #if !os(tvOS)
                c.hidesBottomBarWhenPushed = hidden
                #endif
            }
            // On top already, with no push to read it (a route revealed by a
            // pop with a guessed flag, or the tablist changing under it): the
            // bar follows now (iOS 18), or when a transition running over the
            // stack ends.
            guard c === nav.topViewController, tabBarShows, let tabs = tabController, nav.tabBarController === tabs else { continue }
            guard #available(iOS 18.0, tvOS 18.0, *) else { continue }
            if let transition = nav.transitionCoordinator {
                tablistOwed = c
                runHeld(after: transition)
                continue
            }
            if tablistOwed === c { tablistOwed = nil }
            // (Where Exact keeps the bar's hidden state, the whole stack
            // decides, as on a push. A bar that a route below this one hides
            // with UIKit's flag stays hidden.)
            let wish = stackHidesTabBar(nav) ?? hidden
            if !wish, Self.underHides(nav, c) { continue }
            if tabs.isTabBarHidden != wish {
                setTabBarHidden(wish, in: tabs, animated: nav.view.window != nil)
                tablistHidBar = wish
            }
        }
        // A bar Exact hid with `setTabBarHidden` (a root's hidden tablist, or
        // a pushed route's changing in place) is the controller's stored
        // state: a push of a route whose tablist shows does not clear it,
        // only `hidesBottomBarWhenPushed` would. The selected route wanting
        // it shown brings it back now, pushed or not yet.
        // (Not while a route above the root still hides it, on a phone by UIKit's flag, on an iPad by Exact's.)
        if !hidden, !nav.stackRoutes.dropFirst().contains(where: Self.hidesBar),
           tablistHidBar, nav.transitionCoordinator == nil, tabBarShows, let tabs = tabController, nav.tabBarController === tabs {
            if #available(iOS 18.0, tvOS 18.0, *), tabs.isTabBarHidden { setTabBarHidden(false, in: tabs, animated: nav.view.window != nil) }
            tablistHidBar = false
        }
    }

    /// The root on top (LLP 1075.003 §3.7, amended 2026-10-05). Its wish is
    /// recorded whenever it is the selected route or a transition settles on
    /// it (`tablistHidden`), and the bar moves when the wish changes or the root has
    /// just arrived on top: a transition settled on it (`settleTablist`, from
    /// `didShow`, after a pop UIKit may have brought the bar back for) or
    /// another tab's root was selected. On screen it animates unless it swaps
    /// with an authored row. A hidden tablist hides the bar; a
    /// shown one shows it only if Exact hid it (`tablistHidBar`), so a hatch's
    /// own hide stands, and between those moments nothing is written, so a
    /// hatch's own show stands too. Never mid-transition: a change made then
    /// (a sheet presenting or dismissing, a push or pop in flight) waits for
    /// the transition's end, where the selected root settles. iOS 17 has no
    /// `setTabBarHidden`: there the bar stays.
    func followTablistAtRoot(_ root: RouteController, hidden: Bool, in stack: UIViewController) {
        // A change makes the root arrive again, now or once the bar can follow it
        if root.tablistHidden != hidden, tablistRoot === root { tablistRoot = nil }
        root.tablistHidden = hidden
        guard root === stack.stackRoutes.last, tabBarShows, let tabs = tabController, stack.tabBarController === tabs else { return }
        guard #available(iOS 18.0, tvOS 18.0, *) else { return }
        if let transition = stack.transitionCoordinator {
            if tablistRoot !== root { runHeld(after: transition) }
            return
        }
        // Arrived: the root on top at rest for the first time since another
        // route or root was (a pushed route selected clears `tablistRoot`), or
        // since its tablist changed.
        let arrived = tablistRoot !== root
        tablistRoot = root
        guard arrived else { return }
        let animated = stack.viewIfLoaded?.window != nil
        if hidden {
            // Exact owns the hide only if it made it: a hatch's own stands.
            if !tabs.isTabBarHidden { setTabBarHidden(true, in: tabs, animated: animated); tablistHidBar = true }
        } else if tablistHidBar {
            if tabs.isTabBarHidden { setTabBarHidden(false, in: tabs, animated: animated) }
            tablistHidBar = false
        }
    }

    /// Keep the tab bar's hidden state (`setTabBarHidden`, iOS 18) in step
    /// with the stack that shows the selected tab. As a transition to a route
    /// starts, hide the bar if that route or one below it, other than the
    /// root, has UIKit's flag (`hidesBottomBarWhenPushed`), and show it again
    /// if Exact hid it (`tablistHidBar`). On a phone the flag already hides
    /// and shows the bar with each transition; the kept state is what stops
    /// UIKit from dropping such a route when it moves the route's tab out of
    /// More (LLP 1075.003 §9.16). iPadOS's floating tab bar (an iPad at a
    /// regular width) ignores the flag, so there the kept state alone hides
    /// the bar. When a root comes back on top, a bottom bar (a phone's, or an
    /// iPad's at a compact width) shows with the transition, as the flag shows
    /// it, if the root's own tablist is known to be shown; otherwise, and on
    /// the floating bar, the root is left to `followTablistAtRoot`, after the
    /// transition (the lead's ruling, 2026-10-19). Only a route that comes on
    /// top writes the state (`tabBarWishRoute`), not UIKit's move of a tab nor
    /// the same route shown again after it, so a hatch's own write stands. A
    /// cancelled interactive pop shows its source again, and the bar follows
    /// that source.
    func followTabBarWish(_ nav: UINavigationController, for c: UIViewController, animated: Bool) {
        #if os(iOS)
        // The selected tab's stack only: another's late transition is not what shows. Nothing UIKit shows as it moves a tab
        // between the bar and More (`whileTabsChange`) is a route coming on top.
        guard #available(iOS 18.0, *), let tabs = tabController, (tabs as? TabController)?.changes ?? 0 == 0,
              selectedTabStack(tabs) === nav else { return }
        // A cancelled pop's source comes back before it is in the stack again; More's list is not a route, so read the routes only
        let routes = nav.stackRoutes
        let stack = routes.contains { $0 === c } ? routes : routes + [c]
        // However the transition ends (a custom interactive pop's cancel tells
        // the delegate nothing), the stack it leaves takes its wish then.
        if let coordinator = nav.transitionCoordinator {
            coordinator.animate(alongsideTransition: nil) { [weak self, weak presenter = livePresenter, weak nav] _ in
                guard let self, presenter != nil, let nav, nav.transitionCoordinator == nil, let top = nav.topViewController else { return }
                self.followTabBarWish(nav, for: top, animated: false)
            }
        }
        guard let at = stack.firstIndex(where: { $0 === c }), let hidden = stackHidesTabBar(nav, through: Array(stack[...at])),
              c !== tabBarWishRoute else { return }
        tabBarWishRoute = c
        if at == 0, Self.floats(tabs) || (c as? RouteController)?.tablistHidden != false { return }
        if hidden, !tabs.isTabBarHidden {
            setTabBarHidden(true, in: tabs, animated: animated)
            tablistHidBar = true
        } else if !hidden, tablistHidBar {
            if tabs.isTabBarHidden { setTabBarHidden(false, in: tabs, animated: animated) }
            tablistHidBar = false
        }
        #endif
    }

    /// Whether the routes `stack` (root first; by default the stack's own)
    /// hide the tab bar: whether one above the root has UIKit's flag
    /// (`hidesBottomBarWhenPushed`). Nil where Exact keeps no hidden state for
    /// the bar: on iOS 17, which has no `setTabBarHidden`, and with an
    /// authored or hatched tab bar.
    func stackHidesTabBar(_ nav: UINavigationController, through stack: [UIViewController]? = nil) -> Bool? {
        #if os(iOS)
        guard #available(iOS 18.0, *), !ExactEnv.authoredChrome, tabBarShows, let tabs = tabController, nav.tabBarController === tabs else { return nil }
        return (stack ?? nav.stackRoutes).dropFirst().contains { $0.hidesBottomBarWhenPushed }
        #else
        return nil
        #endif
    }

    /// Whether `tabs` shows iPadOS 18's floating tab bar: an iPad at a regular width.
    static func floats(_ tabs: UITabBarController) -> Bool {
        tabs.traitCollection.userInterfaceIdiom == .pad && tabs.traitCollection.horizontalSizeClass == .regular
    }

    /// The stack that shows the selected tab: More while it holds that tab's routes, else the tab's own.
    func selectedTabStack(_ tabs: UITabBarController) -> UINavigationController? {
        tabIndex(of: tabs.selectedViewController).flatMap(routesStack) as? UINavigationController
    }

    /// Whether a route between the root and `c` (not `c`) hides the bar by
    /// UIKit's flag, which keeps it hidden over `c` on a phone too.
    static func underHides(_ nav: UINavigationController, _ c: UIViewController) -> Bool {
        let routes = nav.stackRoutes
        guard let at = routes.firstIndex(where: { $0 === c }), at > 1 else { return false }
        return routes[1..<at].contains(where: hidesBar)
    }

    /// UIKit's flag, which tvOS has none of: its tab bar is the top's, and a push never hides it.
    static func hidesBar(_ c: UIViewController) -> Bool {
        #if os(tvOS)
        false
        #else
        c.hidesBottomBarWhenPushed
        #endif
    }

    /// Apply the selected stack's top route to the bar again where nothing
    /// pushed or popped: when a tab is selected, or the horizontal size class
    /// changes (after a resize's own transition; a push or pop has its own
    /// didShow).
    func refollowTabBarWish() {
        guard let tabs = tabController, let nav = selectedTabStack(tabs), nav.topViewController != nil else { return }
        if let resizing = tabs.transitionCoordinator ?? nav.transitionCoordinator {
            let taken = resizing.animate(alongsideTransition: nil) { [weak self, weak presenter = livePresenter, weak nav] _ in
                guard let self, presenter != nil, let nav, nav.transitionCoordinator == nil, let top = nav.topViewController else { return }
                self.followTabBarWish(nav, for: top, animated: false)
            }
            if taken { return }
        }
        followTabBarWish(nav, for: nav.topViewController!, animated: false)
    }

    /// A push or pop of the stack settled (`completeTransition`): the root, if
    /// it is on top now, reconciles the bar with its tablist.
    func settleTablist(_ stack: UIViewController) {
        guard !ExactEnv.authoredChrome, let key = selectedKey,
              let root = stack.stackRoutes.first as? RouteController, root.key == key, stack.stackRoutes.last === root,
              let list = adoptedTablist.flatMap({ presenter.views[$0] }) ?? container.flatMap({ NavigationTabs.of($0, presenter)?.tablist })
        else { return }
        followTablistAtRoot(root, hidden: list.style["display"]?.string == "none", in: stack)
    }
}

/// Maps tracked header title node IDs to the routes whose `HeaderTitleView`
/// mirrors their motion-presented opacity (LLP 1075.003 §9.10).
final class TitleOpacityTracker {
    private final class Entry {
        weak var route: RouteController?
        let nodeIDs: [UInt32]
        init(route: RouteController, nodeIDs: [UInt32]) {
            self.route = route
            self.nodeIDs = nodeIDs
        }
    }
    private var byRoute: [ObjectIdentifier: Entry] = [:]
    private var byNode: [UInt32: [Entry]] = [:]

    func bind(route: RouteController, nodeIDs: [UInt32]) {
        let key = ObjectIdentifier(route)
        if let existing = byRoute[key], existing.nodeIDs == nodeIDs { return }
        unbind(route: route)
        guard !nodeIDs.isEmpty else { return }
        let entry = Entry(route: route, nodeIDs: nodeIDs)
        byRoute[key] = entry
        for id in nodeIDs { byNode[id, default: []].append(entry) }
    }

    func unbind(route: RouteController) {
        let key = ObjectIdentifier(route)
        guard let entry = byRoute.removeValue(forKey: key) else { return }
        for id in entry.nodeIDs {
            guard var list = byNode[id] else { continue }
            list.removeAll { $0 === entry || $0.route == nil }
            if list.isEmpty { byNode.removeValue(forKey: id) } else { byNode[id] = list }
        }
    }

    func presentOpacity(_ id: UInt32) {
        guard var list = byNode[id] else { return }
        var pruned = false
        for entry in list {
            if let route = entry.route {
                route.titleView?.refreshPresentedOpacity()
            } else {
                pruned = true
            }
        }
        if pruned {
            list.removeAll { $0.route == nil }
            if list.isEmpty { byNode.removeValue(forKey: id) } else { byNode[id] = list }
        }
    }

    func clear() {
        byRoute.removeAll()
        byNode.removeAll()
    }
}
#endif
