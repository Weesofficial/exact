// A plain UIKit copy of Duo Lab's Images screen (apps/duo-lab), as a hand-built app builds it, which the scroll render
// bench's Images comparison reads beside the census a development probe took of it on a phone (LLP 1144 D7, "Checking
// the instrument"; ../README.md). This is the probe's last source, from 2026-11-28, edited after the phone's census.
// It is not a matched twin of today's Duo Lab: its captions and 32-point margins are its own. A tab bar of seven tabs
// with Images selected, a navigation controller with a large title and subtitle, and a compositional list of 300 rows
// in self-sizing cells, each a 190-point aspect-filled picture with 12-point corners over a caption. The four pictures
// are Duo Lab's own assets.
import UIKit

let places = ["North Shore", "Ochre Dunes", "Alpine Water", "Winter Ridge"]
let assets = ["north-shore", "ochre-dunes", "alpine-water", "winter-ridge"]
let words = ("fold hinge panel segment posture viewport inset band margin layout continuous folded " +
    "open book half closed cover inner display scale raster text cache reflow column pane " +
    "list detail sheet keyboard route push back tab scroll offset frame commit settle clock " +
    "web kernel runner host agent plan bake contract style length width height left right " +
    "top bottom row gap padding border radius shadow image caption feed note draft").split(separator: " ").map(String.init)

/// The copy's 300 rows, each picture in turn, under a caption of its number, place and a sentence of seeded words
let rows: [(picture: Int, caption: String)] = {
    var s: UInt32 = 466
    func next() -> Double { s = s &* 1664525 &+ 1013904223; return Double(s) / 4294967296 }
    func sentence(_ n: Int) -> String {
        let t = (0..<n).map { _ in words[Int(next() * Double(words.count))] }.joined(separator: " ")
        return t.prefix(1).uppercased() + t.dropFirst() + "."
    }
    return (0..<300).map { i in (i % 4, "\(i + 1). \(places[i % 4]) — \(sentence(5 + Int(next() * 5)))") }
}()

final class ImageCell: UICollectionViewCell {
    let picture = UIImageView(), caption = UILabel()
    override init(frame: CGRect) {
        super.init(frame: frame)
        picture.contentMode = .scaleAspectFill
        picture.clipsToBounds = true
        picture.layer.cornerRadius = 12
        picture.backgroundColor = .secondarySystemBackground
        caption.font = .systemFont(ofSize: 13)
        caption.textColor = .secondaryLabel
        caption.numberOfLines = 0
        for v in [picture, caption] { v.translatesAutoresizingMaskIntoConstraints = false; contentView.addSubview(v) }
        NSLayoutConstraint.activate([
            picture.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 12),
            picture.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            picture.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            picture.heightAnchor.constraint(equalToConstant: 190),
            caption.topAnchor.constraint(equalTo: picture.bottomAnchor, constant: 6),
            caption.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            caption.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            caption.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
        ])
    }
    required init?(coder: NSCoder) { fatalError() }
}

final class ImagesPage: UIViewController, UICollectionViewDataSource {
    let pictures = assets.map { UIImage(named: $0) }
    override func viewDidLoad() {
        super.viewDidLoad()
        title = "Images"
        navigationItem.largeTitleDisplayMode = .always
        navigationItem.subtitle = "\(rows.count) rows over four pictures; fold mid-scroll."
        view.backgroundColor = .systemBackground
        let layout = UICollectionViewCompositionalLayout { _, _ in
            let size = NSCollectionLayoutSize(widthDimension: .fractionalWidth(1), heightDimension: .estimated(236))
            let section = NSCollectionLayoutSection(group: .vertical(layoutSize: size, subitems: [NSCollectionLayoutItem(layoutSize: size)]))
            section.contentInsets = NSDirectionalEdgeInsets(top: 0, leading: 32, bottom: 0, trailing: 32)
            return section
        }
        let list = UICollectionView(frame: view.bounds, collectionViewLayout: layout)
        list.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        list.backgroundColor = .systemBackground
        list.register(ImageCell.self, forCellWithReuseIdentifier: "row")
        list.dataSource = self
        list.accessibilityIdentifier = "image-list"
        view.addSubview(list)
    }
    func collectionView(_ c: UICollectionView, numberOfItemsInSection s: Int) -> Int { rows.count }
    func collectionView(_ c: UICollectionView, cellForItemAt i: IndexPath) -> UICollectionViewCell {
        let cell = c.dequeueReusableCell(withReuseIdentifier: "row", for: i) as! ImageCell
        cell.picture.image = pictures[rows[i.item].picture]
        cell.picture.accessibilityLabel = rows[i.item].caption
        cell.caption.text = rows[i.item].caption
        return cell
    }
}

final class Scene: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions) {
        window = UIWindow(windowScene: scene as! UIWindowScene)
        let tabs = UITabBarController()
        let names = ["Fold", "Panes", "Images", "Reflow", "Combos", "Keyboard", "Arrange"]
        let symbols = ["book", "square.3.layers.3d", "photo", "doc", "square.3.layers.3d", "keyboard", "rectangle.split.2x1"]
        tabs.setViewControllers(zip(names, symbols).enumerated().map { i, tab in
            let page: UIViewController = i == 2 ? ImagesPage() : UIViewController()
            if i != 2 { page.title = tab.0; page.view.backgroundColor = .systemBackground }
            let nav = UINavigationController(rootViewController: page)
            nav.navigationBar.prefersLargeTitles = true
            nav.tabBarItem = UITabBarItem(title: tab.0, image: UIImage(systemName: tab.1), tag: i)
            return nav
        }, animated: false)
        tabs.selectedIndex = 2
        window?.rootViewController = tabs
        window?.makeKeyAndVisible()
    }
}

@main
final class App: UIResponder, UIApplicationDelegate {
    func application(_ a: UIApplication, configurationForConnecting s: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let c = UISceneConfiguration(name: nil, sessionRole: s.role); c.delegateClass = Scene.self; return c
    }
}
