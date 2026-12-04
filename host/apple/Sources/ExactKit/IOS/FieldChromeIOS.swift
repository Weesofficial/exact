// @ref LLP 1104 D4–D5: real UIKit measurements, shared by the two text engines.
#if os(iOS) || os(tvOS)
import UIKit
import CExact
import CoreText

final class FieldChromeCache: @unchecked Sendable {
    struct Traits: Hashable {
        let category: String
        let legibility: Int
        let scale: CGFloat
        let appearance: Int
        let contrast: Int
        init(_ traits: UITraitCollection) {
            category = traits.preferredContentSizeCategory.rawValue
            legibility = traits.legibilityWeight.rawValue
            scale = max(1, traits.displayScale)
            appearance = traits.userInterfaceStyle.rawValue
            contrast = traits.accessibilityContrast.rawValue
        }
    }
    struct Key: Hashable {
        let kind: UInt8
        let family: UInt16
        let name: String
        let size: CGFloat
        let weight: UInt16
        let italic: Bool
        let traits: Traits
    }
    private let lock = NSLock()
    private var entries: [Key: ExactFieldChrome] = [:]
    private var traits = UITraitCollection.current
    private(set) var body = UIFont.preferredFont(forTextStyle: .body)
    private(set) var barItem = barItemFont(UITraitCollection.current)
    private(set) var presentedProvisional = 0
    private(set) var misses = 0
    #if !os(tvOS)
    /// Reused by the first in-content native search field so cold launch constructs `UISearchTextField` once.
    private var spareSearchChrome: SearchChrome?
    func takeSpareSearchChrome() -> SearchChrome? {
        precondition(Thread.isMainThread)
        let chrome = spareSearchChrome
        spareSearchChrome = nil
        return chrome
    }
    #endif
    // UITextField exposes text/editing rects, but no public bezel radius or
    // stroke API. This UITextView extension uses a 5pt radius and 0.5pt
    // separator stroke, checked beside a roundedRect field in the fixture.
    static let textareaRadius: CGFloat = 5
    static let textareaStroke: CGFloat = 0.5
    /// The request's bit for a field in a grouped list's row (LLP 1116.005
    /// D2): borderless in its cell, which is the field, as a hand-built
    /// settings form's `UITextField` is; the kind is in the low two bits.
    static let cell: UInt8 = 4

    /// The body and bar item fonts at the traits `configure` last took, read from any thread
    var fonts: (body: UIFont, barItem: UIFont) {
        lock.lock(); defer { lock.unlock() }
        return (body, barItem)
    }

    @discardableResult
    func configure(_ next: UITraitCollection) -> Bool {
        precondition(Thread.isMainThread)
        let font = UIFont.preferredFont(forTextStyle: .body, compatibleWith: next)
        let bar = Self.barItemFont(next)
        lock.lock(); defer { lock.unlock() }
        let changed = Traits(traits) != Traits(next) || body != font || barItem != bar
        traits = next; body = font; barItem = bar
        return changed
    }

    /// A plain bar item title's font at `traits` (LLP 1141.004 D3), which a readout the bar hosts takes for
    /// what it leaves unsaid. UIKit publishes none: the bar appearance's title attributes name the body style
    /// at regular weight, but iOS 27 draws the title in the system font at medium weight, at the body style's
    /// size held between the default text size's, 17 points, and the extra-extra-large's, 21
    /// (`BarItemFontIOSTests` compares the two as drawn). Read at regular legibility: Exact applies Bold Text.
    static func barItemFont(_ traits: UITraitCollection) -> UIFont {
        let asked = traits.preferredContentSizeCategory == .unspecified ? .large : traits.preferredContentSizeCategory
        let size = min(max(asked, .large), .extraExtraLarge)
        let held = traits.modifyingTraits {
            $0.legibilityWeight = .regular
            $0.preferredContentSizeCategory = size
        }
        return .systemFont(ofSize: UIFont.preferredFont(forTextStyle: .body, compatibleWith: held).pointSize, weight: .medium)
    }
    func key(_ request: ExactFieldChromeRequest, font: UIFont) -> Key {
        lock.lock(); defer { lock.unlock() }
        return Key(kind: request.kind, family: request.family_id, name: font.fontName,
                   size: font.pointSize, weight: request.weight, italic: request.italic != 0,
                   traits: Traits(traits))
    }
    private func store(_ chrome: ExactFieldChrome, for key: Key) {
        lock.lock(); entries[key] = chrome; lock.unlock()
    }
    /// Nothing is measured before a field asks, so a launch whose first
    /// screen has none measures none. A miss is measured on main before it
    /// is answered: the first layout with a field of a new kind, font or
    /// traits is already exact. Only when the traits change between the key
    /// and the measurement is the answer provisional, and the host lays out
    /// again under the new key.
    func answer(_ request: ExactFieldChromeRequest, font: UIFont) -> ExactFieldChrome {
        let k = key(request, font: font)
        lock.lock()
        if let exact = entries[k] { lock.unlock(); return exact }
        misses += 1
        lock.unlock()
        return Owner.shared.callMain {
            let now = key(request, font: font)
            var chrome = measure(now, font: font)
            store(chrome, for: now)
            chrome.provisional = now == k ? 0 : 1
            return chrome
        }
    }
    func measure(_ key: Key, font: UIFont) -> ExactFieldChrome {
        HostPhases.shared.count(.nativeControlMeasurements)
        precondition(Thread.isMainThread)
        lock.lock(); let current = traits; lock.unlock()
        var result = ExactFieldChrome()
        let kind = key.kind & 3
        current.performAsCurrent {
            if kind == 3 {
                #if os(tvOS)
                // The read-only tvOS text view keeps today's zero-inset
                // presentation, with no iOS textarea bezel or editor chrome.
                result = ExactFieldChrome()
                #else
                let view = TextArea(frame: CGRect(x: 0, y: 0, width: 320, height: 100))
                view.font = font
                view.configureNativeChrome(true, cell: key.kind & Self.cell != 0)
                let inset = view.textContainerInset
                result = ExactFieldChrome(top: Float(inset.top), right: Float(inset.right), bottom: Float(inset.bottom), left: Float(inset.left), minimum_height: 0, provisional: 0)
                #endif
                return
            }
            #if os(tvOS)
            let field = UITextField(frame: .zero)
            #else
            // A search field is `UISearchTextField`'s shape (LLP 1115): its
            // text clears the magnifier, and the clear button's room is kept
            // whether or not it shows, so editing never moves the text.
            let field: UITextField
            var reusableSearch: SearchChrome?
            if kind == 2 {
                let search = SearchChrome(frame: .zero)
                reusableSearch = search
                field = search
            } else {
                field = UITextField(frame: .zero)
                field.borderStyle = key.kind & Self.cell != 0 ? .none : .roundedRect
            }
            #endif
            field.font = font
            field.isSecureTextEntry = kind == 1
            if kind == 2 { field.keyboardType = .webSearch }
            field.text = "Hg"
            let fitted = field.sizeThatFits(CGSize(width: 320, height: CGFloat.greatestFiniteMagnitude))
            let height = max(font.lineHeight, fitted.height)
            field.bounds = CGRect(x: 0, y: 0, width: 320, height: height)
            let rect = field.textRect(forBounds: field.bounds)
            #if !os(tvOS)
            if let search = reusableSearch, spareSearchChrome == nil {
                search.text = nil
                search.font = nil
                search.keyboardType = .default
                search.bounds = .zero
                spareSearchChrome = search
            }
            #endif
            result = ExactFieldChrome(top: Float(max(0, rect.minY)), right: Float(max(0, 320 - rect.maxX)),
                bottom: Float(max(0, height - rect.maxY)), left: Float(max(0, rect.minX)),
                minimum_height: Float(height), provisional: 0)
        }
        return result
    }
    func presented(_ provisional: Bool) {
        precondition(Thread.isMainThread)
        if provisional { presentedProvisional += 1 }
    }
}

extension TextEngine {
    package static func inlineBarPointSize(_ traits: UITraitCollection) -> CGFloat {
        FieldChromeCache.barItemFont(traits).pointSize
    }

    func registerControlFont(_ font: UIFont, family: UInt16) {
        platformControlID = family; platformControlFont = font
        platformControlName = font.familyName.data(using: .utf8)! as NSData
        clearFonts()
    }
    func controlFont(size: CGFloat, weight: Int, family: Int, italic: Bool) -> UIFont? {
        guard family == platformControlID.map(Int.init), let base = platformControlFont else { return nil }
        if size == base.pointSize, weight == Self.controlWeight(base), italic == base.fontDescriptor.symbolicTraits.contains(.traitItalic) { return base }
        let key = TextEngine.FontKey(family: family, size: size, weight: weight, italic: italic, control: true)
        if let font = fonts[key] { return font }
        let font = TextEngine.cssWeight(weight, size: size) { stop in
            var traits: [UIFontDescriptor.TraitKey: Any] = [.weight: TextEngine.namedWeight(stop).rawValue]
            if italic { traits[.symbolic] = base.fontDescriptor.symbolicTraits.subtracting(.traitBold).union(.traitItalic).rawValue }
            let descriptor = base.fontDescriptor.addingAttributes([.traits: traits])
            return UIFont(descriptor: descriptor, size: size)
        }
        return cacheFont(font, for: key)
    }
    package static func controlWeight(_ font: UIFont) -> Int {
        if let weight = TextEngine.cssWeight(of: font) { return weight }
        if let os2 = CTFontCopyTable(font as CTFont, CTFontTableTag(kCTFontTableOS2), []) as Data?, os2.count >= 68 {
            let weight = Int(os2[os2.startIndex + 4]) << 8 | Int(os2[os2.startIndex + 5])
            if (1...1000).contains(weight) { return weight }
        }
        let traits = font.fontDescriptor.object(forKey: .traits) as? [UIFontDescriptor.TraitKey: Any]
        let weight = traits?[.weight] as? CGFloat ?? 0
        return weight >= UIFont.Weight.bold.rawValue ? 700 : weight >= UIFont.Weight.semibold.rawValue ? 600 : 400
    }
    static let controlText: ExactControlTextFn = { ctx, kind, family in
        guard let ctx else { return ExactControlFont() }
        let engine = Unmanaged<TextEngine>.fromOpaque(ctx).takeUnretainedValue()
        guard let cache = engine.fieldChrome else { return ExactControlFont() }
        // The body and bar item fonts are the cache's; a button's is read from UIKit's button, on main
        let fonts = cache.fonts
        let font = kind == 0 ? fonts.body : kind == 5 ? fonts.barItem
            : Owner.shared.callMain { engine.buttonMeasurements?.font(kind) ?? fonts.body }
        if kind == 0 || engine.platformControlID == nil { engine.registerControlFont(font, family: family) }
        let weight = UInt16(controlWeight(font)), italic = font.fontDescriptor.symbolicTraits.contains(.traitItalic)
        // The painter's, before main reads what this job made (`Owner.postMain`)
        if kind == 0 { Owner.shared.postMain { engine.painter?.registerControlFont(font, family: family) } }
        return ExactControlFont(family: engine.platformControlName.bytes.assumingMemoryBound(to: UInt8.self), family_len: engine.platformControlName.length,
                                size: Float(font.pointSize), weight: weight, italic: italic ? 1 : 0)
    }
    static let fieldChromeMeasure: ExactFieldChromeFn = { ctx, request in
        guard let ctx, let request = request?.pointee else { return ExactFieldChrome() }
        let engine = Unmanaged<TextEngine>.fromOpaque(ctx).takeUnretainedValue()
        let font = engine.font(size: CGFloat(request.size), weight: Int(request.weight), family: Int(request.family_id), italic: request.italic != 0)
        return engine.fieldChrome?.answer(request, font: font) ?? ExactFieldChrome()
    }
}
#endif
