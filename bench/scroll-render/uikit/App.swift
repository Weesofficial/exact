// The scroll render bench's UIKit twin (LLP 1144 D7): the platform's own cost of the Exact app's screens
// (../app.contract), built as a hand-built app would build them. A plain scroll is a `UIScrollView` of views, a
// virtualized list a `UICollectionView` list whose cells are reused, a grouped list an inset-grouped one; a material
// is a `UIVisualEffectView`. Each launch shows the case `run.mjs` passes in `SCROLL_RENDER_CASE` (JSON), with the rows
// the Exact app's data module builds (../app.ts), from the same fixture and pictures.
import UIKit

// MARK: - The case and its rows

struct Ink: Decodable { let space: String; let components: [Double]; var headroom: Double? }
struct Spec: Decodable {
    let name: String
    let screen: String
    let space: String?
    let ink: String?
    let container: String?
    let variant: String?
    let inks: [Ink]
    let replaceAt: [Double]
}
struct FixtureRow: Decodable { let id: String; let kind: String; let parts: [String] }
struct Fixture: Decodable { let rows: [FixtureRow] }
struct Picture: Decodable { let file: String; let space: String; let size: String }
struct Pictures: Decodable { let pictures: [Picture] }

struct Row {
    let index: Int
    let kind: String
    var parts: [String] = []
    var label = ""
    var picture = ""
}

func load<T: Decodable>(_ type: T.Type, _ name: String) -> T {
    let url = Bundle.main.url(forResource: name, withExtension: nil)!
    return try! JSONDecoder().decode(T.self, from: Data(contentsOf: url))
}

let fixture = load(Fixture.self, "rows.json")
let pictures = load(Pictures.self, "pictures/pictures.json")

func pictureFile(_ space: String, _ size: String, _ n: Int) -> String {
    let count = pictures.pictures.filter { $0.space == space && $0.size == size }.count
    return "\(space)-\(size)-\(n % count).\(space == "gainmap" ? "heic" : "png")"
}

/// Each picture, loaded once and shared by every row that shows its file, as an app's image cache does
@MainActor var loadedPictures: [String: UIImage] = [:]
@MainActor func loadPicture(_ file: String) -> UIImage? {
    if let image = loadedPictures[file] { return image }
    let image = UIImage(contentsOfFile: Bundle.main.path(forResource: "pictures/\(file)", ofType: nil)!)
    loadedPictures[file] = image
    return image
}

/// The shadow `text-shadow: 0 1px 2px rgba(0, 0, 0, 0.4)` draws, as an attribute of the text
let textShadow: NSShadow = {
    let shadow = NSShadow()
    shadow.shadowOffset = CGSize(width: 0, height: 1); shadow.shadowBlurRadius = 2
    shadow.shadowColor = UIColor(white: 0, alpha: 0.4)
    return shadow
}()

/// Each screen's rows, as the Exact app's data module builds them (`rows` in ../app.ts)
func buildRows(for spec: Spec) -> [Row] {
    let text = fixture.rows.enumerated().map { Row(index: $0.offset, kind: $0.element.kind, parts: $0.element.parts, label: $0.element.parts.joined()) }
    let space = spec.space ?? "srgb"
    func each(_ n: Int, _ kinds: [String], _ make: (Int, String, inout Row) -> Void) -> [Row] {
        (0..<n).map { i in var row = Row(index: i, kind: kinds[i % kinds.count]); make(i, row.kind, &row); return row }
    }
    switch spec.screen {
    case "text": return text
    case "pictures": return each(48, ["small", "large", "cover"]) { i, kind, row in
        row.picture = pictureFile(space, kind == "large" ? "large" : "small", i / 3); row.label = "Picture \(i): \(space) \(kind)" }
    case "colours": return each(60, ["solid", "linear", "conic"]) { i, kind, row in row.label = "Colour \(i): \(kind)" }
    case "effects": return each(60, ["box-shadow", "card", "hairline", "material", "group"]) { i, kind, row in row.label = "Effect \(i): \(kind)" }
    case "mixed": return each(96, ["text", "picture"]) { i, kind, row in
        if kind == "text" { row.parts = text[i].parts; row.label = text[i].label }
        else { row.picture = pictureFile("srgb", i % 4 == 1 ? "large" : "small", i); row.label = "Picture \(i): srgb" } }
    case "changing": return each(96, ["changing"]) { i, _, row in row.label = "Row \(i)" }
    case "calibration-base", "calibration": return Array(text.prefix(20))
    default: return []
    }
}

func color(_ ink: Ink) -> UIColor {
    let names: [String: CFString] = ["sRGB": CGColorSpace.sRGB, "displayP3": CGColorSpace.displayP3, "extendedLinearSRGB": CGColorSpace.extendedLinearSRGB]
    let space = CGColorSpace(name: names[ink.space] ?? CGColorSpace.sRGB)!
    var cg = CGColor(colorSpace: space, components: (ink.components + [1]).map { CGFloat($0) })!
    // A colour above SDR white is tagged with the headroom Exact gives it (cases.mjs `inks`; LLP 1100)
    if let headroom = ink.headroom, headroom > 1, #available(iOS 26.0, *) {
        cg = CGColor(headroom: Float(headroom), colorSpace: space, red: cg.components![0], green: cg.components![1], blue: cg.components![2], alpha: 1) ?? cg
    }
    return UIColor(cgColor: cg)
}

// MARK: - Rows' views

final class RowView: UIView {
    private var built: (kind: String, picture: String)?
    let spec: Spec
    let inks: [UIColor]
    private let label = UILabel()
    private let image = UIImageView()
    private var swatch: UIView?
    /// The picture's size, set again when a reused cell's row is of another kind
    private lazy var imageSize = (image.widthAnchor.constraint(equalToConstant: 0), image.heightAnchor.constraint(equalToConstant: 0))

    init(spec: Spec, inks: [UIColor]) {
        self.spec = spec; self.inks = inks
        super.init(frame: .zero)
    }
    required init?(coder: NSCoder) { fatalError() }

    func ink(_ i: Int) -> UIColor { spec.ink == "runs" ? inks[i % inks.count] : inks[0] }

    override func layoutSubviews() {
        super.layoutSubviews()
        // A masked row's gradient covers its label, which shows nothing outside its mask
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        label.layer.mask?.frame = label.bounds
        CATransaction.commit()
    }

    /// The row's views for `row`: built once for its kind, then only what changes is set again
    func show(_ row: Row, version: Int = 0) {
        if built?.kind != row.kind { rebuild(row) }
        let picture = spec.screen == "pictures" || (spec.screen == "mixed" && row.kind == "picture")
        switch picture ? "pictures" : spec.screen {
        case "pictures":
            setPicture(row.picture); label.text = row.label
        case "changing":
            setPicture("srgb-small-\((row.index + version) % 4).png"); label.text = "\(row.label), version \(version)"
        case "colours", "effects":
            label.text = row.label
            swatch?.accessibilityLabel = "swatch-\(row.index)"
        default:
            label.attributedText = runs(row)
        }
    }

    private func setPicture(_ file: String) {
        guard built?.picture != file else { return }
        built?.picture = file
        image.image = loadPicture(file)
        image.accessibilityLabel = file
    }

    private func runs(_ row: Row) -> NSAttributedString {
        let out = NSMutableAttributedString()
        let body = UIFont.preferredFont(forTextStyle: .body)
        for (i, part) in row.parts.enumerated() {
            var font = body
            // A clamped or masked row is plain runs, as Exact's clamped and masked branches are
            if row.kind == "weights", spec.variant == nil {
                font = [UIFont.systemFont(ofSize: body.pointSize, weight: .bold), UIFont.systemFont(ofSize: 15), UIFont.systemFont(ofSize: 20, weight: .semibold)][i]
            }
            if row.kind == "tabular", spec.variant == nil { font = UIFont.monospacedDigitSystemFont(ofSize: body.pointSize, weight: .regular) }
            var attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: ink(i)]
            if row.kind == "shadow", spec.variant == nil { attributes[.shadow] = textShadow }
            out.append(NSAttributedString(string: part, attributes: attributes))
        }
        return out
    }

    private func rebuild(_ row: Row) {
        subviews.forEach { $0.removeFromSuperview() }
        layer.sublayers?.forEach { if !($0.delegate is UIView) { $0.removeFromSuperlayer() } }
        built = (row.kind, "")
        swatch = nil
        label.numberOfLines = 0
        label.layer.mask = nil
        image.isAccessibilityElement = true
        image.contentMode = .scaleToFill
        image.layer.cornerRadius = 0
        image.clipsToBounds = false
        switch (spec.screen, row.kind) {
        case ("pictures", _), ("mixed", "picture"), ("changing", _):
            let size: CGSize = row.kind == "large" ? CGSize(width: 160, height: 107) : row.kind == "cover" ? CGSize(width: 96, height: 96) : CGSize(width: 80, height: 53)
            if row.kind == "cover" { image.contentMode = .scaleAspectFill; image.layer.cornerRadius = 16; image.clipsToBounds = true }
            let stack = UIStackView(arrangedSubviews: [image, label])
            stack.spacing = 12; stack.alignment = .center
            imageSize.0.constant = size.width; imageSize.1.constant = size.height
            NSLayoutConstraint.activate([imageSize.0, imageSize.1])
            pin(stack, UIEdgeInsets(top: 8, left: 16, bottom: 8, right: 16))
        case ("colours", _):
            let fill: UIView
            if row.kind == "solid" {
                fill = UIView()
                fill.backgroundColor = inks[0]
                fill.isAccessibilityElement = true; fill.accessibilityTraits = .image
                swatch = fill
            } else { fill = GradientView(kind: row.kind, inks: inks) }
            fill.heightAnchor.constraint(equalToConstant: 64).isActive = true
            let stack = UIStackView(arrangedSubviews: [label, fill])
            stack.axis = .vertical; stack.spacing = 6
            pin(stack, UIEdgeInsets(top: 8, left: 16, bottom: 8, right: 16))
        case ("effects", _):
            pin(effect(row.kind), UIEdgeInsets(top: 8, left: 16, bottom: 8, right: 16))
        default:
            if spec.variant == "clamped" { label.numberOfLines = 2 }
            if spec.variant == "masked" {
                let mask = CAGradientLayer()
                mask.colors = [UIColor.black.cgColor, UIColor.black.cgColor, UIColor.clear.cgColor]
                mask.locations = [0, 0.6, 1]
                mask.startPoint = CGPoint(x: 0, y: 0.5); mask.endPoint = CGPoint(x: 1, y: 0.5)
                label.layer.mask = mask
            }
            pin(label, UIEdgeInsets(top: 10, left: 16, bottom: 10, right: 16))
        }
    }

    /// A box shadow, a rounded card with a shadow, a hairline border, a material over colour, or a group's opacity
    private func effect(_ kind: String) -> UIView {
        let box = Inset()
        switch kind {
        case "box-shadow", "card":
            box.backgroundColor = .white
            box.layer.shadowColor = UIColor.black.cgColor
            box.layer.shadowOpacity = kind == "card" ? 0.25 : 0.3
            box.layer.shadowRadius = kind == "card" ? 6 : 4
            box.layer.shadowOffset = CGSize(width: 0, height: kind == "card" ? 4 : 2)
            box.layer.cornerRadius = kind == "card" ? 14 : 0
            box.inner(label, 16)
        case "hairline":
            box.layer.borderWidth = 0.5
            box.layer.borderColor = UIColor(red: 0x8e / 255, green: 0x8e / 255, blue: 0x93 / 255, alpha: 1).cgColor
            // Inside the border and its padding, as CSS lays out a border box; a layer's border takes no room of its own
            box.inner(label, 16.5)
        case "material":
            box.backgroundColor = inks[0]
            let blur = UIVisualEffectView(effect: UIBlurEffect(style: .light))
            blur.contentView.addSubview(label)
            label.translatesAutoresizingMaskIntoConstraints = false
            NSLayoutConstraint.activate([label.leadingAnchor.constraint(equalTo: blur.contentView.leadingAnchor, constant: 8),
                label.trailingAnchor.constraint(equalTo: blur.contentView.trailingAnchor, constant: -8),
                label.topAnchor.constraint(equalTo: blur.contentView.topAnchor, constant: 8),
                label.bottomAnchor.constraint(equalTo: blur.contentView.bottomAnchor, constant: -8)])
            box.inner(blur, 8)
        default:
            // The group is the row itself, padding included, as Exact's is; its label keeps its own width, as a flex
            // item's does
            box.alpha = 0.6
            let square = UIView()
            square.backgroundColor = inks[1 % inks.count]
            for v in [square, label] { v.translatesAutoresizingMaskIntoConstraints = false; box.addSubview(v) }
            NSLayoutConstraint.activate([square.widthAnchor.constraint(equalToConstant: 40), square.heightAnchor.constraint(equalToConstant: 40),
                square.leadingAnchor.constraint(equalTo: box.leadingAnchor, constant: 8),
                square.topAnchor.constraint(equalTo: box.topAnchor, constant: 8), square.bottomAnchor.constraint(equalTo: box.bottomAnchor, constant: -8),
                label.leadingAnchor.constraint(equalTo: square.trailingAnchor, constant: 8),
                label.trailingAnchor.constraint(lessThanOrEqualTo: box.trailingAnchor, constant: -8),
                label.centerYAnchor.constraint(equalTo: square.centerYAnchor)])
        }
        return box
    }

    private func pin(_ child: UIView, _ insets: UIEdgeInsets) {
        child.translatesAutoresizingMaskIntoConstraints = false
        addSubview(child)
        NSLayoutConstraint.activate([child.leadingAnchor.constraint(equalTo: leadingAnchor, constant: insets.left),
            child.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -insets.right),
            child.topAnchor.constraint(equalTo: topAnchor, constant: insets.top),
            child.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -insets.bottom)])
    }
}

/// A view holding one child at an inset; its shadow, where it has one, follows its bounds by a path, as a hand-built
/// app's does
final class Inset: UIView {
    func inner(_ child: UIView, _ inset: CGFloat) {
        child.translatesAutoresizingMaskIntoConstraints = false
        addSubview(child)
        NSLayoutConstraint.activate([child.leadingAnchor.constraint(equalTo: leadingAnchor, constant: inset),
            child.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -inset),
            child.topAnchor.constraint(equalTo: topAnchor, constant: inset), child.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -inset)])
    }
    override func layoutSubviews() {
        super.layoutSubviews()
        if layer.shadowOpacity > 0 { layer.shadowPath = UIBezierPath(roundedRect: bounds, cornerRadius: layer.cornerRadius).cgPath }
    }
}

/// A linear or conic gradient through the case's inks
final class GradientView: UIView {
    override class var layerClass: AnyClass { CAGradientLayer.self }
    init(kind: String, inks: [UIColor]) {
        super.init(frame: .zero)
        let g = layer as! CAGradientLayer
        if kind == "conic" {
            g.type = .conic
            g.colors = [inks[0].cgColor, inks[1 % inks.count].cgColor, inks[2 % inks.count].cgColor, inks[0].cgColor]
            g.startPoint = CGPoint(x: 0.5, y: 0.5); g.endPoint = CGPoint(x: 0.5, y: 0)
        } else {
            g.colors = [inks[0].cgColor, inks[1 % inks.count].cgColor]
            g.startPoint = CGPoint(x: 0, y: 0.5); g.endPoint = CGPoint(x: 1, y: 0.5)
        }
    }
    required init?(coder: NSCoder) { fatalError() }
}

// MARK: - The screen

final class ScreenController: UIViewController, UIScrollViewDelegate, UICollectionViewDataSource, UICollectionViewDelegate {
    let spec: Spec
    let rows: [Row]
    let inks: [UIColor]
    private var rowViews: [RowView] = []
    private var collection: UICollectionView?
    private let replacements = UILabel()
    private var lastTop: CGFloat = 0, travelled: CGFloat = 0, version = 0

    init(spec: Spec) {
        self.spec = spec
        rows = buildRows(for: spec)
        inks = spec.inks.map(color)
        super.init(nibName: nil, bundle: nil)
    }
    required init?(coder: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemBackground
        let column = UIStackView()
        column.axis = .vertical
        column.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(column)
        // Within the safe area's sides, as Exact's root is (an iPhone Duo's sensor housing takes one), and the full height,
        // where the scroller's insets place the rows. An inset-grouped list spans the window, as Exact's does, and its
        // layout keeps its sections within the safe area.
        let grouped = spec.container == "grouped", safe = view.safeAreaLayoutGuide
        NSLayoutConstraint.activate([column.leadingAnchor.constraint(equalTo: grouped ? view.leadingAnchor : safe.leadingAnchor),
            column.trailingAnchor.constraint(equalTo: grouped ? view.trailingAnchor : safe.trailingAnchor),
            column.topAnchor.constraint(equalTo: view.topAnchor), column.bottomAnchor.constraint(equalTo: view.bottomAnchor)])
        if spec.screen == "changing" {
            replacements.font = .monospacedDigitSystemFont(ofSize: UIFont.preferredFont(forTextStyle: .body).pointSize, weight: .regular)
            replacements.text = "Replacements: 0"
            column.addArrangedSubview(padded(replacements, 16))
        }
        if spec.screen == "controls" {
            // The colour capture's controls, two by two: inside sRGB, outside it, SDR white and twice its luminance
            let grid = UIStackView()
            grid.axis = .vertical; grid.spacing = 16; grid.alignment = .leading
            let colors: [(String, UIColor)] = [("srgb-red", .init(red: 1, green: 0, blue: 0, alpha: 1)), ("p3-red", .init(displayP3Red: 1, green: 0, blue: 0, alpha: 1)),
                ("sdr-white", .white), ("hdr-white", color(Ink(space: "extendedLinearSRGB", components: [2, 2, 2], headroom: 2)))]
            for (i, (name, c)) in colors.enumerated() {
                if i % 2 == 0 { let line = UIStackView(); line.spacing = 16; grid.addArrangedSubview(line) }
                let patch = UIView()
                patch.backgroundColor = c
                patch.isAccessibilityElement = true; patch.accessibilityLabel = name; patch.accessibilityTraits = .image
                patch.widthAnchor.constraint(equalToConstant: 100).isActive = true; patch.heightAnchor.constraint(equalToConstant: 100).isActive = true
                (grid.arrangedSubviews.last as? UIStackView)?.addArrangedSubview(patch)
            }
            column.addArrangedSubview(padded(grid, 16))
        }
        switch spec.container ?? "scroll" {
        case "list", "grouped":
            var config = UICollectionLayoutListConfiguration(appearance: spec.container == "grouped" ? .insetGrouped : .plain)
            config.showsSeparators = spec.container == "grouped"
            let list = UICollectionView(frame: .zero, collectionViewLayout: UICollectionViewCompositionalLayout.list(using: config))
            // One reuse identifier per kind of row, so a reused cell keeps the views its kind built
            for kind in Set(rows.map(\.kind)) { list.register(Cell.self, forCellWithReuseIdentifier: kind) }
            list.dataSource = self; list.delegate = self
            list.accessibilityIdentifier = "rows"
            column.addArrangedSubview(list)
            collection = list
        default:
            let scroll = UIScrollView()
            scroll.delegate = self
            scroll.accessibilityIdentifier = "rows"
            let stack = UIStackView()
            stack.axis = .vertical
            stack.translatesAutoresizingMaskIntoConstraints = false
            scroll.addSubview(stack)
            NSLayoutConstraint.activate([stack.leadingAnchor.constraint(equalTo: scroll.contentLayoutGuide.leadingAnchor),
                stack.trailingAnchor.constraint(equalTo: scroll.contentLayoutGuide.trailingAnchor), stack.topAnchor.constraint(equalTo: scroll.contentLayoutGuide.topAnchor),
                stack.bottomAnchor.constraint(equalTo: scroll.contentLayoutGuide.bottomAnchor), stack.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor)])
            for row in rows {
                let v = RowView(spec: spec, inks: inks)
                v.show(row)
                stack.addArrangedSubview(v)
                rowViews.append(v)
            }
            column.addArrangedSubview(scroll)
        }
        if spec.screen == "calibration" {
            // One layer of known bounds and one picture of known size and format (96 by 96 sRGB pixels), over the rows
            let box = UIView(frame: CGRect(x: 16, y: 16, width: 100, height: 50))
            box.backgroundColor = UIColor(red: 0x34 / 255, green: 0xc7 / 255, blue: 0x59 / 255, alpha: 1)
            let picture = UIImageView(image: UIImage(contentsOfFile: Bundle.main.path(forResource: "pictures/calibration.png", ofType: nil)!))
            picture.frame = CGRect(x: 132, y: 16, width: 32, height: 32)
            picture.isAccessibilityElement = true; picture.accessibilityLabel = "calibration.png"
            view.addSubview(box); view.addSubview(picture)
        }
        if spec.screen == "mixed" {
            // A material over the rows as they scroll under it
            let material = UIVisualEffectView(effect: UIBlurEffect(style: .light))
            material.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(material)
            NSLayoutConstraint.activate([material.leadingAnchor.constraint(equalTo: column.leadingAnchor), material.trailingAnchor.constraint(equalTo: column.trailingAnchor),
                material.topAnchor.constraint(equalTo: view.topAnchor), material.heightAnchor.constraint(equalToConstant: 64)])
        }
    }

    private func padded(_ child: UIView, _ inset: CGFloat) -> UIView {
        let box = Inset()
        box.inner(child, inset)
        return box
    }

    // The changing screen's travel: one replacement at each of the case's distances, every row's text and picture, at
    // most one a scroll, as Exact's makes them, so each is made however fast the screen moves
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        guard spec.screen == "changing" else { return }
        travelled += abs(scrollView.contentOffset.y - lastTop)
        lastTop = scrollView.contentOffset.y
        guard version < spec.replaceAt.count, CGFloat(spec.replaceAt[version]) <= travelled else { return }
        version += 1
        replacements.text = "Replacements: \(version)"
        for (v, row) in zip(rowViews, rows) { v.show(row, version: version) }
        for case let cell as Cell in collection?.visibleCells ?? [] { if let i = cell.index { cell.row?.show(rows[i], version: version) } }
    }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int) -> Int { rows.count }
    func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(withReuseIdentifier: rows[indexPath.item].kind, for: indexPath) as! Cell
        cell.show(rows[indexPath.item], spec: spec, inks: inks, version: version, index: indexPath.item)
        return cell
    }

    final class Cell: UICollectionViewListCell {
        private(set) var row: RowView?
        private(set) var index: Int?
        func show(_ r: Row, spec: Spec, inks: [UIColor], version: Int, index: Int) {
            if row == nil {
                let v = RowView(spec: spec, inks: inks)
                v.translatesAutoresizingMaskIntoConstraints = false
                contentView.addSubview(v)
                // In an inset-grouped list, within the cell's side margins and 15 pt from its top and bottom, where a
                // standard cell, a `UIHostingConfiguration` cell and SwiftUI's `List` put a row's content (the margins
                // guide's own top and bottom differ by device: none on an iPhone Duo, 8 pt on an iPhone 17 Pro); edge
                // to edge in a plain one, whose rows draw no list chrome
                let grouped = spec.container == "grouped", room: CGFloat = grouped ? 15 : 0
                let sides: (leading: NSLayoutXAxisAnchor, trailing: NSLayoutXAxisAnchor) = grouped
                    ? (contentView.layoutMarginsGuide.leadingAnchor, contentView.layoutMarginsGuide.trailingAnchor)
                    : (contentView.leadingAnchor, contentView.trailingAnchor)
                NSLayoutConstraint.activate([v.leadingAnchor.constraint(equalTo: sides.leading), v.trailingAnchor.constraint(equalTo: sides.trailing),
                    v.topAnchor.constraint(equalTo: contentView.topAnchor, constant: room), v.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -room)])
                row = v
            }
            self.index = index
            row?.show(r, version: version)
        }
    }
}

// MARK: - The app

final class SceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        guard let scene = scene as? UIWindowScene else { return }
        let window = UIWindow(windowScene: scene)
        let json = ProcessInfo.processInfo.environment["SCROLL_RENDER_CASE"] ?? #"{"name":"none","screen":"none","inks":[],"replaceAt":[]}"#
        let spec = try! JSONDecoder().decode(Spec.self, from: Data(json.utf8))
        window.rootViewController = ScreenController(spec: spec)
        window.makeKeyAndVisible()
        self.window = window
    }
}

@main
final class AppDelegate: UIResponder, UIApplicationDelegate {
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let config = UISceneConfiguration(name: "Default", sessionRole: session.role)
        config.delegateClass = SceneDelegate.self
        return config
    }
}
