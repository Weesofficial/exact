// HTML live regions and once-per-mounted-node autofocus, and focus across a
// carried restart, shared by Apple hosts.
#if os(macOS)
import AppKit
#else
import UIKit
#endif

#if os(iOS) || os(tvOS)
extension NodeView {
    /// A button with no name that shows only a symbol is named by it, as a
    /// `UIButton` whose image is an SF Symbol is: UIKit's own name for the
    /// symbol ("Share", "add"), which its accessibility runtime gives the
    /// image. Read when asked, since the runtime loads with VoiceOver. A
    /// table cell that is one element is named by its words.
    package override var accessibilityLabel: String? {
        get {
            let said = super.accessibilityLabel
            if said?.isEmpty ?? true, isTableCellElement { return accessibleText }
            guard said?.isEmpty ?? true, actsAsButton, !isNativeButton, authoredLabel == nil else { return said }
            return onlySymbol?.image?.accessibilityLabel ?? said
        }
        set { super.accessibilityLabel = newValue }
    }
    /// Its one shown symbol, when it holds no words and no other picture.
    private var onlySymbol: UIImageView? {
        var symbols: [UIImageView] = [], other = false
        func walk(_ node: NodeView) {
            for child in node.childNodes where !child.isHidden && child.props["accessibilityElementsHidden"] != "true" {
                if let leaf = child.symbolView, leaf.image != nil { symbols.append(leaf) } else if child.kind == "image" || child.props["text"]?.isEmpty == false { other = true }
                walk(child)
            }
        }
        walk(self)
        return !other && symbols.count == 1 ? symbols[0] : nil
    }
    /// VoiceOver's swipe up and down on a drawn `slider` or `spinbutton`,
    /// which has the adjustable trait (`stepRange`).
    package override func accessibilityIncrement() { ExactSession.personAct(at: self) { stepRange(up: true) } }
    package override func accessibilityDecrement() { ExactSession.personAct(at: self) { stepRange(up: false) } }
}
#endif

extension NodeView {
    /// A button: a custom one (`kind == "button"`) or a native one, under any
    /// role (LLP 1069.011.000 D1).
    package var isButton: Bool { kind == "button" || isNativeButton }
    /// Its face, as the kernel reads it (LLP 1069.011.000 D1); nil when the
    /// presenter cannot read one. UIKit's presenter keeps a native button's
    /// until a batch changes it (`ControlHost.face`); a custom button's face
    /// is read from its child views, whose ops do not name the button, so
    /// it is read each time.
    #if os(macOS)
    package var face: ButtonFace? { presenter?.buttonFace?(id) }
    #else
    package var face: ButtonFace? {
        guard let presenter, presenter.buttonFace != nil else { return nil }
        return isNativeButton ? presenter.controls.face(id) : presenter.buttonFace?(id)
    }
    #endif

    /// Its words: the text it shows, its descendants' joined.
    package var accessibleText: String { contentText(naming: false) }
    package var exposedText: String { contentText(naming: false, exposedOnly: true) }
    package var exposedContentName: String { contentText(naming: true, exposedOnly: true) }
    /// `naming`: accname's name from content (step 2F), in which a
    /// descendant's own label stands for its content, so a labelled image
    /// inside a link counts in the link's name, as on the web.
    /// `unshown`: the words of a subtree CSS or `aria-hidden` hides are read
    /// too, which only an explicit reference to it asks for (`labelledBy`).
    private func contentText(naming: Bool, unshown: Bool = false, exposedOnly: Bool = false) -> String {
        if !exposedOnly || accessibilityExposed {
            // A Markdown text reads as the words it draws, its syntax hidden (LLP 1045,
            // "Accessibility"), each inline atom its accessible name (LLP 1045.000 D8).
            if let text = props["text"], props["markup"] == "markdown", let plain = MarkdownLink.installed?.plain(text, range: nil, atoms: props["atoms"] ?? "", faces: props["atomFaces"] ?? "", spoken: true) { return plain }
            if let text = props["text"] { return text }
            // A native button's children are its face, not views (LLP 1069.011 D5),
            // read from the kernel, current on its first batch (LLP 1069.011.000 D1).
            if isNativeButton { return face?.title ?? "" }
            if isParagraph { return visibleParagraphText }
        }
        // accname step 2A: a child that is not rendered, or is `aria-hidden`, names
        // nothing (habits F16: a tab's icon glyph). One the host hides still
        // names: a native control draws its words (a grouped list's sections,
        // a segmented control's tabs).
        let children = childNodes.filter { unshown || !$0.leftOut }
        return children.compactMap { child in
            let words: String
            if naming, !exposedOnly || child.accessibilityExposed, let label = child.authoredLabel {
                words = label
            } else {
                words = child.contentText(naming: naming, unshown: unshown, exposedOnly: exposedOnly)
            }
            return words.isEmpty ? nil : words
        }.joined(separator: " ")
    }
    /// Not rendered (`display: none`) or left out of the accessibility tree (`aria-hidden`).
    private var leftOut: Bool { style["display"]?.string == "none" || props["accessibilityElementsHidden"] == "true" }
    /// HTML ID references split at the five ASCII whitespace bytes, even before a combining mark.
    package static func idRefs(_ names: String) -> [String] {
        names.utf8.split { $0 == 0x20 || $0 == 0x09 || $0 == 0x0a || $0 == 0x0c || $0 == 0x0d }
            .map { String(decoding: $0, as: UTF8.self) }
    }
    /// Its `aria-labelledby` text, else its `aria-label`, unless empty
    /// (accname: an empty label names nothing).
    package var authoredLabel: String? { labelledBy ?? props["accessibilityLabel"].flatMap { $0.isEmpty ? nil : $0 } }
    /// accname's step 2B (ledger2 Rough 3): the text of the elements
    /// `aria-labelledby` names, in order — each by its own label or content,
    /// never its own `aria-labelledby`, as accname does not recurse. An
    /// element that is itself hidden, or is inside a hidden one, still names:
    /// all its words are read, shown or not (step 2A's exception for a hidden
    /// node the relation references directly). Hidden by CSS or `aria-hidden`,
    /// never by a host that draws the element some other way.
    var labelledBy: String? { referencedLabel(props["accessibilityLabelledBy"]) }
    func referencedLabel(_ refs: String?) -> String? {
        guard let refs, let presenter else { return nil }
        let text = Self.idRefs(refs).compactMap { ref -> String? in
            guard let id = presenter.chrome.accessibilityID(ref), let named = presenter.textHost(id) else { return nil }
            let run = presenter.inlineText(id)
            if let label = (run?.props ?? named.props)["accessibilityLabel"], !label.isEmpty { return label }
            let hidden = sequence(first: named as PlatformView, next: \.superview).contains { ($0 as? NodeView)?.leftOut == true }
            if let run {
                let source = named.inlineText.lazy.filter(\.paints).map(\.text).joined() as NSString
                if hidden || run.hidden || presenter.inlineHiddenFromAccessibility(run) { return source.substring(with: run.range) }
                return named.visibleInlineText(in: run.range, source: source)
            }
            return named.contentText(naming: false, unshown: hidden)
        }.filter { !$0.isEmpty }.joined(separator: " ")
        return text.isEmpty ? nil : text
    }
    package var accessibleName: String { authoredLabel ?? contentText(naming: true) }
    #if !os(macOS)
    /// Referenced labels can arrive or disappear without an image props update.
    func updateImageAccessibility() {
        guard !actsAsButton, rangeRole == nil, kind == "image" || props["accessibilityRole"] == "img" else { return }
        let labelled = authoredLabel != nil
        // The getter masks CSS-hidden nodes; their stored exposure still changes.
        isAccessibilityElement = labelled
        if accessibilityTraits.contains(.image) != labelled { accessibilityTraits.formSymmetricDifference(.image) }
        if accessibilityValue != nil { accessibilityValue = nil }
    }
    #endif
    /// ARIA disabled applies to focusable descendants, without changing input.
    package var ariaUnavailable: Bool {
        guard AriaCarriers.any else { return false }
        #if os(macOS)
        var ancestor: NSView? = self
        #else
        var ancestor: UIView? = self
        #endif
        while let view = ancestor {
            if let value = (view as? NodeView)?.props["accessibilityDisabled"] { return value == "true" }
            #if os(macOS)
            ancestor = presenter?.menus.parent(of: view) ?? view.superview
            #else
            ancestor = presenter?.accessibilityParent(of: view) ?? view.superview
            #endif
        }
        return false
    }
    /// A button to assistive technology: a `button`, or a box whose ARIA
    /// role is `button` or `link`, as the web's tree has a `div` with one
    /// (chat F14: a message bubble with `role="button"` was no button natively).
    /// A box with a checkable role is one too: the web's tree has a `div`
    /// with `role="checkbox"` as a checkbox (habits F16). A native module's
    /// box takes these roles as a box does.
    /// On the Mac a menu's row (`menuitem`, `menuitemcheckbox`,
    /// `menuitemradio`) is one too, as AppKit's menu item is.
    package var actsAsButton: Bool {
        #if os(macOS)
        let menuItem = isMenuItem
        #else
        let menuItem = false
        #endif
        return kind == "button" || (kind == "view" || kind == "native") && (["button", "link", "checkbox", "radio", "switch"].contains(props["accessibilityRole"] ?? "") || menuItem)
    }
    /// ARIA's menu item roles, each AppKit's `AXMenuItem` (Core-AAM).
    static let menuItemRoles: Set<String> = ["menuitem", "menuitemcheckbox", "menuitemradio"]
    var isMenuItem: Bool { Self.menuItemRoles.contains(props["accessibilityRole"] ?? "") }
    /// ARIA's checkable roles (Core-AAM): `checkbox`, `radio` and `switch`,
    /// their state `aria-checked`; nil for any other role (onboarding F16:
    /// a `button role="radio"` read as a plain button on macOS).
    var checkedRole: (role: String, checked: Bool)? {
        guard let role = props["accessibilityRole"], ["checkbox", "radio", "switch"].contains(role) else { return nil }
        return (role, props["accessibilityChecked"] == "true")
    }
    /// ARIA `aria-pressed` on a button: its toggle state, `true`, `false` or
    /// `mixed`; nil when it is no toggle (absent, another word, another role).
    var pressedState: String? {
        guard [nil, "button"].contains(props["accessibilityRole"]),
              let pressed = props["accessibilityPressed"], ["true", "false", "mixed"].contains(pressed) else { return nil }
        return pressed
    }
    /// accname's description (onboarding F22): the text of the elements
    /// `aria-describedby` names, in order, else `aria-description`'s words.
    var accessibleDescription: String? {
        if let refs = props["accessibilityDescribedBy"], let presenter {
            let text = Self.idRefs(refs).compactMap { presenter.chrome.named[$0]?.min().flatMap { presenter.views[$0] } }
                .map(\.accessibleName).filter { !$0.isEmpty }.joined(separator: " ")
            if !text.isEmpty { return text }
        }
        return props["accessibilityHint"].flatMap { $0.isEmpty ? nil : $0 }
    }
    /// The ARIA states served under AppKit attribute names: `AXEnabled`
    /// for ARIA disabled, WebKit's `AXInvalid` (onboarding F22),
    /// Chromium's `AXHasPopup` and `AXPopupValue` (spreadsheet F20), WebKit's
    /// `AXARIACurrent` (Depot: a navigation link's `aria-current`). A
    /// `false` (or absent) state serves none.
    func ariaAttribute(_ name: String) -> Any? {
        switch name {
        case "AXEnabled": return ariaUnavailable ? false : nil
        case "AXInvalid": return props["accessibilityInvalid"].flatMap { ["", "false"].contains($0) ? nil : $0 }
        case "AXHasPopup": return props["accessibilityHasPopup"].flatMap { ["", "false"].contains($0) ? nil : true }
        case "AXPopupValue": return props["accessibilityHasPopup"].flatMap { ["", "false"].contains($0) ? nil : $0 == "true" ? "menu" : $0 }
        case "AXARIACurrent": return props["accessibilityCurrent"].flatMap { ["", "false"].contains($0) ? nil : $0 }
        // A checked `menuitemcheckbox` or `menuitemradio` carries the check
        // mark AppKit's checked menu item does (Core-AAM, as WebKit serves it).
        case "AXMenuItemMarkChar":
            return ["menuitemcheckbox", "menuitemradio"].contains(props["accessibilityRole"] ?? "") && props["accessibilityChecked"] == "true" ? "✓" : nil
        default: return nil
        }
    }
    static let ariaAttributes = ["AXEnabled", "AXInvalid", "AXHasPopup", "AXPopupValue", "AXARIACurrent", "AXMenuItemMarkChar"]
    /// ARIA's live-region roles with an implicit `aria-live` (WAI-ARIA 1.2):
    /// `status` is polite, `alert` assertive.
    static let liveRoles = ["status": "polite", "alert": "assertive"]
    var liveRole: String? { props["accessibilityRole"].flatMap { Self.liveRoles[$0] == nil ? nil : $0 } }
    #if os(macOS)
    /// The ARIA roles WebKit serves as AppKit's group with the role as its
    /// subrole (Core-AAM): the live regions and the dialogs, a `dialog`
    /// element's implicit role among them (HTML-AAM), and a `region`, a
    /// landmark only with a name (without one it is generic).
    static let groupSubroles = ["status": "AXApplicationStatus", "alert": "AXApplicationAlert",
                                "dialog": "AXApplicationDialog", "alertdialog": "AXApplicationAlertDialog",
                                "region": "AXLandmarkRegion"]
    var groupSubrole: String? {
        let role = props["accessibilityRole"] ?? (props["semanticTag"] == "dialog" ? "dialog" : nil)
        if role == "region", authoredLabel == nil { return nil }
        return role.flatMap { Self.groupSubroles[$0] }
    }
    /// The ARIA roles that make a box an AppKit container of its own
    /// (Core-AAM): a `menu` is `AXMenu`, as WebKit serves one, so VoiceOver
    /// says "menu" as it does for AppKit's.
    static let containerRoles: [String: NSAccessibility.Role] = ["group": .group, "list": .list, "radiogroup": .radioGroup, "menu": .menu, "menubar": .menuBar]
    /// A pressable's AppKit role when it is no toggle: a link, a menu item, else a button.
    var buttonRole: NSAccessibility.Role { props["accessibilityRole"] == "link" ? .link : isMenuItem ? .menuItem : .button }
    var isMenu: Bool { ["menu", "menubar"].contains(props["accessibilityRole"] ?? "") }
    /// The `menu` or `menubar` this node is in, the nearest.
    var owningMenu: NodeView? {
        var next = presenter?.menus.parent(of: self) ?? superview
        while let view = next {
            if let node = view as? NodeView, node.isMenu { return node }
            next = presenter?.menus.parent(of: view) ?? view.superview
        }
        return nil
    }
    /// The row of this menu that holds the keyboard focus: what AppKit's
    /// menu has highlighted, its selected child.
    var focusedMenuRow: NodeView? {
        guard let presenter, let row = presenter.keyTarget(window?.firstResponder), row.isMenuItem, row.owningMenu === self else { return nil }
        return row
    }
    #endif
    /// How a live region speaks: its `aria-live`, else its role's; nil when
    /// `off` or neither.
    var livePoliteness: String? {
        let live = props["accessibilityLive"] ?? liveRole.flatMap { Self.liveRoles[$0] }
        return live == "polite" || live == "assertive" ? live : nil
    }
    /// Whether a live region speaks as its text becomes `text`: when it
    /// changed, and an `alert` as it appears, as a browser's alert event has
    /// it (Core-AAM); one there at launch is read with the screen.
    func liveSpeaks(_ text: String, launching: Bool) -> Bool {
        guard !text.isEmpty, liveText.map({ $0 != text }) ?? (liveRole == "alert" && !launching) else { return false }
        #if os(macOS)
        return liveAnnouncementView != nil
        #else
        // `aria-hidden` in the authored tree, which a node UIKit holds in
        // another container (a bar's hosted item, LLP 1141.004 D3; a painted
        // popover) still has above it.
        return accessibilityVisible && !authoredLine.contains { $0.props["accessibilityElementsHidden"] == "true" }
        #endif
    }
    #if os(macOS)
    var liveAnnouncementView: NSView? {
        if accessibilityVisible { return paragraphOwner }
        guard liveRole == "status", !inert, !accessibilityHiddenByProp,
              let view = presenter?.toolbar.items[id]?.view,
              view.window != nil, !view.isHiddenOrHasHiddenAncestor else { return nil }
        return view
    }
    #endif
    /// ARIA's range roles (LLP 1116 D8): a value is `aria-valuenow` between
    /// `aria-valuemin` and `aria-valuemax`, and the children are
    /// presentational, so the node is one element. A control's own view
    /// (a `progress`'s indicator) says its role and value itself.
    static let rangeRoles: Set<String> = ["progressbar", "slider", "meter", "scrollbar", "spinbutton"]
    var rangeRole: String? { kind == "control" ? nil : props["accessibilityRole"].flatMap { Self.rangeRoles.contains($0) ? $0 : nil } }
    /// A range role's numbers, ARIA's 0 and 100 where a bound is unsaid,
    /// except a `spinbutton`'s, which ARIA leaves unbounded (WAI-ARIA 1.2,
    /// `spinbutton`); nil with no readable `aria-valuenow` or another role.
    var rangeNumbers: (now: Double, min: Double?, max: Double?)? {
        let number = { (key: String) in self.props[key].flatMap { Double($0.trimmingCharacters(in: .whitespaces)) }.flatMap { $0.isFinite ? $0 : nil } }
        guard let role = rangeRole, let now = number("accessibilityValueNow") else { return nil }
        let unbounded = role == "spinbutton"
        return (now, number("accessibilityValueMin") ?? (unbounded ? nil : 0), number("accessibilityValueMax") ?? (unbounded ? nil : 100))
    }
    /// What the platform speaks for a range role: `aria-valuetext`, else
    /// its value as a percentage of its bounds, as UIKit's progress view and
    /// slider speak theirs ("30%"), or a `spinbutton`'s number itself, as
    /// WebKit on iOS speaks one ("3"); nil with neither.
    var rangeValueText: String? {
        guard let role = rangeRole else { return nil }
        if let text = props["accessibilityValueText"], !text.isEmpty { return text }
        guard let n = rangeNumbers else { return nil }
        guard role != "spinbutton", let low = n.min, let high = n.max else {
            return NumberFormatter.localizedString(from: NSNumber(value: n.now), number: .decimal)
        }
        let fraction = high > low ? (Swift.min(Swift.max(n.now, low), high) - low) / (high - low) : 0
        return NumberFormatter.localizedString(from: NSNumber(value: fraction), number: .percent)
    }
    /// A drawn `slider` or `spinbutton`: one an assistive app may step, which
    /// the author's key handler does (`stepRange`).
    var adjustsRange: Bool { rangeRole == "slider" || rangeRole == "spinbutton" }
    /// An assistive app's increment (`up`) or decrement of a drawn `slider` or
    /// `spinbutton`, which only its author's keys move (`adjustKeys`): ArrowUp
    /// or ArrowDown for a spin button (ARIA's keys for one) or an
    /// `aria-orientation="vertical"` slider. False where there is nothing to step.
    @discardableResult
    func stepRange(up: Bool) -> Bool {
        guard adjustsRange, !inert, presenter?.views[id] === self else { return false }
        adjustKeys(up: up, vertical: rangeRole == "spinbutton" || props["accessibilityOrientation"] == "vertical")
        return true
    }
    /// An assistive app's increment (`up`) or decrement as the range's arrow
    /// key: a keydown and a keyup at this node for the author's `key` and
    /// `keyup` handlers, as WebKit adjusts an ARIA range
    /// (`AccessibilityNodeObject::postKeyboardKeysForValueChange`): ArrowUp or
    /// ArrowDown for a `vertical` one, else ArrowRight or ArrowLeft, swapped
    /// where the node's computed `direction` is `rtl`. `step` is the key's
    /// default action, a native range's own move: it runs between the two, as
    /// a keyboard's does, unless a handler called `preventDefault()` on the
    /// keydown (LLP 1069.001, amended 2026-11-16). The agent's held key sends
    /// one half at a time: `phase` "down" is the keydown and its `step`, a
    /// repeated one where `repeats`, and "up" the keyup.
    package func adjustKeys(up: Bool, vertical: Bool = false, phase: String? = nil, repeats: Bool = false, step: () -> Void = {}) {
        guard let presenter else { return }
        let key = if vertical {
            up ? "ArrowUp" : "ArrowDown"
        } else {
            up == ((style["direction"]?.string ?? presenter.documentDirection) != "rtl") ? "ArrowRight" : "ArrowLeft"
        }
        if phase != "up", !presenter.keyDown(at: self, key, code: key, repeats: repeats) { step() }
        if phase != "down" { presenter.keyUp(at: self, key, code: key) }
    }
    var accessibilityVisible: Bool {
        guard paragraphOwner.window != nil, !inert, accessibilityExposed else { return false }
        #if os(macOS)
        var ancestor: NSView? = paragraphOwner
        #else
        var ancestor: UIView? = paragraphOwner
        #endif
        while let view = ancestor {
            if view.isHidden || (view as? NodeView)?.inert == true { return false }
            ancestor = view.superview
        }
        return true
    }
}

extension NodeView {
    /// The object the platform serves for this node — its field, native
    /// control or text area, else itself — given its description (AXHelp,
    /// UIKit's hint) and, on AppKit, `aria-required` (AXRequired) and a
    /// field's name. Each AppKit write posts a notification, so only a
    /// change is written.
    func applyFormAccessibility() {
        let description = accessibleDescription
        #if os(macOS)
        // A control's typed values are what AppKit serves its cell.
        let target: NSView = field ?? presenter?.controls.controls[id] ?? textArea as NSView? ?? self
        let required = props["accessibilityRequired"] == "true"
        let enabled = !disabled && !ariaUnavailable
        if target === self {
            // The host owns these values on the node; native controls still
            // read their cell's values below.
            // Help is written at the first sync even when nil, or AppKit serves
            // the tooltip as help. Required is AppKit's false on a new view and
            // nothing else writes it, so it is written only once it differs.
            var last = lastAccessibilityWrite
            if !last.formInitialized || last.enabled != enabled { setAccessibilityEnabled(enabled); last.enabled = enabled }
            if !last.formInitialized || last.help != description { setAccessibilityHelp(description); last.help = description }
            if last.required != required { setAccessibilityRequired(required); last.required = required }
            last.formInitialized = true
            lastAccessibilityWrite = last
        } else {
            if target.isAccessibilityEnabled() != enabled { target.setAccessibilityEnabled(enabled) }
            if target.accessibilityHelp() != description { target.setAccessibilityHelp(description) }
            if target.isAccessibilityRequired() != required { target.setAccessibilityRequired(required) }
        }
        // An `input`'s `aria-label` names its field, as a text area's names it.
        if let field, field.accessibilityLabel() != authoredLabel { field.setAccessibilityLabel(authoredLabel) }
        #else
        // UIKit has no property for `aria-required`, `aria-invalid`, `aria-haspopup` or `aria-current` (a button's current is its selected trait, NodeViewIOS).
        let target: UIView = field ?? presenter?.controls.controls[id] ?? textArea as UIView? ?? self
        // Only on change: a set is kept in UIKit's associated object table.
        if target.accessibilityTraits.contains(.notEnabled) != (disabled || ariaUnavailable) { target.accessibilityTraits.formSymmetricDifference(.notEnabled) }
        if target.accessibilityHint != description { target.accessibilityHint = description }
        #endif
        let hasRefs = props["accessibilityActions"] != nil
        if hasRefs || hadFormActionRefs {
            if target !== self { syncControlActions(target) }
            #if !os(macOS)
            if let item = presenter?.navigation.shownBarItem(id) { syncProjectedActions(item) }
            if let grip = projectedReorderResponder(accessibility: true) { syncProjectedActions(grip) }
            #endif
            hadFormActionRefs = hasRefs
        }
        #if os(macOS)
        if target === self, kind == "view", props["accessibilityActions"] != nil { updateRoleAccessibility() }
        #endif
    }
}

#if os(macOS)
/// A text field's cell, the object AppKit serves for an `input`: it adds
/// the ARIA states AppKit has no property for (`NodeView.ariaAttribute`),
/// read from the node that holds the field.
final class FieldCell: NSTextFieldCell {
    private var numberField: Field? {
        guard let field = controlView as? Field, field.numberOwner != nil else { return nil }
        return field
    }
    /// The session's editor, which tells the field's node what the window's does not (`FieldEditor`).
    override func fieldEditor(for controlView: NSView) -> NSTextView? {
        // Through its delegate, the node, wherever the field is: a prompt's
        // alert holds it in its accessory view (AlertsMac.swift).
        let node = (controlView as? NSTextField)?.delegate as? NodeView
        return node?.presenter?.fieldEditor ?? super.fieldEditor(for: controlView)
    }
    override func drawingRect(forBounds rect: NSRect) -> NSRect {
        let node = fieldNode, appKit = super.drawingRect(forBounds: rect)
        return node?.nativeEditorRect(in: rect) ?? node?.authoredEditorRect(appKit, in: rect) ?? appKit
    }
    override func titleRect(forBounds rect: NSRect) -> NSRect {
        let node = fieldNode, appKit = super.titleRect(forBounds: rect)
        return node?.nativeEditorRect(in: rect) ?? node?.authoredEditorRect(appKit, in: rect) ?? appKit
    }
    override func drawInterior(withFrame cellFrame: NSRect, in controlView: NSView) {
        drawingAntialiased(fieldNode?.drawsAntialiased == true) { super.drawInterior(withFrame: cellFrame, in: controlView) }
    }
    /// A borderless cell puts the field editor at the rect it is given (the
    /// field's bounds), not at its drawing rect: an author-drawn field's
    /// editor gets its line's rect, so the text and the placeholder stand
    /// where the cell draws them while it is edited too.
    override func select(withFrame rect: NSRect, in controlView: NSView, editor textObj: NSText, delegate: Any?, start selStart: Int, length selLength: Int) {
        super.select(withFrame: fieldNode?.authoredEditorRect(rect, in: rect) ?? rect, in: controlView, editor: textObj, delegate: delegate, start: selStart, length: selLength)
    }
    override func edit(withFrame rect: NSRect, in controlView: NSView, editor textObj: NSText, delegate: Any?, event: NSEvent?) {
        super.edit(withFrame: fieldNode?.authoredEditorRect(rect, in: rect) ?? rect, in: controlView, editor: textObj, delegate: delegate, event: event)
    }
    override func accessibilityAttributeNames() -> [NSAccessibility.Attribute] {
        super.accessibilityAttributeNames() + NodeView.ariaAttributes.filter { fieldNode?.ariaAttribute($0) != nil }.map { .init(rawValue: $0) }
            + (numberField != nil ? [.minValue, .maxValue] : [])
            + ((controlView as? NSTextField)?.comboOwner != nil ? [.expanded] : [])
    }
    override func accessibilityAttributeValue(_ attribute: NSAccessibility.Attribute) -> Any? {
        if let value = (controlView as? NSTextField)?.comboboxAttribute(attribute) { return value }
        if let field = numberField {
            switch attribute {
            case .role: return NSAccessibility.Role.incrementor.rawValue
            case .minValue: return field.numberBounds?.min
            case .maxValue: return field.numberBounds?.max
            default: break
            }
        }
        return fieldNode?.ariaAttribute(attribute.rawValue) ?? super.accessibilityAttributeValue(attribute)
    }
    override func accessibilityActionNames() -> [NSAccessibility.Action] {
        super.accessibilityActionNames() + (numberField != nil ? [.increment, .decrement] : [])
    }
    override func accessibilityPerformAction(_ action: NSAccessibility.Action) {
        if let field = numberField {
            if action == .increment { _ = field.numberOwner?.step(up: true); return }
            if action == .decrement { _ = field.numberOwner?.step(up: false); return }
        }
        super.accessibilityPerformAction(action)
    }
}
/// A password field's, as `FieldCell`.
final class SecureFieldCell: NSSecureTextFieldCell {
    override func drawingRect(forBounds rect: NSRect) -> NSRect {
        let node = fieldNode, appKit = super.drawingRect(forBounds: rect)
        return node?.nativeEditorRect(in: rect) ?? node?.authoredEditorRect(appKit, in: rect) ?? appKit
    }
    override func titleRect(forBounds rect: NSRect) -> NSRect {
        let node = fieldNode, appKit = super.titleRect(forBounds: rect)
        return node?.nativeEditorRect(in: rect) ?? node?.authoredEditorRect(appKit, in: rect) ?? appKit
    }
    override func drawInterior(withFrame cellFrame: NSRect, in controlView: NSView) {
        drawingAntialiased(fieldNode?.drawsAntialiased == true) { super.drawInterior(withFrame: cellFrame, in: controlView) }
    }
    /// As `FieldCell`'s.
    override func select(withFrame rect: NSRect, in controlView: NSView, editor textObj: NSText, delegate: Any?, start selStart: Int, length selLength: Int) {
        super.select(withFrame: fieldNode?.authoredEditorRect(rect, in: rect) ?? rect, in: controlView, editor: textObj, delegate: delegate, start: selStart, length: selLength)
    }
    override func edit(withFrame rect: NSRect, in controlView: NSView, editor textObj: NSText, delegate: Any?, event: NSEvent?) {
        super.edit(withFrame: fieldNode?.authoredEditorRect(rect, in: rect) ?? rect, in: controlView, editor: textObj, delegate: delegate, event: event)
    }
    override func accessibilityAttributeNames() -> [NSAccessibility.Attribute] {
        super.accessibilityAttributeNames() + NodeView.ariaAttributes.filter { fieldNode?.ariaAttribute($0) != nil }.map { .init(rawValue: $0) }
    }
    override func accessibilityAttributeValue(_ attribute: NSAccessibility.Attribute) -> Any? {
        fieldNode?.ariaAttribute(attribute.rawValue) ?? super.accessibilityAttributeValue(attribute)
    }
}

extension NodeView {
    /// What VoiceOver reaches, as the web's accessibility tree and iOS's
    /// traits have it: a pressable is a button — a link, checkbox, radio,
    /// switch or menu item when its role says so — a labelled image (or
    /// `role="img"`, an svg's) an image, and a `group`, `radiogroup`, `menu`
    /// or `menubar` a container of its children
    /// (`containerRoles`). Headings are paragraphs (`updateTextAccessibility`); names
    /// come from `syncAccessibility`.
    func updateRoleAccessibility() {
        let role = props["accessibilityRole"]
        let declaresActions = props["accessibilityActions"].map { !Self.idRefs($0).isEmpty } ?? false
        if !declaresActions { lastAccessibilityWrite.actionGroup = false }
        // A role over a paragraph writes over its text's (`updateTextAccessibility`).
        if actsAsButton { lastAccessibilityWrite.text = nil
            setAccessibilityElement(true)
            if let checked = checkedRole { setAccessibilityChecked(checked.role, checked.checked) }
            else { setAccessibilityToggle(pressedState, else: buttonRole) }
            // A link's `AXURL` is its `href`, as a run's is (X78).
            let url = role == "link" ? linkDestination.flatMap { URL(string: $0) } : nil
            if accessibilityURL() != url { setAccessibilityURL(url) }
            setAccessibilitySelected(props["accessibilitySelected"] == "true")
            if let expanded = props["accessibilityExpanded"] { setAccessibilityExpanded(expanded == "true") }
        } else if kind == "image" || role == "img" { lastAccessibilityWrite.text = nil
            let labelled = authoredLabel != nil
            setAccessibilityElement(labelled)
            setAccessibilityRole(labelled ? .image : nil)
        } else if let container = role.flatMap({ Self.containerRoles[$0] }) { lastAccessibilityWrite.text = nil
            setAccessibilityElement(true)
            if accessibilityRole() != container { setAccessibilityRole(container) }
            if accessibilitySubrole() != nil { setAccessibilitySubrole(nil) }
        } else if let subrole = groupSubrole.map(NSAccessibility.Subrole.init(rawValue:)) { lastAccessibilityWrite.text = nil
            // A live-region, dialog or region role as WebKit serves it (Core-AAM): a
            // group whose subrole is the role, named only by its author, a
            // paragraph's words its children (`textAccessibilityChildren`).
            setAccessibilityElement(true)
            if accessibilityRole() != .group { setAccessibilityRole(.group) }
            if accessibilitySubrole() != subrole { setAccessibilitySubrole(subrole) }
            if isParagraph, accessibilityValue() != nil { setAccessibilityValue(nil); setAccessibilityLabel(props["accessibilityLabel"]) }
        } else if let range = rangeRole { lastAccessibilityWrite.text = nil
            // A range role is one element, its value between its bounds and
            // its `aria-valuetext` the description, as WebKit serves a drawn
            // one (LLP 1116 D8). Only a change is written: each posts.
            // A meter names the authored view for VoiceOver. It has no native gauge to tint.
            let axRole: NSAccessibility.Role = ["slider": .slider, "meter": .levelIndicator, "scrollbar": .scrollBar, "spinbutton": .incrementor][range] ?? .progressIndicator
            setAccessibilityElement(true)
            if accessibilityRole() != axRole { setAccessibilityRole(axRole) }
            let n = rangeNumbers
            let now = n.map { NSNumber(value: $0.now) }, low = n?.min.map { NSNumber(value: $0) }, high = n?.max.map { NSNumber(value: $0) }
            if (accessibilityValue() as? NSNumber) != now { setAccessibilityValue(now) }
            if (accessibilityMinValue() as? NSNumber) != low { setAccessibilityMinValue(low) }
            if (accessibilityMaxValue() as? NSNumber) != high { setAccessibilityMaxValue(high) }
            let text = props["accessibilityValueText"].flatMap { $0.isEmpty ? nil : $0 }
            if accessibilityValueDescription() != text { setAccessibilityValueDescription(text) }
        } else if let table = tableRole { lastAccessibilityWrite.text = nil
            // A table's or a description list's element (`TableAccessibility`).
            setAccessibilityElement(true)
            if accessibilityRole() != table.role { setAccessibilityRole(table.role) }
            if accessibilitySubrole() != table.subrole { setAccessibilitySubrole(table.subrole) }
        } else if !isParagraph, field == nil, textArea == nil, kind == "view",
                  declaresActions,
                  hasReferencedAction() || lastAccessibilityWrite.actionGroup {
            setAccessibilityElement(true)
            if accessibilityRole() != .group { setAccessibilityRole(.group) }
            lastAccessibilityWrite.actionGroup = true
            let name = accessibleName
            if accessibilityLabel() != name { setAccessibilityLabel(name) }
        } else if !isParagraph, super.isAccessibilityElement() {
            // None of these roles now (one removed at runtime): a plain view
            // again, as a new one is, without the role's subrole or values.
            // A paragraph is reset by `updateTextAccessibility`.
            setAccessibilityElement(false)
            setAccessibilityRole(nil)
            if accessibilitySubrole() != nil { setAccessibilitySubrole(nil) }
            if accessibilityValue() != nil { setAccessibilityValue(nil) }
            if accessibilityMinValue() != nil { setAccessibilityMinValue(nil) }
            if accessibilityMaxValue() != nil { setAccessibilityMaxValue(nil) }
            if accessibilityValueDescription() != nil { setAccessibilityValueDescription(nil) }
        }
    }
}

/// The web area a dialog drawn in the page is served in, as its parent.
/// VoiceOver names a dialog as the keyboard focus enters it, before the
/// focused control ("<name>, dialog, with <n> items, <control>"), only
/// when an `AXWebArea` is among the dialog's ancestors, as one is above
/// every dialog in Chrome (measured on macOS 27.2: the same dialog under
/// no web area read the control alone). An announcement cannot put the
/// dialog first: VoiceOver spoke one after the focused control's words at
/// each priority, whether posted before the focus moved or after
/// (measured). An alert dialog is read as Chrome's is: the control, then
/// the dialog's name, role and description (measured).
///
/// It is the dialog's parent and no element's child: the tree from the
/// window down does not hold it, so VoiceOver moves, interacts and stops
/// interacting in the dialog as in a group (measured: the same steps and
/// words), where a web area served as a child was a stop VoiceOver's
/// cursor did not move on from. A dialog in a sheet or in AppKit's popover
/// has none: VoiceOver reads it by its window ("In dialog", "In popover").
final class DialogWebArea: NSAccessibilityElement, InspectionOwned {
    weak var dialog: NodeView?
    init(_ dialog: NodeView) {
        self.dialog = dialog
        super.init()
    }
    var inspectionViewId: UInt32? { dialog?.id }
    override func accessibilityRole() -> NSAccessibility.Role? { .init(rawValue: "AXWebArea") }
    override func accessibilityParent() -> Any? { dialog?.pageAccessibilityParent }
    override func accessibilityChildren() -> [Any]? { dialog.map { [$0] } }
    override func accessibilityFrame() -> NSRect { dialog?.accessibilityFrame() ?? .zero }
    override func accessibilityWindow() -> Any? { dialog?.window }
    override func accessibilityTopLevelUIElement() -> Any? { dialog?.window }
}

extension NodeView {
    /// The web area above this node while it is a dialog drawn in the page
    /// (`DialogWebArea`). It reads the host's own state, as
    /// `accessibilityRoleDescription` does, since it serves AppKit's requests.
    var dialogWebArea: DialogWebArea? {
        guard !Self.servingPageParent, ["AXApplicationDialog", "AXApplicationAlertDialog"].contains(groupSubrole ?? ""), let window, !window.isSheet,
              let presenter, !presenter.menus.hosts(window) else { return nil }
        if let webArea { return webArea }
        let area = DialogWebArea(self)
        webArea = area
        return area
    }
    /// AppKit's parent for the view, read with no web area served: NSView's
    /// `accessibilityParent()` asks the legacy `accessibilityAttributeValue(.parent)`,
    /// which would serve the web area as the web area's own parent.
    func withoutWebArea(_ parent: () -> Any?) -> Any? {
        Self.servingPageParent = true
        defer { Self.servingPageParent = false }
        return parent()
    }
    nonisolated(unsafe) private static var servingPageParent = false
}

extension NodeView {
    /// A dialog or alert dialog says AppKit's "dialog", the role description
    /// of a dialog window and an alert's, where AppKit would derive "group"
    /// from the subrole and WebKit says "web dialog". It reads the host's
    /// own subrole: with the `accessibilitySubrole()` getter called here,
    /// another process (VoiceOver) was served no role description for a
    /// group or a menu (measured), so a labelled group read without "group".
    package override func accessibilityRoleDescription() -> String? {
        switch groupSubrole {
        case "AXApplicationDialog", "AXApplicationAlertDialog": return NSAccessibility.Role.window.description(with: .dialog)
        // Chromium's and WebKit's word for a named region (Core-AAM), which
        // AppKit has none of: it would say "group".
        case "AXLandmarkRegion": return "region"
        default: return super.accessibilityRoleDescription()
        }
    }
    /// VoiceOver's show menu (AXShowMenu, VO-⇧-M) is the ContextMenu key's
    /// request at this node (X84), as Chrome sends both through Blink's
    /// `ShowNonLocatedContextMenu`: the `contextmenu`, then the
    /// `contextPopover`'s menu, of the first node from this one up that
    /// answers (`contextTarget`; the event bubbles), at this one's drawn
    /// middle; where none does, the menu a right-click there would show
    /// (`unansweredContextMenu`), as AppKit's show menu pops a view's menu.
    package override func accessibilityPerformShowMenu() -> Bool {
        guard let presenter, presenter.views[id] === self, let point = presenter.contextPoint(self), let window else { return false }
        guard presenter.contextTarget(self) == nil else { return showMenuTarget.map { presenter.contextMenu($0, at: point, from: self) } ?? false }
        return presenter.unansweredContextMenu(at: point, from: self, in: window)
    }
    /// AppKit offers every action whose method the class implements; show
    /// menu only where something answers it, as AppKit offers it only on a
    /// view with a `menu`: a node whose `contextmenu` or `contextPopover`
    /// runs, or where the view drawn at its middle, or one above it, holds
    /// selected text or a menu (`offersKeyboardMenu`). A responder past the
    /// session's view (an app's menu) cannot be judged ahead, so a node only
    /// it answers is not offered. AppKit's accessibility server performs
    /// show menu there all the same when another process asks (measured on
    /// macOS 27.2: `AXUIElementPerformAction` succeeds on an element that
    /// does not list it), though an assistive app reading the element's
    /// actions does not see it there. Increment and decrement only on a
    /// drawn `slider` or `spinbutton` (`stepRange`).
    package override func isAccessibilitySelectorAllowed(_ selector: Selector) -> Bool {
        switch selector {
        case #selector(accessibilityPerformShowMenu): return showMenuTarget != nil || offersUnansweredMenu
        case #selector(accessibilityPerformIncrement), #selector(accessibilityPerformDecrement): return adjustsRange
        default: return super.isAccessibilitySelectorAllowed(selector)
        }
    }
    package override func accessibilityPerformIncrement() -> Bool { stepRange(up: true) }
    package override func accessibilityPerformDecrement() -> Bool { stepRange(up: false) }
    package override func accessibilityChildrenInNavigationOrder() -> [any NSAccessibilityElementProtocol]? { treeNavigationOrder }
    /// A menu's selected child is the row that holds the focus, and that row
    /// is selected, as AppKit's menu serves its highlighted item (measured:
    /// `AXSelectedChildren` and `AXSelected` follow the highlight).
    package override func accessibilitySelectedChildren() -> [Any]? {
        guard isMenu, let presenter else { return super.accessibilitySelectedChildren() }
        return focusedMenuRow.map { [presenter.keyView(of: $0)] } ?? []
    }
    package override func isAccessibilitySelected() -> Bool {
        guard isMenuItem, let menu = owningMenu else { return super.isAccessibilitySelected() }
        return menu.focusedMenuRow === self
    }
    private var offersUnansweredMenu: Bool {
        guard let presenter, presenter.views[id] === self, presenter.contextTarget(self) == nil, presenter.contextUnanswered(self),
              let point = presenter.contextPoint(self), let window else { return false }
        return presenter.offersKeyboardMenu(at: point, in: window)
    }
    private var showMenuTarget: NodeView? {
        guard let presenter, presenter.views[id] === self, !formDisabled, !inert, field == nil, textArea == nil,
              let target = presenter.contextTarget(self), !target.formDisabled, !target.authoredInert else { return nil }
        return target
    }
    /// The host's own record of the flag, for code that serves an
    /// accessibility request: AppKit drops its reply to another process
    /// (VoiceOver) when the code serving it calls `isAccessibilityHidden()`,
    /// and the client is told the attribute is unsupported.
    package override func setAccessibilityHidden(_ hidden: Bool) {
        accessibilityHiddenWritten = hidden
        super.setAccessibilityHidden(hidden)
    }
}

extension NSView {
    /// `children` without the nodes the host hid from accessibility
    /// (`setAccessibilityHidden`: inert, behind a modal dialog, `aria-hidden`
    /// above). AppKit serves such a view to another process all the same
    /// (measured: an `inert` page's button was VoiceOver's to land on), where
    /// a browser leaves an inert subtree out of its accessibility tree. A
    /// hidden view that is no element hoists nothing: its own children are
    /// none (`NodeView.accessibilityChildren`).
    func exposed(_ children: [Any]?) -> [Any]? {
        children?.filter { ($0 as? NodeView)?.accessibilityHiddenWritten != true }
    }
    /// VoiceOver's order, `AXChildrenInNavigationOrder`, as the children
    /// `AXChildren` serves: the order the author wrote, as a browser serves
    /// the DOM's. AppKit's own sorts them by frame, so a chip laid over a
    /// textarea's top-left corner was read before the textarea.
    /// `NSAccessibilityElement` (a paragraph's runs) does not formally adopt
    /// the protocol the property is typed with; the cast is only nominal.
    var treeNavigationOrder: [any NSAccessibilityElementProtocol]? {
        accessibilityChildren()?.map { unsafeBitCast($0 as AnyObject, to: (any NSAccessibilityElementProtocol).self) }
    }
    /// Core-AAM's toggle button: `AXCheckBox`, subrole `AXToggle`, value 0, 1
    /// or 2 (mixed); `role` when `pressed` is nil.
    func setAccessibilityToggle(_ pressed: String?, else role: NSAccessibility.Role) {
        setAccessibilityRole(pressed == nil ? role : .checkBox)
        setAccessibilitySubrole(pressed == nil ? nil : .toggle)
        setAccessibilityValue(pressed.map { $0 == "mixed" ? 2 : $0 == "true" ? 1 : 0 })
    }
    /// Core-AAM's checkable roles: `checkbox` is `AXCheckBox`, `switch` an
    /// `AXCheckBox` whose subrole is `AXSwitch`, `radio` an `AXRadioButton`;
    /// the value 1 when checked, else 0.
    func setAccessibilityChecked(_ role: String, _ checked: Bool) {
        setAccessibilityRole(role == "radio" ? .radioButton : .checkBox)
        setAccessibilitySubrole(role == "switch" ? .switch : nil)
        setAccessibilityValue(checked ? 1 : 0)
    }
}
#else
extension UIView {
    /// A toggle button as UIKit has one: the `toggleButton` trait, and the
    /// value VoiceOver reads as its state ("1" on, "0" off, "2" mixed).
    func setAccessibilityToggle(_ pressed: String?) {
        if accessibilityTraits.contains(.toggleButton) != (pressed != nil) { accessibilityTraits.formSymmetricDifference(.toggleButton) }
        accessibilityValue = pressed.map { $0 == "mixed" ? "2" : $0 == "true" ? "1" : "0" }
    }
    /// A checkable role as UIKit reads one (LLP 1115.000 D13.3): a checkbox
    /// or switch is a toggle, the `toggleButton` trait with UIKit's value,
    /// "1" or "0", which VoiceOver speaks in the reader's language (as the
    /// native checkbox, `ControlsIOS`); a radio is a button, selected while
    /// checked. Called after `setAccessibilityToggle`, which it overrides.
    func setAccessibilityChecked(_ role: String, _ checked: Bool) {
        if role == "radio" {
            accessibilityTraits.remove(.toggleButton)
            accessibilityValue = nil
            if checked { accessibilityTraits.insert(.selected) }
        } else {
            accessibilityTraits.insert(.toggleButton)
            accessibilityValue = checked ? "1" : "0"
        }
    }
}
#endif

/// What an authored tab shows as one segment of the system's segmented
/// control (LLP 1035.001 D10): its one image, or its words.
package enum SegmentFace: Equatable { case image(NodeView), symbol(String), title(String) }

extension NodeView {
    /// How this tab shows as a segment, or nil when a segment cannot show
    /// what was authored: exactly one image child is the segment's image;
    /// text alone is its title — the visible words, with an `aria-label`
    /// that says more (`Temp`, named `Temperature`) its accessibility label
    /// (LLP 1116 D6). An icon beside a label, a badge, or any other node
    /// keeps the authored rendering — the web's, where a role never changes
    /// what is drawn.
    package var segmentFace: SegmentFace? {
        // A native button's face, not views (LLP 1069.011.000 D4): a symbol
        // alone (named by its label), or a title.
        if isNativeButton {
            guard let face, face.fits else { return nil }
            if let symbol = face.symbol, face.title == nil { return .symbol(symbol) }
            if let title = face.title, face.symbol == nil { return .title(title) }
            return nil
        }
        let children = childNodes
        // An `aria-hidden` child (an icon glyph) is drawn but not named: no
        // segment shows one thing and is named another (habits F16).
        if children.contains(where: { $0.props["accessibilityElementsHidden"] == "true" }) { return nil }
        if children.count == 1, children[0].kind == "image" { return .image(children[0]) }
        let text = accessibleText
        guard !children.isEmpty, !text.isEmpty, children.allSatisfy(\.isParagraph) else { return nil }
        return .title(text)
    }
}

extension Presenter {
    #if !os(macOS)
    /// Native presentations carry views out of their authored ancestry.
    func accessibilityParent(of view: UIView) -> UIView? {
        menus.logicalParent(of: view) ?? groupedLists?.logicalParent(of: view)
            ?? (view as? NodeView).flatMap { navigation.logicalParent(of: $0) } ?? navigation.lifted?.parent(of: view) ?? view.superview
    }
    #endif
    /// What `syncAccessibility` writes of a node a staged batch made, while
    /// it is prepared (LLP 1072 T13): its form facts. False for what the
    /// reveal's pass writes instead: a live region or an autofocus, which
    /// speak or move the focus when the node is seen, and a button, whose
    /// name is read from content.
    func prepareAccessibility(_ node: NodeView) -> Bool {
        guard node.livePoliteness == nil, node.props["autofocus"] != "true" else { return false }
        guard !(node.actsAsButton || node.props["accessibilityRole"] == "button") || node.isNativeButton else { return false }
        node.applyFormAccessibility()
        return true
    }

    /// Names, live regions and autofocus. `changed` limits the pass to the
    /// views a batch touched and their ancestors — a button's name reads its
    /// subtree — plus every live region and pending autofocus; nil reads
    /// every view.
    package func syncAccessibility(changed: Set<UInt32>? = nil, disabledRoots: Set<UInt32> = []) {
        guard Thread.isMainThread else {
            DispatchQueue.main.async { [weak self] in self?.syncAccessibility() }
            return
        }
        #if !os(macOS)
        for id in chrome.inlineActionOwners { views[id]?.updateTextAccessibility() }
        #endif
        let nodes: [NodeView]
        if let changed {
            let indexed = chrome.ids("accessibilityLive").union(chrome.ids("role:status")).union(chrome.ids("role:alert")).union(chrome.ids("autofocus"))
            var ids = changed.union(indexed)
            if !disabledRoots.isEmpty {
                for node in views.values {
                    #if os(macOS)
                    var ancestor: NSView? = node
                    #else
                    var ancestor: UIView? = node
                    #endif
                    while let view = ancestor {
                        if let owner = view as? NodeView, disabledRoots.contains(owner.id) { ids.insert(node.id); break }
                        #if os(macOS)
                        ancestor = menus.parent(of: view)
                        #else
                        ancestor = accessibilityParent(of: view)
                        #endif
                    }
                }
            }
            nodes = ids.compactMap { views[$0] }.sorted { $0.id < $1.id }
        } else {
            autofocusProcessed.formIntersection(Set(views.values.map { ObjectIdentifier($0) }))
            nodes = views.values.sorted(by: { $0.id < $1.id })
        }
        // A description reads the text of the elements it names, wherever they changed.
        let described = changed == nil ? [] : chrome.ids("accessibilityDescribedBy").union(chrome.ids("accessibilityActions")).subtracting(nodes.map(\.id)).compactMap { views[$0] }
        for node in described { node.applyFormAccessibility() }
        // A name read from other elements follows their text (ledger2 Rough 3).
        for node in chrome.ids("accessibilityLabelledBy").compactMap({ views[$0] }) {
            if node.isNativeButton {
                #if os(macOS)
                guard let button = controls.controls[node.id] as? NativeButtonMac else { continue }
                let name = node.authoredLabel ?? button.written?.face.title
                if button.accessibilityLabel() != name { button.setAccessibilityLabel(name) }
                #else
                guard let button = controls.controls[node.id] as? NativeButtonIOS else { continue }
                let name = node.authoredLabel ?? button.written?.face.title
                if button.accessibilityLabel != name { button.accessibilityLabel = name }
                #endif
                // Keep the configuration guard current without rewriting the
                // face or restarting native animations for referenced text.
                button.written?.label = name
            } else if let control = controls.controls[node.id], control.superview != nil {
                // A native control is its node's accessibility element (`ControlsIOS`, `ControlsMac`).
                #if os(macOS)
                if control.accessibilityLabel() != node.authoredLabel { control.setAccessibilityLabel(node.authoredLabel) }
                #else
                if control.accessibilityLabel != node.authoredLabel { control.accessibilityLabel = node.authoredLabel }
                if node.props["type"] == "select" { assign(control, \.accessibilityValue, controls.selectValue(for: node)) }
                #endif
            } else {
                #if os(macOS)
                if node.accessibilityLabel() != node.accessibleName { node.setAccessibilityLabel(node.accessibleName) }
                #else
                if node.accessibilityLabel != node.accessibleName { node.accessibilityLabel = node.accessibleName }
                node.updateImageAccessibility()
                #endif
                node.video?.update()
            }
        }
        for node in nodes {
            node.applyFormAccessibility()
            // A native button's control is its accessibility element (LLP 1069.011 D4).
            if (node.actsAsButton || node.props["accessibilityRole"] == "button") && !node.isNativeButton {
                #if os(macOS)
                let name = node.accessibleName
                if node.accessibilityLabel() != name { node.setAccessibilityLabel(name) }
                #else
                node.accessibilityLabel = node.accessibleName
                #endif
            }
            if let live = node.livePoliteness {
                let text = node.accessibleText
                if node.liveSpeaks(text, launching: launchAutofocusPending) {
                    #if os(macOS)
                    NSAccessibility.post(element: node.liveAnnouncementView ?? node.paragraphOwner, notification: .announcementRequested,
                        userInfo: [.announcement: text, .priority: (live == "assertive" ? NSAccessibilityPriorityLevel.high : .low).rawValue])
                    #else
                    Self.postAnnouncement(NSAttributedString(string: text,
                        attributes: [.accessibilitySpeechQueueAnnouncement: live == "polite"]))
                    #endif
                }
                node.liveText = text
            } else { node.liveText = nil }
            guard session?.autofocusHeld != true, launchAutofocusReleased || session?.booted != true, !autofocusProcessed.contains(ObjectIdentifier(node)), node.props["autofocus"] == "true",
                  !node.disabled else { continue }
            let shown = node.accessibilityVisible && node.bounds.width > 0 && node.bounds.height > 0
            #if os(macOS)
            guard shown, let window = node.window else { continue }
            let current = window.firstResponder, click = pressMount(node, in: window)
            if (current as? NodeView)?.returnsPointerFocusToCanvas != true { autofocusProcessed.insert(ObjectIdentifier(node)) }
            guard click != nil || current == nil || current === window || current === window.contentView || current === viewport || current === session?.view || (current as? NodeView)?.canvasInput != nil else { continue }
            // Blocked autofocus stays pending until the pointer hands focus back.
            autofocusProcessed.insert(ObjectIdentifier(node))
            let target = keyView(of: node)
            if target.acceptsFirstResponder, window.makeFirstResponder(target), let click,
               let editor = node.textArea ?? (node.field?.currentEditor() as? NSTextView) {
                editor.setSelectedRange(NSRange(location: Self.caret(in: editor, at: click), length: 0))
            }
            #else
            // Any focus a node holds stays, however it came (Charlie, 2026-10-17), except: the session's own
            // view holding it for its shortcuts (ShortcutsIOS), a surface control's from its touch, which the
            // author did not ask for, and the focus a press left on its control while that press's work runs,
            // which an autofocus the work mounts takes (PressHandoffIOS).
            func yields(_ view: UIView) -> Bool { (view as? NodeView)?.focusedBySurfaceTouch == true || pressHandsOff(view, to: node) }
            func hasFocus(_ view: UIView) -> Bool { (view.isFirstResponder && (view as? NodeView)?.canvasInput == nil && !yields(view) && !(view is ExactView)) || view.subviews.contains(where: hasFocus) }
            // A header's search field is the bar's (NavigationBarIOS), its own node hidden: it takes the focus
            // as `focus()` gives it, once the push that mounted it settles.
            let projected = node.headerField != nil
            guard shown || projected, let window = node.window ?? root.window else { continue }
            autofocusProcessed.insert(ObjectIdentifier(node))
            guard !hasFocus(window) else {
                HostLog.note(session, "focus: autofocus #\(node.id) not applied: \(Self.focusHolder(in: window)) holds the focus")
                continue
            }
            if projected {
                HostLog.note(session, "focus: autofocus #\(node.id)")
                autofocused(node)
                focusNode(node)
                continue
            }
            let target: UIResponder = node.textArea ?? node.field ?? node, caret = pressCaret(in: node)
            autofocused(node) // the app's focus now, as Tab's and focus(id)'s
            #if !os(tvOS)
            session?.view?.installKeyboardProbe()
            #endif
            let took = target.becomeFirstResponder()
            HostLog.note(session, took ? "focus: autofocus #\(node.id)" : "focus: autofocus #\(node.id) not applied: its view declined the focus")
            if took {
                if let (input, at) = caret { input.selectedTextRange = input.textRange(from: at, to: at) }
                autofocusedThisTurn = node
                DispatchQueue.main.async { [weak self] in self?.autofocusedThisTurn = nil }
            }
            #endif
        }
        #if os(macOS)
        // A `menu` says it opened and closed as AppKit's menu does
        // (AXMenuOpened, AXMenuClosed, on the menu; measured), so VoiceOver
        // says "menu" and, after, leaves the menu. One taken out of the
        // window said so as it left (`viewWillMove(toWindow:)`, FocusMac.swift).
        let shown = chrome.ids("role:menu").compactMap { views[$0] }.filter(\.accessibilityVisible)
        for menu in shown where !shownMenus.contains(where: { $0 === menu }) {
            NSAccessibility.post(element: menu, notification: .init(rawValue: "AXMenuOpened"))
            if menu.focusedMenuRow != nil {
                menusHeldFocus.add(menu)
                NSAccessibility.post(element: menu, notification: .selectedChildrenChanged)
            } else { menusHeldFocus.remove(menu) }
        }
        for menu in shownMenus where !shown.contains(where: { $0 === menu }) { menuClosed(menu) }
        shownMenus = shown
        if macAccessibilityModal.map(ObjectIdentifier.init) != toldModal { scheduleLanding() }
        #else
        syncModal()
        #endif
    }
    #if os(macOS)
    /// A shown `menu` closed: it says so while it is still an element to
    /// post on, and VoiceOver is sent back to the focus if a row of it held
    /// the focus. One whose rows never had it (opened by VO-Space and closed
    /// by Escape) leaves VoiceOver where it was, as AppKit's `NSMenu`, which
    /// never takes the focus, posts nothing after AXMenuClosed (measured).
    func menuClosed(_ menu: NodeView) {
        if menu.window != nil { NSAccessibility.post(element: menu, notification: .init(rawValue: "AXMenuClosed")) }
        if menusHeldFocus.contains(menu) {
            menusHeldFocus.remove(menu)
            landing.focusReturns = true
            scheduleLanding()
        }
    }
    /// VoiceOver is sent where the keyboard focus is once the commit that
    /// changed the modal or closed a menu has run its commands, so the
    /// landing is the element an opening commit's `focus()` or the focus
    /// given back chose, not the one the batch left.
    func scheduleLanding() {
        guard !landing.scheduled else { return }
        landing.scheduled = true
        DispatchQueue.main.async { [weak self] in self?.tellLanding() }
    }
    /// AppKit tells a dialog or a menu-like list that takes the focus by the
    /// focus: the focused element's AXFocusedUIElementChanged, last
    /// (measured with a sheet, a panel, an `NSPopover` and a child window
    /// whose field or row is the first responder; none posts a layout
    /// change). A changed modal also posts its one layout change
    /// (LLP 1080.003 D3), naming the same element: the focus when it is in
    /// the modal (posted on the modal), else the modal; as a modal goes,
    /// the focus given back, or the trigger of a popover that closed with
    /// the focus where it was, which VoiceOver returns to from an `NSMenu`
    /// while the focus stays put. The focus change is the host's only when AppKit did not post
    /// it: AppKit posts one as a view becomes the first responder of the
    /// active application's key window (measured), and a second for the
    /// same element is not AppKit's. VoiceOver names a dialog drawn in the
    /// page as the focus enters it (`DialogWebArea`).
    func tellLanding() {
        landing.scheduled = false
        let modal = macAccessibilityModal
        let focus = focusedNode.map { keyView(of: $0) }
        let (focusReturns, invoker, invokerFocus) = (landing.focusReturns, landing.invoker, landing.invokerFocus)
        landing.focusReturns = false
        landing.invoker = nil
        landing.invokerFocus = nil
        // A first responder that changed since the last landing in the
        // active application's key window: AppKit told it (measured; it
        // posts nothing for an inactive application's window).
        let toldByAppKit = focus.map { $0 !== landing.toldFocus && $0.window?.isKeyWindow == true && NSApp.isActive } ?? false
        defer { landing.toldFocus = focus }
        if modal.map(ObjectIdentifier.init) != toldModal {
            toldModal = modal.map(ObjectIdentifier.init)
            // The trigger only while the focus is the one the popover closed
            // with: a later command that moved it is where VoiceOver goes.
            var trigger: NSView?
            if let invoker, views[invoker.id] === invoker, invoker.accessibilityVisible,
               viewport.window.flatMap(menus.focusOwner) === invokerFocus,
               modal.map({ menus.contains($0, invoker) }) ?? true { trigger = keyView(of: invoker) }
            let target = trigger ?? modal.map(modalLanding) ?? focus
            // The focus in the modal is posted from the modal. Posted on the
            // page's scroll view, VoiceOver went to that view's child holding
            // the element, the modal, whenever the modal had just hidden the
            // trigger its cursor was on (VO-Space): it said "<name>, dialog"
            // and never the field that had the focus (measured). A modal
            // that is no element (no role) hears nothing posted on it, and
            // the scroll view serves its elements as its own children
            // (`PageScrollView`): the change is the scroll view's.
            let changed: NSView = (trigger == nil && focus != nil && target === focus ? modal : nil)
                .flatMap { $0.isAccessibilityElement() ? $0 : nil } ?? viewport
            NSAccessibility.post(element: changed, notification: .layoutChanged, userInfo: target.map { [.uiElements: [$0]] })
            if let focus, target === focus, !toldByAppKit { NSAccessibility.post(element: focus, notification: .focusedUIElementChanged) }
        } else if focusReturns, let focus, !toldByAppKit {
            NSAccessibility.post(element: focus, notification: .focusedUIElementChanged)
        }
    }
    /// Where VoiceOver goes as a modal arrives: the keyboard focus when it
    /// is in the modal (a field it autofocused, the button `focus()` named),
    /// else the modal, so it reads the modal's name and role.
    func modalLanding(_ modal: NodeView) -> NSView {
        guard let focused = focusedNode, menus.contains(modal, focused) else { return modal }
        return keyView(of: focused)
    }
    var macModalAccessibilityChildren: [NodeView]? {
        guard let modal = macAccessibilityModal else { return nil }
        // In its sheet the dialog is that window's (LLP 1115.002 D7.2): the page behind it exposes nothing.
        if modal.window !== viewport.window { return [] }
        return [modal] + menus.presented(within: modal).filter { $0 !== modal && $0.window === viewport.window }
    }
    /// The frontmost exposed authored modal, or the dialog in HTML's top
    /// layer. The viewport serves it directly so AppKit cannot flatten a
    /// scroll or a native control beside it into the accessible page.
    /// It serves AppKit's requests, so it reads the host's own state and
    /// never AppKit's accessibility getters (`setAccessibilityHidden`).
    var macAccessibilityModal: NodeView? {
        func hidden(_ view: NSView) -> Bool { (view as? NodeView)?.accessibilityHiddenWritten == true }
        if let active = dialogs.active, active.accessibilityVisible,
           active.props["accessibilityElementsHidden"] != "true", !hidden(active),
           leaving[active.id] == nil { return active }
        func path(_ view: NSView) -> [NSView] {
            Array(sequence(first: view, next: \.superview).prefix { $0 !== viewport }.reversed())
        }
        func inFront(_ a: NSView, of b: NSView) -> Bool {
            if a.isDescendant(of: b) { return true }
            if b.isDescendant(of: a) { return false }
            for (left, right) in zip(path(a), path(b)) where left !== right {
                if left.layer?.zPosition != right.layer?.zPosition { return (left.layer?.zPosition ?? 0) > (right.layer?.zPosition ?? 0) }
                let siblings = left.superview?.subviews ?? []
                return (siblings.firstIndex(of: left) ?? 0) > (siblings.firstIndex(of: right) ?? 0)
            }
            return false
        }
        func exposed(_ node: NodeView) -> Bool {
            guard node.props["accessibilityModal"] == "true", node.accessibilityVisible,
                  !hidden(node), leaving[node.id] == nil else { return false }
            for view in sequence(first: node as NSView, next: \.superview) {
                if hidden(view) { return false }
                guard let parent = view.superview else { break }
                if parent.subviews.contains(where: { sibling in
                    guard sibling !== view, let cover = sibling as? NodeView,
                          !cover.cssVisibilityHidden, !cover.isHidden, !hidden(cover),
                          !isLeaving(cover), cover.alphaValue == 1, let layer = cover.layer,
                          layer.opacity == 1, layer.backgroundColor?.alpha == 1,
                          layer.cornerRadius == 0, layer.mask == nil, CATransform3DIsIdentity(layer.transform)
                    else { return false }
                    // Only a painted opaque rectangle covering the entire
                    // dialog establishes occlusion. Intersecting boxes do not.
                    // AppKit's visibleRect can extend beyond an unclipped box.
                    return cover.convert(cover.visibleRect.intersection(cover.bounds), to: node).contains(node.bounds) && inFront(cover, of: view)
                }) { return false }
                if view === viewport { break }
            }
            return true
        }
        return chrome.ids("accessibilityModal").sorted().compactMap { views[$0] }.filter(exposed)
            .max { inFront($1, of: $0) }
    }
    #endif
    #if os(iOS) || os(tvOS)
    /// `aria-modal` (LLP 1080.003), after a batch and after a native
    /// transition settles. A view is modal while its prop is true and it is
    /// exposed: attached, displayed, not hidden, inert or leaving, with no
    /// accessibility-hidden ancestor and no visible sibling painted over it (a
    /// sheet's stack, say). UIKit hides a modal view's siblings
    /// (`accessibilityViewIsModal`), other modal views among them, so of
    /// siblings only the frontmost is modal, and one inside a branch another
    /// modal hides is not. VoiceOver moves into the innermost modal when that
    /// changes, or back to the screen, once no transition is running.
    package func syncModal() {
        let candidates = chrome.ids("accessibilityModal").sorted().compactMap { views[$0] }
        func ancestors(_ view: UIView) -> [UIView] { sequence(first: view, next: \.superview).map { $0 } }
        func inFront(_ a: UIView, of b: UIView) -> Bool {
            if a.layer.zPosition != b.layer.zPosition { return a.layer.zPosition > b.layer.zPosition }
            let order = a.superview?.subviews ?? []
            return (order.firstIndex(of: a) ?? 0) > (order.firstIndex(of: b) ?? 0)
        }
        // A cover is either a painted opaque node fully occluding the modal (matching macOS
        // `macAccessibilityModal`), or a controller's view (a sheet's stack) over it.
        func covers(_ sibling: UIView, inFrontOf at: UIView, covering modal: NodeView) -> Bool {
            guard sibling !== at, !sibling.isHidden, !sibling.accessibilityElementsHidden,
                  !sibling.bounds.isEmpty, inFront(sibling, of: at) else { return false }
            if let cover = sibling as? NodeView {
                let progressTrack = cover.kind == "control" && cover.props["type"] == "progress" && cover.props["value"] != nil
                let fill = (segments.control(of: cover.id) == nil && !cover.groundIsSheets && !cover.groundIsSplitColumns && !progressTrack ? cover.cgColor("background_color") : nil) ?? cover.fieldGround
                // Read committed style rather than `layer.backgroundColor` / `layer.cornerRadius`:
                // `syncModal()` runs at the end of `apply(_:)`, before `NodeLayer.display()` updates the layer.
                guard !cover.cssVisibilityHidden, cover.style["display"]?.string != "none",
                      !cover.drawnBySurface, !isLeaving(cover),
                      cover.alpha == 1, cover.layer.shownOpacity == 1,
                      cover.surface == nil, cover.vibrancyView == nil || cover.isParagraph,
                      cover.backgroundClip == "border-box", fill?.alpha == 1,
                      cover.cornerRadii(in: cover.bounds).allSatisfy({ $0 == 0 }),
                      cover.clipPath == nil, cover.style["mask_image"] == nil, cover.layer.boxMask == nil,
                      CATransform3DIsIdentity(cover.layer.transform)
                else { return false }
                // Only a painted opaque rectangle covering the entire dialog establishes occlusion.
                return cover.convert(cover.bounds, to: modal).contains(modal.bounds)
            }
            guard sibling.next is UIViewController, sibling.alpha > 0 else { return false }
            return sibling.convert(sibling.bounds, to: modal).contains(modal.bounds)
        }
        func covered(_ at: UIView, covering modal: NodeView) -> Bool {
            at.superview?.subviews.contains { covers($0, inFrontOf: at, covering: modal) } == true
        }
        func exposed(_ view: NodeView) -> Bool {
            guard view.props["accessibilityModal"] == "true", view.accessibilityVisible else { return false }
            // Hidden, undisplayed or painted over, it or any ancestor (a sheet's stack beside a root overlay).
            var below = true // covers are judged inside the session's viewport
            for at in ancestors(view) {
                if at === viewport || at === documentMount || at === fixedOverlay.viewportHolder { below = false }
                if at.accessibilityElementsHidden || (at as? NodeView)?.style["display"]?.string == "none" || (below && covered(at, covering: view)) { return false }
            }
            return true
        }
        // Shallowest first: a winner's siblings, and every branch they hold, are hidden.
        var winners: [NodeView] = []
        for view in candidates.filter(exposed).sorted(by: { ancestors($0).count < ancestors($1).count }) {
            let above = ancestors(view).dropFirst()
            if above.contains(where: { a in winners.contains { $0 !== a && $0.superview === a.superview } }) { continue }
            if let i = winners.firstIndex(where: { $0.superview === view.superview }) {
                if inFront(view, of: winners[i]) { winners[i] = view }
            } else { winners.append(view) }
        }
        for view in candidates + modalViews.allObjects {
            let modal = winners.contains { $0 === view }
            if view.accessibilityViewIsModal != modal { view.accessibilityViewIsModal = modal }
        }
        modalViews.removeAllObjects()
        for view in winners { modalViews.add(view) }
        guard !navigation.inTransition, !modals.inTransition else { return }
        let innermost = winners.max { (ancestors($0).count, $0.id) < (ancestors($1).count, $1.id) }
        let key = innermost.map { (id: $0.id, incarnation: $0.incarnation) }
        guard key?.id != announcedModal?.id || key?.incarnation != announcedModal?.incarnation else { return }
        announcedModal = key
        // nil: VoiceOver picks the first element it can reach, inside the modal while there is one.
        Self.postScreenChanged(nil)
    }
    #endif
}

/// A restart with carried state (a dev reload, a delivered update) replaces
/// every view. Focus follows the focused node's place in the runner's tree —
/// its index among its siblings at each level, and its type — and the
/// restarted tree autofocuses nothing; a node mounted later still may.
struct FocusPlace: Equatable {
    let path: [Int]
    let type: String
}

/// The runner's `tree` read, as parents, children and types.
private struct FocusTree {
    let roots: [UInt32]
    let nodes: [UInt32: (parent: UInt32?, type: String, children: [UInt32])]
    init?(_ json: String) {
        guard let object = try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any],
              let roots = object["roots"] as? [Int], let rows = object["nodes"] as? [[String: Any]] else { return nil }
        self.roots = roots.map { UInt32($0) }
        var nodes: [UInt32: (parent: UInt32?, type: String, children: [UInt32])] = [:]
        for row in rows {
            guard let id = row["id"] as? Int, let type = row["type"] as? String else { continue }
            nodes[UInt32(id)] = ((row["parent"] as? Int).map { UInt32($0) }, type, (row["children"] as? [Int] ?? []).map { UInt32($0) })
        }
        self.nodes = nodes
    }
    func place(of id: UInt32) -> FocusPlace? {
        guard let type = nodes[id]?.type else { return nil }
        var path: [Int] = [], at: UInt32? = id
        while let current = at, let node = nodes[current] {
            let siblings = node.parent.map { nodes[$0]?.children ?? [] } ?? roots
            guard let index = siblings.firstIndex(of: current) else { return nil }
            path.insert(index, at: 0)
            at = node.parent
        }
        return FocusPlace(path: path, type: type)
    }
    func view(at place: FocusPlace) -> UInt32? {
        var id: UInt32?, ids = roots
        for index in place.path {
            guard index < ids.count else { return nil }
            id = ids[index]
            ids = nodes[ids[index]]?.children ?? []
        }
        return id.flatMap { nodes[$0]?.type == place.type ? $0 : nil }
    }
}

extension Presenter {
    /// The node holding the focus: itself, its field (through its editor on
    /// AppKit) or its text area.
    package var focusedNode: NodeView? {
        views.values.filter { node in
            #if os(macOS)
            guard let responder = node.window?.firstResponder else { return false }
            return keyTarget(responder) === node
            #else
            return node.isFirstResponder || node.field?.isFirstResponder == true || node.textArea?.isFirstResponder == true
            #endif
        }.min(by: { $0.id < $1.id })
    }
    func focusPlace(tree json: String) -> FocusPlace? {
        focusedNode.flatMap { FocusTree(json)?.place(of: $0.id) }
    }
    /// A booted session's launch autofocus has not run yet: the agent's settle waits for it.
    var launchAutofocusPending: Bool { session?.booted == true && !launchAutofocusReleased }
    /// Runs a booted session's first autofocus the turn after its first activation, as UIKit apps focus
    /// in `viewDidAppear`. Showing the iOS keyboard or AppKit field editor earlier delays that frame.
    func releaseLaunchAutofocus() {
        guard !launchAutofocusReleased else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self, !launchAutofocusReleased, session?.state != .destroyed else { return }
            launchAutofocusReleased = true
            syncAccessibility()
            #if os(macOS)
            focusInitialKeyView() // LLP 1115.000 D7.5, after the author's `autofocus` had its say
            #endif
        }
    }

    func restoreFocus(_ kept: FocusPlace?, tree json: String) {
        // A restart that finds a focus ends the launch autofocus. One that finds none before the release leaves it pending.
        if kept != nil { launchAutofocusReleased = true }
        if launchAutofocusReleased { for node in views.values where node.props["autofocus"] == "true" { autofocusProcessed.insert(ObjectIdentifier(node)) } }
        guard let kept, let id = FocusTree(json)?.view(at: kept), let node = views[id], node.accessibilityVisible,
              !node.disabled, node.bounds.width > 0, node.bounds.height > 0 else { return }
        #if os(macOS)
        let target = keyView(of: node)
        if target.acceptsFirstResponder { _ = node.window?.makeFirstResponder(target) }
        #else
        let target: UIResponder = node.textArea ?? node.field ?? node
        _ = target.becomeFirstResponder()
        #endif
    }
}

#if os(macOS)
extension Presenter {
    /// AppKit's answers. A view and an element answer through their typed
    /// accessors; any other participant (a control's cell, AppKit's own
    /// parts) through the attribute protocol every AX client is served by.
    /// `enabled` is the attribute a client is sent: a view that is not a
    /// control has none, and its accessor's default `false` is not a state.
    struct AxFacts {
        var role: String?, subrole: String?, label: String?, title: String?, help: String?, value: Any?
        var enabled = true, focused = false, selected = false, element = false, expanded = false
        var frame: NSRect = .zero, identifier: String?, children: [Any] = []
        /// `aria-required`, `aria-invalid` and `aria-haspopup` as browsers serve them.
        var required = false, invalid: String?, popup: String?
        mutating func aria(_ a: (String) -> Any?) {
            invalid = a("AXInvalid").map { "\($0)" }
            popup = (a("AXHasPopup") as? Bool) == true ? (a("AXPopupValue") as? String ?? "true") : nil
        }
    }
    /// AppKit's navigation order, read untyped: it is declared as elements
    /// of the `NSAccessibilityElement` protocol, which the class of that name
    /// (a paragraph's links and words) does not formally adopt, and an
    /// unoptimized build traps on a typed read holding one.
    static func navigationOrder(_ o: NSObject) -> [Any]? {
        let read = NSSelectorFromString("accessibilityChildrenInNavigationOrder")
        return o.responds(to: read) ? o.perform(read)?.takeUnretainedValue() as? [Any] : nil
    }
    static func axFacts(_ obj: AnyObject) -> AxFacts? {
        if let v = obj as? NSView {
            var f = AxFacts(role: v.accessibilityRole()?.rawValue, subrole: v.accessibilitySubrole()?.rawValue, label: v.accessibilityLabel(), title: v.accessibilityTitle(),
                           help: v.accessibilityHelp(), value: v.accessibilityValue(), enabled: v.accessibilityAttributeValue(.enabled) as? Bool ?? true, focused: v.isAccessibilityFocused(),
                           selected: v.isAccessibilitySelected(), element: v.isAccessibilityElement(), expanded: v.isAccessibilityExpanded(), frame: v.accessibilityFrame(), identifier: v.accessibilityIdentifier(),
                           children: navigationOrder(v) ?? v.accessibilityChildren() ?? [], required: v.isAccessibilityRequired())
            f.aria { v.accessibilityAttributeValue(NSAccessibility.Attribute(rawValue: $0)) }
            return f
        }
        if let e = obj as? NSAccessibilityElement {
            return AxFacts(role: e.accessibilityRole()?.rawValue, subrole: e.accessibilitySubrole()?.rawValue, label: e.accessibilityLabel(), title: e.accessibilityTitle(),
                           help: e.accessibilityHelp(), value: e.accessibilityValue(), enabled: e.accessibilityAttributeValue(.enabled) as? Bool ?? true, focused: e.isAccessibilityFocused(),
                           selected: e.isAccessibilitySelected(), element: e.isAccessibilityElement(), expanded: e.isAccessibilityExpanded(), frame: e.accessibilityFrame(), identifier: e.accessibilityIdentifier(),
                           children: navigationOrder(e) ?? e.accessibilityChildren() ?? [])
        }
        guard let o = obj as? NSObject else { return nil }
        func a(_ name: String) -> Any? { o.accessibilityAttributeValue(NSAccessibility.Attribute(rawValue: name)) }
        // AXPosition is the top-left corner in global display points, y down from the primary screen's top.
        // A cell fills its control: the control's frame is the cell's.
        var frame = (obj as? NSCell)?.controlView?.accessibilityFrame() ?? .zero
        if frame.isEmpty, let p = (a("AXPosition") as? NSValue)?.pointValue, let s = (a("AXSize") as? NSValue)?.sizeValue {
            let top = NSScreen.screens.first?.frame.maxY ?? 0
            frame = NSRect(x: p.x, y: top - p.y - s.height, width: s.width, height: s.height)
        }
        // A cell is served its control's typed label, help and required
        // (AppKit's dispatcher prefers them); the cell's own attributes
        // answer "" or nothing (onboarding F16: every named pop-up,
        // checkbox, slider and date read unnamed here).
        let control = (obj as? NSCell)?.controlView
        let nonEmpty = { (s: String?) in s.flatMap { $0.isEmpty ? nil : $0 } }
        var f = AxFacts(role: a("AXRole") as? String, subrole: a("AXSubrole") as? String, label: nonEmpty(control?.accessibilityLabel()) ?? a("AXDescription") as? String, title: a("AXTitle") as? String,
                        help: nonEmpty(control?.accessibilityHelp()) ?? a("AXHelp") as? String, value: a("AXValue"), enabled: a("AXEnabled") as? Bool ?? true, focused: a("AXFocused") as? Bool ?? false,
                        selected: a("AXSelected") as? Bool ?? false, element: !o.accessibilityIsIgnored(), expanded: a("AXExpanded") as? Bool ?? false, frame: frame, identifier: a("AXIdentifier") as? String,
                        children: a("AXChildren") as? [Any] ?? [], required: control?.isAccessibilityRequired() == true || a("AXRequired") as? Bool == true)
        f.aria(a)
        return f
    }
}
#endif

#if EXACT_AGENT
extension Agent {
    /// Host facts and pending requests accompanying a normal tree read.
    func decorateTree(_ reply: [String: Any]) -> [String: Any] {
        var reply = reply
        reply["pending"] = pendingRequests()
        let focus = (stateSections()["focus"] as? [String: Any])?["logical"] as? Int
        #if os(iOS) || os(tvOS)
        // A header node the navigation bar leaves out (LLP 1116 D2).
        let unshown = presenter.navigation.unshownByBar()
        #endif
        reply["nodes"] = (reply["nodes"] as? [[String: Any]] ?? []).map { row in
            var row = row
            if let id = row["id"] as? Int, let node = presenter.views[UInt32(id)] {
                row["focused"] = focus == id
                if row["type"] as? String == "NativeView" {
                    let parts = Agent.packageParts(in: node)
                    let existing = row["parts"] as? [[String: Any]] ?? []
                    let ids = Set(existing.compactMap { $0["id"] as? String })
                    if !parts.isEmpty { row["parts"] = existing + parts.filter { !ids.contains($0["id"] as? String ?? "") } }
                }
                if node.props["popover"] != nil { row["open"] = presenter.menus.isOpen(node) }
                #if os(iOS) || os(tvOS)
                if node.video?.state()["pictureInPicture"] as? Bool == true { row["pictureInPicture"] = ["presentation": "system"] }
                if let why = unshown[node.id] { row["unshown"] = why }
                #endif
                #if os(iOS)
                if let search = presenter.navigation.searchChrome(node) { row["search"] = search }
                #endif
            }
            return row
        }
        return reply
    }
}
#endif

#if os(macOS)
/// What `Presenter.tellLanding` tells VoiceOver on the turn after a commit.
struct VoiceOverLanding {
    var scheduled = false
    /// A menu whose rows held the focus closed: the focus it left is told.
    var focusReturns = false
    /// The trigger of a popover that closed with the focus where it was, and
    /// that focus owner: VoiceOver goes to the trigger while it still is.
    var invoker: NodeView?
    weak var invokerFocus: NSView?
    /// The focus at the last landing: one changed since was told by AppKit.
    weak var toldFocus: NSView?
}
#endif

/// The views whose props carry `accessibilityDisabled`, in every presenter,
/// noted as their props change: while there are none, no view is
/// unavailable to assistive technology, and `ariaUnavailable` answers
/// without walking a row's ancestors, which a list's fills asked for each
/// view they set props on. A view stays noted after its presenter lets it
/// go (an exiting view, a popped route UIKit still shows, a parked row keep
/// their props) until its props drop the prop, or it is freed, or its
/// presenter resets and it is in no window. Main thread only.
enum AriaCarriers {
    private struct Carrier { weak var view: NodeView?; let presenter: ObjectIdentifier }
    nonisolated(unsafe) private static var carriers: [ObjectIdentifier: Carrier] = [:]
    nonisolated(unsafe) private static var asked = 0
    /// Whether a view may carry it. Freed carriers are let go every so
    /// often, so one that went with its prop does not keep every walk on.
    static var any: Bool {
        guard !carriers.isEmpty else { return false }
        asked &+= 1
        if asked & 255 == 0 { prune() }
        return !carriers.isEmpty
    }
    static var count: Int { carriers.count }
    static func prune() {
        if carriers.values.contains(where: { $0.view == nil }) { carriers = carriers.filter { $0.value.view != nil } }
    }
    static func note(_ view: NodeView, of presenter: Presenter) {
        if view.props["accessibilityDisabled"] != nil { carriers[ObjectIdentifier(view)] = Carrier(view: view, presenter: ObjectIdentifier(presenter)) }
        else if !carriers.isEmpty { carriers.removeValue(forKey: ObjectIdentifier(view)) }
    }
    /// A reset presenter's carriers that are freed or out of every window.
    static func forget(presenter: Presenter) {
        let reset = ObjectIdentifier(presenter)
        carriers = carriers.filter { $0.value.view != nil && ($0.value.presenter != reset || $0.value.view?.window != nil) }
    }
}
