// The drag-in capability on UIKit (LLP 1094.001 D4, the roster's `drag_in`):
// a drag from another app, or from this one, dropped on a node that declares
// `drop`. The core reaches it only through `DragInLink`.
//
// UIKit offers a drag only to the drop interactions on the views under it,
// and a route's, a sheet's or a popover's views are not under their
// presenter's root, though they are in its window. So each window has one
// interaction, which every presenter in it shares (`WindowDrops`), and each
// callback goes to the tracker of the presenter whose node is under the drag
// (`DropTarget`). A text field keeps UIKit's own text drop, which is deeper,
// so it takes the drags its text view takes (text, links, text files, and the
// text of a drag that also carries files); its `textDropDelegate` reports the
// drag's location to the tracker. While a field's own node declares `drop`,
// its text drop is taken off, so every drag over it reaches the node (D2).
#if os(iOS)
import ExactKit
import UIKit
import UniformTypeIdentifiers

public enum ExactDragIn {
    public static func install() { DragInLink.installed = DragInHost() }
}

final class DragInHost: DragInCapability {
    func target(_ presenter: Presenter) -> DragInTarget { DropTarget(presenter) }
}

/// A window's one drop interaction, while a presenter in it hears a drag's
/// events. Each callback goes to the tracker that follows its session, so a
/// callback for another drag reaches none.
final class WindowDrops: NSObject, UIDropInteractionDelegate {
    private static let windows = NSMapTable<UIWindow, WindowDrops>.weakToStrongObjects()
    private weak var window: UIWindow?
    private let trackers = NSHashTable<DropTarget>.weakObjects()
    private lazy var interaction = UIDropInteraction(delegate: self)

    static func of(_ window: UIWindow) -> WindowDrops {
        if let drops = windows.object(forKey: window) { return drops }
        let drops = WindowDrops()
        drops.window = window
        windows.setObject(drops, forKey: window)
        return drops
    }

    func join(_ tracker: DropTarget) {
        trackers.add(tracker)
        if let window, !window.interactions.contains(where: { $0 === interaction }) { window.addInteraction(interaction) }
    }

    func leave(_ tracker: DropTarget) {
        trackers.remove(tracker)
        if trackers.allObjects.isEmpty { window?.removeInteraction(interaction) }
    }

    func dropInteraction(_ interaction: UIDropInteraction, canHandle session: UIDropSession) -> Bool { !session.items.isEmpty }

    func dropInteraction(_ interaction: UIDropInteraction, sessionDidEnter session: UIDropSession) { _ = report(session) }

    func dropInteraction(_ interaction: UIDropInteraction, sessionDidUpdate session: UIDropSession) -> UIDropProposal {
        UIDropProposal(operation: report(session) ? .copy : .forbidden)
    }

    func dropInteraction(_ interaction: UIDropInteraction, sessionDidExit session: UIDropSession) {
        if idle === session { idle = nil }
        for tracker in followers(of: session) { tracker.exited(session, from: self) }
    }

    func dropInteraction(_ interaction: UIDropInteraction, sessionDidEnd session: UIDropSession) {
        if idle === session { idle = nil }
        for tracker in followers(of: session) { tracker.ended(session) }
    }

    /// The presenter under the drop is found again at its point, with no
    /// handler run first, and takes it; only then does a tracker the drag
    /// left let it go, so no leave runs before the drop's target is taken.
    func dropInteraction(_ interaction: UIDropInteraction, performDrop session: UIDropSession) {
        if idle === session { idle = nil }
        guard let window else { return }
        let point = session.location(in: window), under = tracker(at: point), departed = departing(session, to: under, at: point)
        if let under { under.perform(session, at: point) } else {
            // UIKit took the app's own drag where no presenter now is: it was not delivered (LLP 1094.000 D16)
            (session.localDragSession?.localContext as? OwnDrag)?.dropped(delivered: false)
        }
        departed()
    }

    /// The drag is over the window: the tracker of the presenter under it
    /// follows it, and one it left lets it go after its enters, as HTML
    /// sends the new target's enter before the old one's leave (HTML
    /// §6.11.5). Whether a node there takes it: none does while its
    /// tracker follows another drag.
    func report(_ session: UIDropSession) -> Bool {
        guard let window else { return false }
        let point = session.location(in: window), under = tracker(at: point), offer = DropTarget.Offer(session)
        // The answer and every record, of the presenter under the drag and of those it left, are taken before any
        // handler runs (LLP 1094.000 D16, D18)
        let takes = under.map { $0.canFollow(session) && $0.answer(at: point, offer) } ?? false
        let departed = departing(session, to: under, at: point)
        (idle, idlePoint, idleOffer) = (under == nil ? session : nil, point, offer)
        _ = under?.moved(session, at: point, from: self, offer: offer)
        departed()
        return takes
    }

    /// A drag reported over no presenter of the window, kept until it leaves
    /// or ends, with its point and what it offers: a pass or a scroll that
    /// brings a presenter's node under it hands it to that presenter (LLP
    /// 1094.000 D18).
    private weak var idle: UIDropSession?
    private var idlePoint = CGPoint.zero
    private var idleOffer = DropTarget.Offer()

    /// Whether a presenter of the window hears `dragover`.
    var hovers: Bool { trackers.allObjects.contains { $0.hovers } }

    /// A presenter of the window passed or scrolled: whichever tracker
    /// follows a drag looks again at the next frame, and a drag held still
    /// over no presenter is looked for at the next frame too.
    func moved() {
        for tracker in trackers.allObjects { tracker.wake() }
        guard idle != nil, idleLink == nil else { return }
        let target = IdleTarget { [weak self] in self?.refind() }
        let link = CADisplayLink(target: target, selector: #selector(IdleTarget.tick(_:)))
        link.add(to: .main, forMode: .common)
        idleLink = link
    }

    private var idleLink: CADisplayLink?

    /// The frame's look for a drag over no presenter: the one now under it
    /// follows it from this frame, with what its last report offered.
    private func refind() {
        idleLink?.invalidate()
        idleLink = nil
        guard let session = idle, let under = tracker(at: idlePoint), under.canFollow(session) else { return }
        idle = nil
        under.takeUp(session, at: idlePoint, offer: idleOffer, reporter: ObjectIdentifier(self))
    }

    /// A tracker's look found another presenter under its still drag, which
    /// can follow it: that one follows it from this frame, with the
    /// tracker's offer and reporter, and the tracker lets it go after the
    /// new presenter's enters.
    func lookHandOff(_ session: UIDropSession, from tracker: DropTarget, to next: DropTarget, at point: CGPoint) {
        next.takeUp(session, at: point, offer: tracker.offer, reporter: tracker.reporterID, departed: departing(session, to: next, at: point))
    }

    /// A field's own text drop reports the drag to `tracker`, which follows
    /// it alone, as a report through the window's interaction does.
    func field(_ session: UIDropSession, to tracker: DropTarget, at point: CGPoint, from field: AnyObject) {
        // A gap's look still owed for the drag is older than this report
        if idle === session { idle = nil }
        let departed = departing(session, to: tracker, at: point)
        _ = tracker.moved(session, at: point, from: field, offer: DropTarget.Offer(session))
        departed()
    }

    /// A field's own text drop took the drop at `point`, which UIKit sends
    /// the field under it, whichever presenter the last frame handed the
    /// drag to: the presenter under the point hears the release's enters,
    /// the trackers that followed the drag let it go, then the presenter's
    /// nodes hear their leaves, as one presenter's release sends them.
    func fieldDropped(_ session: UIDropSession, at point: CGPoint) {
        let under = tracker(at: point), departed = departing(session, to: under, at: point)
        if let under, under.canFollow(session) { under.untaken(session, at: point, departed: departed) } else { departed() }
    }

    /// The trackers but `tracker` that follow `session`, each with the
    /// records of the leaves it owes the drag taken now, at the drag's
    /// point, before any handler runs: the step returned lets them go.
    private func departing(_ session: UIDropSession, to tracker: DropTarget?, at point: CGPoint) -> () -> Void {
        let others = followers(of: session).filter { $0 !== tracker }.map { ($0, $0.leaving(at: point)) }
        return { for (other, records) in others { other.ended(session, records: records) } }
    }

    func tracker(at point: CGPoint) -> DropTarget? {
        window?.hitTest(point, with: nil).flatMap { hit in trackers.allObjects.first { $0.owns(hit) } }
    }

    /// The trackers that follow `session`: one, or two while a frame's look
    /// hands the drag from one to the other.
    func followers(of session: UIDropSession) -> [DropTarget] { trackers.allObjects.filter { $0.follows(session) } }
}

/// A presenter's drag tracker: the one drag it follows at a time, the nodes
/// under it, their events, and its drop.
final class DropTarget: NSObject, DragInTarget, UITextDropDelegate {
    private weak var presenter: Presenter?
    private(set) weak var drops: WindowDrops?
    private static let events: Set<String> = ["drop", "dragenter", "dragover", "dragleave"]
    /// The agent's drag, a session of its own.
    private static let agent = NSObject()

    /// The drag followed, and the interaction or field that last reported
    /// it: an exit from another, late after a handoff, lets nothing go.
    private var session: ObjectIdentifier?
    private var reporter: ObjectIdentifier?
    /// The platform's drag followed, which a look hands to another presenter
    /// of the window that comes under it.
    private weak var followedSession: UIDropSession?
    /// The followed drag when a node of the app began it (LLP 1094.000 D16):
    /// its source's `dragstart` goes before this tracker's first event of it,
    /// and its `dragend` after the leaves this tracker owes it.
    private var own: OwnDrag?
    /// The nodes the drag is over that hear `dragenter` or `dragleave`,
    /// innermost first, and its last window point. A node is kept by its id
    /// and incarnation, not its view, which the pool lends to other nodes.
    private var entered: [Node] = []
    private var last = CGPoint.zero
    /// Bumped by every report: an exit's clear is stale once the drag is
    /// reported again.
    private var turn = 0
    /// The nodes a drop still loading its items was over, each to its count
    /// of such drops. A newer drag's `dragenter` there is held (`held`) until
    /// those drops land, or until the newer drag drops, so a waiting drop's
    /// action cannot clear what the newer drag drew; the newer drag's leave
    /// cancels its held enter.
    private(set) var waiting: [Node: Int] = [:]
    private var held: Set<Node> = []
    /// Each field's own text drop while its node declares `drop`, taken off
    /// it and kept here: UIKit answers `textDropInteraction` only while the
    /// interaction is on the field.
    private let parked = NSMapTable<UIView, UIInteraction>.weakToStrongObjects()
    /// LLP 1094.000 D18: what each node in the chain last heard of the drag
    /// on this visit, its `dragover` line; the frame that looks again; what
    /// the drag offers, saved from the last report; whether a node here
    /// hears `dragover` (`sync`); and whether the drag's exit was reported,
    /// after which no look runs until it is reported again.
    private var heard: [Node: String] = [:]
    private var lookLink: CADisplayLink?
    private var lookTarget: LookTarget?
    private(set) var offer = Offer()
    private(set) var hovers = false
    private var exiting = false
    /// The paths, text and link of the agent's drag held over the window,
    /// which a `dragenter` of the same moves (LLP 1094.000 D18).
    private var agentPayload: [String]?

    /// A node as it is now: a view the pool lends to another node is another.
    struct Node: Hashable {
        let id: UInt32, incarnation: UInt64
        init(_ view: NodeView) { id = view.id; incarnation = view.incarnation }
    }

    /// What a drag offers, read from its items in UIKit's report of it, as
    /// a frame's look runs outside one: whether it carries what a node
    /// takes, and whether text a field's own text drop keeps.
    struct Offer {
        var carries = false, textual = false

        init(carries: Bool = false, textual: Bool = false) { (self.carries, self.textual) = (carries, textual) }

        init(_ session: UIDropSession) {
            let providers = session.items.map(\.itemProvider)
            carries = providers.contains { DropItems.kind(of: $0) != .none }
            textual = providers.contains(where: Self.textual)
        }

        /// Whether a field's own text drop takes `provider`: text and links,
        /// a text file's included, and not a file's URL, which a file offers
        /// (a file URL lists itself as `public.url` too).
        private static func textual(_ provider: NSItemProvider) -> Bool {
            let types = provider.registeredTypeIdentifiers.compactMap(UTType.init)
            return types.contains { $0.conforms(to: .text) }
                || types.contains { $0.conforms(to: .url) } && !types.contains { $0.conforms(to: .fileURL) }
        }
    }

    init(_ presenter: Presenter) {
        self.presenter = presenter
        super.init()
    }

    deinit { lookLink?.invalidate() }

    func reset() {
        lookEnded()
        entered = []
        waiting = [:]
        held = []
        session = nil
        reporter = nil
        unfollowOwn()
    }

    /// The window's interaction follows the drag while a node here hears its
    /// events; with none, the window and the fields stay as UIKit makes them.
    func sync() {
        guard let presenter else { return }
        let listens = presenter.views.values.contains { !$0.handlers.isDisjoint(with: Self.events) }
        hovers = listens && presenter.views.values.contains { $0.handlers.contains("dragover") }
        let window = listens ? presenter.viewport.window.map(WindowDrops.of) : nil
        if window !== drops {
            // A drag over the window it leaves ends here, as that window's end no longer reaches it
            if drops != nil { finish() }
            drops?.leave(self)
            drops = window
            window?.join(self)
        }
        guard listens else { return }
        // A pass may have moved what is under a drag held still, in this presenter or over it: the window's follower
        // looks again at the next frame, and a drag over no presenter may now be over this one (LLP 1094.000 D18)
        owe()
        drops?.moved()
        for view in presenter.views.values {
            for field in [view.field as (UIView & UITextDroppable)?, view.textArea].compactMap({ $0 }) {
                field.textDropDelegate = self
                if view.handlers.contains("drop"), let own = field.textDropInteraction {
                    field.removeInteraction(own)
                    parked.setObject(own, forKey: field)
                } else if !view.handlers.contains("drop"), let own = parked.object(forKey: field) {
                    field.addInteraction(own)
                    parked.removeObject(forKey: field)
                }
            }
        }
    }

    /// A scroll moved what may be under a drag held still: each of its
    /// frames looks again (LLP 1094.000 D18).
    func scrolled() {
        owe()
        drops?.moved()
    }

    /// Whether the view a drag is over is this presenter's.
    func owns(_ hit: UIView) -> Bool { presenter.map { $0.authoredNodes(from: hit).first?.presenter === $0 } ?? false }

    func follows(_ session: UIDropSession) -> Bool { self.session == ObjectIdentifier(session) }

    /// Whether this tracker would follow `session`: it follows no other drag.
    func canFollow(_ session: UIDropSession) -> Bool { self.session == nil || follows(session) }

    /// The zone's drop point is one where a drop reaches the zone itself:
    /// its middle, else the middle of the first of a 4 × 4 grid of its parts
    /// that a nested zone, a field or another view does not take; none when
    /// every part's middle is taken, though a strip narrower than a part
    /// may still take a drop.
    func dropPoints(of view: NodeView) -> [UIAccessibilityLocationDescriptor]? {
        guard let presenter, let node = presenter.authoredNodes(from: view).first(where: { $0.handlers.contains("drop") }) else { return nil }
        guard !node.inert, !node.formDisabled else { return [] }
        let box = node.bounds, parts = 4
        let points = [CGPoint(x: box.midX, y: box.midY)] + (0..<parts * parts).map { i in
            CGPoint(x: box.minX + box.width * (CGFloat(i % parts) + 0.5) / CGFloat(parts), y: box.minY + box.height * (CGFloat(i / parts) + 0.5) / CGFloat(parts))
        }
        guard let point = points.first(where: { reaches(node, at: node.convert($0, to: nil)) }) else { return [] }
        return [UIAccessibilityLocationDescriptor(name: node.accessibleName, point: point, in: node)]
    }

    /// Whether a drop at window point `point` reaches `node` and no field takes it first.
    private func reaches(_ node: NodeView, at point: CGPoint) -> Bool {
        let found = nodes(at: point)
        return found.target === node && (found.fieldOwner == nil || found.fieldOwner === node)
    }

    // MARK: Reports of the drag (the window's interaction, a field's text drop)

    /// `session` is at window point `point`, as `source` reports, offering
    /// `offer`: followed if no other drag is. Whether a node there takes
    /// what it carries.
    func moved(_ session: UIDropSession, at point: CGPoint, from source: AnyObject, offer: Offer) -> Bool {
        guard canFollow(session) else { return false }
        follow(session, offer: offer, reporter: ObjectIdentifier(source))
        // The answer and the records are taken before any handler runs, the source's `dragstart` among them
        let found = nodes(at: point), chain = Self.records(found.chain, at: point)
        let takes = found.target != nil && offer.carries
        followOwn(session)
        update(records: chain, at: point)
        // An enter a drop held, which landed while the drag's exit paused it, is heard now the report found its chain
        heardLanded(at: point, records: Dictionary(chain, uniquingKeysWith: { first, _ in first }))
        owe()
        return takes
    }

    /// A frame's look found `session`, which this tracker can follow, under
    /// it at `point`: followed from here with the offer and reporter of its
    /// last report, its enters and its `dragover`s heard at this frame,
    /// and `departed`, the leaves of the tracker it came from, between
    /// them, as a look of one presenter sends them.
    func takeUp(_ session: UIDropSession, at point: CGPoint, offer: Offer, reporter: ObjectIdentifier?, departed: () -> Void = {}) {
        follow(session, offer: offer, reporter: reporter)
        followOwn(session)
        hover(at: point, departed: departed)
    }

    private func follow(_ session: UIDropSession, offer: Offer, reporter: ObjectIdentifier?) {
        self.session = ObjectIdentifier(session)
        self.reporter = reporter
        followedSession = session
        self.offer = offer
        turn &+= 1
        exiting = false
    }

    /// Whether a node at `point` takes what a drag offering `offer` carries,
    /// asking nothing of the app.
    func answer(at point: CGPoint, _ offer: Offer) -> Bool { nodes(at: point).target != nil && offer.carries }

    /// The leave records this tracker owes the drag it follows, taken now at
    /// window point `point`.
    func leaving(at point: CGPoint) -> [Node: String] {
        Dictionary(entered.compactMap { node in view(node).map { (node, Self.line($0, point)) } }, uniquingKeysWith: { first, _ in first })
    }

    /// The window the drag is over asks for a look: something moved under it
    /// in another presenter there.
    func wake() { owe() }

    /// The interaction or field that last reported the drag, which a hand-off
    /// keeps.
    var reporterID: ObjectIdentifier? { reporter }

    /// The drag left `source`'s view: what is under its last point lets go on
    /// the next turn, unless it is reported first (it moved onto a field, or
    /// back). An exit from a source that no longer reports it is late.
    func exited(_ session: UIDropSession, from source: AnyObject) {
        guard self.session == ObjectIdentifier(session), reporter == ObjectIdentifier(source) else { return }
        turn &+= 1
        // Finding the drag again is no report of it: after an exit no look runs, unless the drag is reported again.
        // The visits go on until the chain lets go, so a node still under the drag hears no record twice.
        exiting = true
        lookLink?.invalidate()
        lookLink = nil
        let mine = turn
        DispatchQueue.main.async { [weak self] in
            guard let self, self.turn == mine else { return }
            self.finish()
        }
    }

    /// The drag ended without dropping here: every node it was over leaves,
    /// with its record as `records` took it.
    func ended(_ session: UIDropSession, records: [Node: String] = [:]) {
        guard follows(session) else { return }
        finish(records: records)
    }

    /// The drop of `session` at `point`, which this tracker follows, or takes
    /// up as the drop lands here.
    func perform(_ session: UIDropSession, at point: CGPoint) {
        // The app's own drag ends once its drop is delivered or fails
        let own = session.localDragSession?.localContext as? OwnDrag
        guard self.session == nil || self.session == ObjectIdentifier(session), let presenter else {
            own?.dropped(delivered: false)
            return
        }
        self.session = ObjectIdentifier(session)
        guard let release = release(at: point, first: { self.followOwn(session) }) else {
            own?.dropped(delivered: false)
            return
        }
        own?.loads()
        // Every item loads before the action runs (UIKit starts each load here)
        DropItems.read(session.items.map(\.itemProvider), log: { [weak presenter] in presenter?.session?.log($0) }) { [weak self] files, text, url, folder in
            var delivered = false
            defer { own?.landed(delivered: delivered) }
            own?.starting()
            guard let self else { return }
            // A node gone, lent to another, disabled, no longer hearing `drop`, or removed by a staged batch while its items loaded takes nothing
            let session = presenter.session, live = self.takes(release.target)
            // The copies become the session's only as they are delivered
            if live, let session, !files.isEmpty { PastedImages.held(folder, by: session) } else { try? FileManager.default.removeItem(at: folder) }
            let docs = live ? files.compactMap { session?.mintDocument($0) } : []
            delivered = live && self.deliver(docs, text, url, to: release.target, line: release.line)
            if !delivered { self.leave(release.leaves) }
            self.lands(release.over)
        }
    }

    /// The followed drag is the app's own: its source's `dragstart` goes
    /// before this tracker's first event of it (`hear`), and what this tracker
    /// owes it when it ends is the leaves of what it is over, sent then.
    private func followOwn(_ session: UIDropSession) {
        guard let own = session.localDragSession?.localContext as? OwnDrag else { return }
        guard self.own !== own else { return }
        unfollowOwn()
        self.own = own
        let key = ObjectIdentifier(session)
        own.owes({ [weak self] in if self?.session == key { self?.finish() } }, by: self)
    }

    private func unfollowOwn() {
        own?.owes(nil, by: self)
        own = nil
    }

    // MARK: A field's own text drop

    func textDroppableView(_ textDroppableView: UIView & UITextDroppable, dropSessionDidEnter session: UIDropSession) {
        fieldMoved(session, textDroppableView)
    }

    func textDroppableView(_ textDroppableView: UIView & UITextDroppable, dropSessionDidUpdate session: UIDropSession) {
        fieldMoved(session, textDroppableView)
    }

    private func fieldMoved(_ session: UIDropSession, _ field: UIView) {
        if let drops { drops.field(session, to: self, at: location(session), from: field) } else {
            _ = moved(session, at: location(session), from: field, offer: Offer(session))
        }
    }

    // A field's callbacks go to the window's followers of the drag, which a look may have handed it to

    func textDroppableView(_ textDroppableView: UIView & UITextDroppable, dropSessionDidExit session: UIDropSession) {
        for tracker in drops?.followers(of: session) ?? [self] { tracker.exited(session, from: textDroppableView) }
    }

    func textDroppableView(_ textDroppableView: UIView & UITextDroppable, dropSessionDidEnd session: UIDropSession) {
        for tracker in drops?.followers(of: session) ?? [self] { tracker.ended(session) }
    }

    /// A drop the field takes is a leave at the nodes under it, its held
    /// enters heard first, found at the release's point (`fieldDropped`).
    func textDroppableView(_ textDroppableView: UIView & UITextDroppable, willPerformDrop drop: UITextDropRequest) {
        let dropped = drop.dropSession
        if let drops { drops.fieldDropped(dropped, at: location(dropped)) } else if follows(dropped) { untaken(at: location(dropped)) }
    }

    /// A field's own text drop took `session`'s drop at `point`, over this
    /// presenter: the release here, as `untaken` sends it, with `departed`,
    /// the leaves of the trackers it came from, after its enters.
    func untaken(_ session: UIDropSession, at point: CGPoint, departed: () -> Void) {
        follow(session, offer: offer, reporter: reporter)
        followOwn(session)
        untaken(at: point, departed: departed)
    }

    /// A release nothing here takes (a field's own, or the agent's refused):
    /// no look from here on, the chain at its own point, the enters drops
    /// held, each record taken before any handler runs, then every node's
    /// leave (LLP 1094.000 D18, LLP 1094.001 D2).
    private func untaken(at point: CGPoint, departed: () -> Void = {}) {
        lookEnded()
        exiting = true
        let chain = Self.records(nodes(at: point).chain, at: point)
        let records = Dictionary(chain, uniquingKeysWith: { first, _ in first })
        update(records: chain, at: point)
        heardHeld(at: point, records: records)
        departed()
        finish(records: records)
    }

    private func location(_ session: UIDropSession) -> CGPoint {
        guard let window = presenter?.viewport.window else { return .zero }
        return session.location(in: window)
    }

    // MARK: The agent's drag (`tap <target> drop|dragenter|dragleave`, D6)

    func agentDrag(_ req: [String: Any], over view: NodeView) -> [String: Any] {
        let agent = ObjectIdentifier(Self.agent)
        guard session == nil || session == agent else { return ["error": "a drag from another app is over the window; let it end first"] }
        if req["dragleave"] != nil {
            if session == agent { finish() }
            return ["tapped": Int(view.id), "dragleave": true, "delivery": "presenter"]
        }
        // The same paths, text and link move the held drag; another payload ends it first (LLP 1094.000 D18)
        let payloadKind = req["drop"] != nil ? "drop" : "dragenter"
        let payload = (req[payloadKind] as? [String] ?? []) + [req["text"] as? String ?? "", req["url"] as? String ?? ""]
        if session == agent, agentPayload != payload { finish() }
        guard let window = view.window else { return ["error": "view \(view.id) is not on screen"] }
        let at = (req["at"] as? [Double]).flatMap { $0.count == 2 ? CGPoint(x: $0[0], y: $0[1]) : nil }
        let point = view.convert(at ?? CGPoint(x: view.bounds.midX, y: view.bounds.midY), to: nil)
        let kind = req["drop"] != nil ? "drop" : "dragenter"
        let paths = req[kind] as? [String] ?? [], text = req["text"] as? String ?? "", url = req["url"] as? String ?? ""
        guard !paths.isEmpty || !text.isEmpty || !url.isEmpty else { return ["malformed": true, "error": "\(kind): expected the dropped paths, --text or --url"] }
        // A file a person drags is one that exists, and not a folder (D4)
        for path in paths {
            var folder: ObjCBool = false
            guard FileManager.default.fileExists(atPath: path, isDirectory: &folder), !folder.boolValue else { return ["error": "\(kind): \(path) is not a file; iOS drops files, not folders"] }
        }
        // The point must reach the view aimed at, not one over it
        guard let hit = window.hitTest(point, with: nil), presenter?.authoredNodes(from: hit).contains(where: { $0 === view }) == true else {
            return ["error": "view \(view.id) is covered at that point: a drag there reaches what is over it"]
        }
        let found = nodes(at: point)
        session = agent
        agentPayload = payload
        turn &+= 1
        exiting = false
        if kind == "dragenter" {
            update(found.chain, at: point)
            // The step runs one hover frame of its own, so the next step reads what its `dragover`s did (LLP 1094.000 D18)
            offer = Offer(carries: true, textual: !text.isEmpty || !url.isEmpty)
            look()
            return ["tapped": Int(view.id), "dragenter": paths.count, "delivery": "presenter"]
        }
        // UIKit's field takes a drag's text and links itself, files or not, which the agent's drop does not
        let byField = (!text.isEmpty || !url.isEmpty) && found.fieldOwner.map { $0 !== found.target } == true
        // A drop that reaches its target is resolved, its records taken, before any handler runs (`release`)
        guard found.target != nil, !byField else {
            untaken(at: point)
            if byField { return ["error": "drop: the field under the point inserts the drag's text and links itself (LLP 1094.001 D2, D4), which the agent's drop does not: drop on the node's own box, or declare `drop` on the field"] }
            return ["error": "view \(view.id) takes no drop: nothing under it declares `drop`"]
        }
        guard let release = release(at: point) else { return ["error": "view \(view.id) takes no drop: nothing under it declares `drop`"] }
        defer { lands(release.over) }
        // As a person's drop: a target its enter made inert, disabled or deaf to `drop` takes nothing
        guard takes(release.target) else {
            leave(release.leaves)
            return ["error": "drop: refused: view \(release.target.id) no longer takes a drop once its `dragenter` ran"]
        }
        let docs = paths.compactMap { presenter?.session?.mintDocument(URL(fileURLWithPath: $0)) }
        guard deliver(docs, text, url, to: release.target, line: release.line) else {
            leave(release.leaves)
            return ["error": "drop: refused: no file could be opened, and it carried no text or link"]
        }
        return ["tapped": Int(release.target.id), "drop": paths.count, "delivery": "presenter"]
    }

    // MARK: The tracker

    /// The presenter's nodes under a window point, up the authored tree: the
    /// chain that hears `dragenter`, `dragover` or `dragleave`, innermost first; the
    /// innermost enabled node with `drop`; and the node whose editable text
    /// field the point is over, when that field is at or below the target.
    private func nodes(at point: CGPoint) -> (chain: [NodeView], target: NodeView?, fieldOwner: NodeView?) {
        guard let presenter, let hit = presenter.viewport.window?.hitTest(point, with: nil) else { return ([], nil, nil) }
        var chain: [NodeView] = [], target: NodeView?, fieldOwner: NodeView?
        for node in presenter.authoredNodes(from: hit) where node.presenter === presenter {
            if target == nil, fieldOwner == nil, Self.editable(node).map({ hit.isDescendant(of: $0) }) == true { fieldOwner = node }
            guard !node.inert, !node.formDisabled else { continue }
            if node.handlers.contains("dragenter") || node.handlers.contains("dragover") || node.handlers.contains("dragleave") { chain.append(node) }
            if target == nil, node.handlers.contains("drop") { target = node }
        }
        return (chain, target, fieldOwner)
    }

    /// A node's text field while it can take text.
    private static func editable(_ node: NodeView) -> UIView? {
        if let area = node.textArea, area.isEditable { return area }
        if let field = node.field, field.isEnabled { return field }
        return nil
    }

    /// The drag is over `next` at `point`: each node it came over hears
    /// `dragenter`, unless a waiting drop holds it, and each it left
    /// `dragleave`. Every record is taken before any is heard, since a
    /// handler may change what a view shows, and each node is checked to be
    /// the same one before it hears its own.
    private func update(_ next: [NodeView], at point: CGPoint) { update(records: Self.records(next, at: point), at: point) }

    /// `update` with the nodes and their records as they were taken, before
    /// a handler (the source's `dragstart`) could lend a view to another node.
    private func update(records next: [(Node, String)], at point: CGPoint, leaving taken: [Node: String] = [:]) {
        let before = entered, now = next.map(\.0)
        entered = now
        last = point
        // A node's visit begins as it joins the chain and ends as it leaves it (LLP 1094.000 D18)
        for node in before where !now.contains(node) { heard[node] = nil }
        for node in now where !before.contains(node) { heard[node] = nil }
        let enters = next.filter { node, _ in view(node)?.handlers.contains("dragenter") == true && !before.contains(node) }
        let leaves = before.filter { !now.contains($0) && held.remove($0) == nil }.compactMap { node in
            view(node).flatMap { $0.handlers.contains("dragleave") ? (node, taken[node] ?? Self.line($0, point)) : nil }
        }
        for (node, line) in enters {
            if waiting[node] != nil { held.insert(node) } else { hear(node, 55, line) }
        }
        // A node that hears `dragover` alone, where a waiting drop is, holds its point as an enter would be held
        for node in now where !before.contains(node) && waiting[node] != nil && view(node).map({ !$0.handlers.contains("dragenter") && $0.handlers.contains("dragover") }) == true {
            held.insert(node)
        }
        for (node, line) in leaves { hear(node, 56, line) }
    }

    /// The drag ends here without a drop: every node it was over leaves,
    /// with its record as a release took it (`records`).
    private func finish(records: [Node: String] = [:]) {
        turn &+= 1
        lookEnded()
        if !entered.isEmpty { update(records: [], at: last, leaving: records) }
        session = nil
        reporter = nil
        followedSession = nil
        exiting = false
        agentPayload = nil
        unfollowOwn()
    }

    /// A drop at `point`: the nodes under it and its target, resolved
    /// together, with the records as it dropped (the point in each box),
    /// taken before any handler runs. Its held enters are heard first. With
    /// no target, the nodes it was over leave now; with one, they are kept
    /// for a delivery that fails, and hold a newer drag's enters until
    /// `lands`.
    /// `first` runs once the records are taken and before any is heard.
    private func release(at point: CGPoint, first: () -> Void = {}) -> (target: Node, line: String, over: [Node], leaves: [(Node, String)])? {
        // The release sends no waiting `dragover`, and no pass its handlers make asks for a look (LLP 1094.000 D18)
        lookEnded()
        exiting = true
        let found = nodes(at: point), chain = Self.records(found.chain, at: point)
        let target = found.target.map { (Node($0), Self.line($0, point)) }
        let leaves = found.chain.filter { $0.handlers.contains("dragleave") }.map { (Node($0), Self.line($0, point)) }
        first()
        update(records: chain, at: point)
        heardHeld(at: point, records: Dictionary(chain, uniquingKeysWith: { first, _ in first }))
        guard let target else {
            finish(records: Dictionary(chain, uniquingKeysWith: { first, _ in first }))
            return nil
        }
        let over = entered
        turn &+= 1
        entered = []
        session = nil
        reporter = nil
        followedSession = nil
        exiting = false
        agentPayload = nil
        unfollowOwn()
        waits(over)
        return (target.0, target.1, over, leaves.filter { over.contains($0.0) })
    }

    /// The next display frame's look is owed (LLP 1094.000 D18): the drag was
    /// reported, or a pass or a scroll may have moved what is under it.
    /// Nothing asks while no drag is followed, after its exit, or while no
    /// node here hears `dragover`.
    private func owe() {
        guard lookLink == nil, session != nil, !exiting, hovers || drops?.hovers == true else { return }
        let target = LookTarget { [weak self] in self?.look() }
        let link = CADisplayLink(target: target, selector: #selector(LookTarget.tick(_:)))
        link.add(to: .main, forMode: .common)
        (lookLink, lookTarget) = (link, target)
    }

    /// Runs the look a display link was scheduled for, as its frame does; false when none is owed.
    func frameForTesting() -> Bool {
        guard let link = lookLink, let lookTarget else { return false }
        lookTarget.tick(link)
        return true
    }

    /// The frame's look (LLP 1094.000 D18): the drag found again at its last
    /// point, then each node in the chain that hears `dragover` and holds no
    /// enter hears its line there and the host's answer for it, `copy` when
    /// a drop there reaches that node, when they differ from the last it
    /// heard on this visit. Every record is taken before any handler runs,
    /// and each node is checked again before it hears its own.
    func look() {
        lookLink?.invalidate()
        lookLink = nil
        guard session != nil, !exiting else { return }
        // Another presenter of the window now under the still drag takes it up at this frame, unless it follows another
        // drag; then this one's chain there is empty
        if let drops, let followed = followedSession, let under = drops.tracker(at: last), under !== self, under.canFollow(followed) {
            return drops.lookHandOff(followed, from: self, to: under, at: last)
        }
        hover(at: last)
    }

    /// The look at `point`; `departed` runs after its enters and leaves.
    private func hover(at point: CGPoint, departed: () -> Void = {}) {
        // Every record of the frame, its enters', its leaves' and its `dragover`s', is taken from one hit before any
        // handler runs, the source's `dragstart` among them; a handler's change is a later frame's
        let found = nodes(at: point), crossings = Self.records(found.chain, at: point)
        // A field's own text drop keeps a drag of text or a link unless the field's node takes the drop (LLP 1094.001 D4)
        let kept = offer.textual && found.fieldOwner.map { $0 !== found.target } == true
        let target = offer.carries && !kept ? found.target.map(Node.init) : nil
        let records = found.chain.filter { $0.handlers.contains("dragover") }
            .map { (Node($0), Self.line($0, point) + "\n" + (target == Node($0) ? "copy" : "none")) }
        update(records: crossings, at: point)
        departed()
        // Send none of the frame's `dragover`s once an enter's handler led to the drag's exit (a field's, say)
        let hears = { [unowned self] (node: Node, view: NodeView) in
            !exiting && entered.contains(node) && !held.contains(node) && !view.inert && !view.formDisabled && view.handlers.contains("dragover")
        }
        for (node, line) in records where heard[node] != line {
            if hear(node, 71, line, still: { hears(node, $0) }) { heard[node] = line }
        }
    }

    /// No look is owed: the drag left, dropped or ended here.
    private func lookEnded() {
        lookLink?.invalidate()
        lookLink = nil
        heard = [:]
    }

    /// A drop over `nodes` waits for its items.
    func waits(_ nodes: [Node]) {
        for node in nodes { waiting[node, default: 0] += 1 }
    }

    /// A drop over `nodes` landed: a newer drag's enter held at one of them
    /// is heard once no other waiting drop holds it.
    func lands(_ landed: [Node]) {
        for node in landed {
            guard let count = waiting[node] else { continue }
            waiting[node] = count > 1 ? count - 1 : nil
        }
        // The newer drag's chain is found again at its latest point first, as it may have moved off a node meanwhile;
        // after its exit the next report finds it (`moved`)
        guard session != nil, !exiting else { return }
        let chain = Self.records(nodes(at: last).chain, at: last)
        update(records: chain, at: last)
        heardLanded(at: last, records: Dictionary(chain, uniquingKeysWith: { first, _ in first }))
    }

    /// Each enter no drop holds any more is heard, in the chain's order, with
    /// its record as taken with the rest.
    private func heardLanded(at point: CGPoint, records: [Node: String]) {
        for node in entered where waiting[node] == nil && held.remove(node) != nil { release(node, at: point, record: records[node]) }
    }

    /// The drop's own held enters, each with its record as the release took it.
    private func heardHeld(at point: CGPoint, records: [Node: String] = [:]) {
        for node in entered where held.remove(node) != nil { release(node, at: point, record: records[node]) }
    }

    /// A held enter is heard, unless the node is gone or has since stopped
    /// hearing it (the waiting drop's action disabled it or made it inert):
    /// then the drag is over it no longer, with no leave for an enter it
    /// never heard. A node that hears `dragover` alone has no enter, and its
    /// hold ends here too; either way the next frame looks again.
    private func release(_ node: Node, at point: CGPoint, record: String? = nil) {
        guard let view = view(node), !view.inert, !view.formDisabled,
              view.handlers.contains("dragenter") || view.handlers.contains("dragover") else { return entered.removeAll { $0 == node } }
        if view.handlers.contains("dragenter") { hear(node, 55, record ?? Self.line(view, point)) }
        if session != nil { owe() }
    }

    /// Each node still the one it was hears its `dragleave` record.
    private func leave(_ records: [(Node, String)]) {
        for (node, line) in records { hear(node, 56, line) }
    }

    /// The drop's record (LLP 1094.001 D1): its point line, then
    /// `[files, text, url]` as JSON. False, and nothing heard, when it
    /// carried nothing that arrived, its node is gone or another's, or a
    /// staged batch removed it.
    private func deliver(_ files: [String], _ text: String, _ url: String, to node: Node, line: String) -> Bool {
        guard !files.isEmpty || !text.isEmpty || !url.isEmpty, takes(node),
              let data = try? JSONSerialization.data(withJSONObject: [files, text, url]) else { return false }
        return hear(node, 38, line + "\n" + String(decoding: data, as: UTF8.self))
    }

    /// Node `node` hears an event of `kind`, if its view is still the one it
    /// was: the app's own drag's source heard its `dragstart` first (LLP
    /// 1094.000 D16).
    @discardableResult private func hear(_ node: Node, _ kind: UInt32, _ line: String, still: (NodeView) -> Bool = { _ in true }) -> Bool {
        guard view(node).map(still) == true else { return false }
        own?.starting()
        // The start's handler may have lent the view to another node, or made it stop hearing
        return view(node).map(still) == true && presenter?.clipboard(node.id, kind, line) == true
    }

    /// Whether `node` takes a drop now: the same node, enabled, not inert,
    /// hearing `drop`, and not removed by a staged batch.
    private func takes(_ node: Node) -> Bool {
        guard let view = view(node), view.handlers.contains("drop"), !view.inert, !view.formDisabled else { return false }
        return presenter?.session?.admits(node.id) != false
    }

    /// The view of `node`, while the pool has not lent it to another.
    private func view(_ node: Node) -> NodeView? { presenter?.views[node.id].flatMap { Node($0) == node ? $0 : nil } }

    /// Each node and its record at window point `point`.
    private static func records(_ nodes: [NodeView], at point: CGPoint) -> [(Node, String)] {
        nodes.map { (Node($0), line($0, point)) }
    }

    /// A `DragEvent`'s point line at a window point: from the node's content
    /// box, then from the viewport (LLP 1094.000 D18), with no modifier
    /// keys, which a drop session does not report.
    static func line(_ node: NodeView, _ point: CGPoint) -> String {
        let at = node.convert(point, from: nil), box = node.contentBox(), client = node.presenter?.client(point) ?? point
        return "\(Double(at.x - box.minX)),\(Double(at.y - box.minY)),\(Double(client.x)),\(Double(client.y))"
    }
}
/// A display link's target, which keeps no window's interaction alive, and
/// fires once.
private final class IdleTarget: NSObject {
    let fire: () -> Void
    init(_ fire: @escaping () -> Void) { self.fire = fire }
    @objc func tick(_ link: CADisplayLink) {
        link.invalidate()
        fire()
    }
}

/// A display link's target, which keeps no tracker alive, and fires once:
/// the link ends at its first frame, so one whose tracker went ends too.
private final class LookTarget: NSObject {
    let fire: () -> Void
    init(_ fire: @escaping () -> Void) { self.fire = fire }
    @objc func tick(_ link: CADisplayLink) {
        link.invalidate()
        fire()
    }
}
#endif
