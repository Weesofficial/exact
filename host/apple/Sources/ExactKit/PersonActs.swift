// The person's acts (LLP 1123 D6). A session keeps one budget of geometry corrections from its
// boot, which only an input the host identifies as the person's renews. The host opens one act
// where only a person can begin it; each dispatch the act makes carries the act's mark
// (`Runtime.actMark`), those it queues or a staged apply holds included, and the act ends once
// they have landed, with one `actEnd` that renews the budget. An act whose dispatch the input
// gate refuses ends with no renewal. Only the dispatches the act's source makes are marked: a
// batch being applied, a scripted press and the router's own doors are not.
import Foundation

/// A person's act in one session, from its source's scope until its dispatches have landed.
package final class PersonAct {
    /// Its source's own handling is running.
    fileprivate var scoped = true
    /// Its dispatches queued or held, not yet landed or dropped.
    fileprivate var pending = 0
    /// The input gate refused one of them (`ExactSession.admits`): it ends with no renewal.
    fileprivate(set) var refused = false
    fileprivate var ended = false
}

extension ExactSession {
    /// Run `work`, a source's handling of the person's input, as their act: each dispatch it makes
    /// carries the act's mark, and the act ends once they have landed. Inside an act already
    /// current, `work` is part of that one.
    @discardableResult package func personAct<T>(_ work: () -> T) -> T {
        if currentAct != nil { return work() }
        let act = PersonAct()
        var result: T?
        within(act) { result = work() }
        close(act)
        return result!
    }

    /// The act current now, which a dispatch queued now is part of: it is counted until the
    /// queued work runs (`resumeAct`) or is dropped (`releaseAct`).
    package func carryAct() -> PersonAct? {
        currentAct?.pending += 1
        return currentAct
    }

    /// Run queued `work` as part of `act`, which `carryAct` counted; nil runs it with no act.
    package func resumeAct(_ act: PersonAct?, _ work: () -> Void) {
        guard let act else { return work() }
        within(act, work)
        releaseAct(act)
    }

    /// Queued work `carryAct` counted for `act` is done or dropped.
    package func releaseAct(_ act: PersonAct?) {
        guard let act else { return }
        act.pending -= 1
        endIfLanded(act)
    }

    /// The input gate refused the current act's dispatch: the act renews nothing.
    func refuseAct() { currentAct?.refused = true }

    /// A native change the person makes, which the host observes where it starts (LLP 1123 D6): a rotation or a
    /// resize of the scene, a sheet's detent the person picks, a hinge. Its act ends once the owner sample it brings
    /// has been told, an unchanged one included (`OwnersIOS.awaitSample`), never at a later idle turn.
    package func nativeChange(_ change: (PersonAct?) -> Void) {
        personAct { change(carryAct()) }
    }

    /// Work `carryAct` counted for `act` is dropped with its source's lease (a reset): the act renews nothing.
    package func cancelAct(_ act: PersonAct?) {
        act?.refused = true
        releaseAct(act)
    }

    /// A batch the current act's dispatch made, counted until it lands or is dropped
    /// (`ExactSession.order`): `landed` and `dropped`, each releasing the act after it runs.
    func actLanding(_ landed: (() -> Void)?, _ dropped: (() -> Void)?) -> (landed: (() -> Void)?, dropped: (() -> Void)?) {
        guard marksAct, let act = currentAct else { return (landed, dropped) }
        act.pending += 1
        return ({ [weak self] in landed?(); self?.releaseAct(act) }, { [weak self] in dropped?(); self?.releaseAct(act) })
    }

    /// Whether the dispatch being made is the current act's: its source is making it, not a batch
    /// being applied (a hatch's call it runs) or a script's act (`NavigationMarks.acting`).
    var marksAct: Bool {
        currentAct != nil && !presenter.applying && !NavigationMarks.shared.actingForProgram
    }

    func within(_ act: PersonAct, _ work: () -> Void) {
        let outer = currentAct
        currentAct = act
        defer { currentAct = outer }
        work()
    }

    /// Its source's scope has ended: the act ends now if nothing it dispatched is still pending.
    func close(_ act: PersonAct) {
        act.scoped = false
        endIfLanded(act)
    }

    private func endIfLanded(_ act: PersonAct) {
        guard !act.scoped, act.pending == 0, !act.ended else { return }
        act.ended = true
        guard !act.refused else {
            #if DEBUG
            log("host: act: the input gate refused a dispatch of the person's act, which renews nothing")
            #endif
            return
        }
        guard state != .destroyed, booted else { return }
        apply(runtime.clipboard(0, 0xFFFF_FFFF, "", now: now()))
    }
}

/// Work queued as part of the person's act (`ExactSession.carryAct`), held by what will run it: `run` runs it in the
/// act, and once nothing holds it any more unrun (a completion its source drops), the act lets it go on the next turn
/// and still ends.
package final class CarriedAct {
    private weak var session: ExactSession?
    private var act: PersonAct?

    /// The current act's, carried; none outside an act.
    package init(in session: ExactSession?) {
        self.session = session
        act = session?.carryAct()
    }

    /// Run `work` as part of the act; once it has run, later work runs with no act.
    package func run(_ work: () -> Void) {
        let act = self.act
        self.act = nil
        guard let session else { return work() }
        session.resumeAct(act, work)
    }

    // Release on a fresh turn: whatever drops the work may be inside a runtime call or a batch being applied
    deinit {
        guard let act, let session else { return }
        DispatchQueue.main.async { session.releaseAct(act) }
    }
}

extension Presenter {
    /// `work` as the person's act in this presenter's session (`ExactSession.personAct`), or alone without one: a
    /// menu's, an alert's or a select's choice, which UIKit runs after the touch that made it.
    @discardableResult package func personAct<T>(_ work: () -> T) -> T { session.map { $0.personAct(work) } ?? work() }
}

/// `Presenter.personAct`, or `work` alone without a presenter.
@discardableResult package func personAct<T>(in presenter: Presenter?, _ work: () -> T) -> T { presenter.map { $0.personAct(work) } ?? work() }

#if os(iOS) || os(tvOS)
import UIKit

extension ExactSession {
    /// `personAct` in the session that shows `view`, for a source that knows only its view: VoiceOver's
    /// activation or adjustment of it, or a custom action on it; `work` alone where no session shows it.
    package static func personAct<T>(at view: UIView?, _ work: () -> T) -> T {
        guard let view, let session = ExactApp.shared.sessions.first(where: { $0.presenter.mounts(view) }) else { return work() }
        return session.personAct(work)
    }
}
#endif

#if os(iOS)
import UIKit

extension ExactApp {
    /// The person rotated or resized `scene` (LLP 1123 D6): a native change in each session it shows, which ends
    /// once its owners have told what the new geometry brought. A change of the scene's traits alone is none.
    package func sceneGeometryChanged(_ scene: UIWindowScene, from size: CGSize, _ orientation: UIInterfaceOrientation) {
        guard size != scene.coordinateSpace.bounds.size || orientation != scene.effectiveGeometry.interfaceOrientation else { return }
        for session in sessions where session.presenter.viewport.window?.windowScene === scene {
            session.nativeChange { session.presenter.owners.awaitSample($0) }
        }
    }
}

/// The acts the window's dispatch of one of the person's events opens (`ExactWindow.sendEvent`):
/// a touch's, at once, for each session whose view it lands in, so a tap that dispatches nothing
/// still renews; another event's (a key, a wheel, a pointer's), for each session it dispatches to,
/// as its first dispatch is made (`ExactSession.applyInput`). Each ends after the window's dispatch.
package final class WindowActs {
    /// The window's dispatch of the person's event under way, if any.
    package private(set) static var current: WindowActs?
    private var opened: [(session: ExactSession, act: PersonAct)] = []

    /// Dispatch `event` with `send`, its acts open around it.
    package static func dispatching(_ event: UIEvent, _ send: () -> Void) {
        let personal: Set<UIEvent.EventType> = [.touches, .presses, .scroll, .hover, .transform]
        guard current == nil, personal.contains(event.type) else { return send() }
        let acts = WindowActs()
        current = acts
        defer {
            current = nil
            for (session, act) in acts.opened { session.close(act) }
        }
        if event.type == .touches {
            let views = (event.allTouches ?? []).compactMap(\.view)
            for session in ExactApp.shared.sessions where views.contains(where: { session.presenter.mounts($0) }) {
                _ = acts.act(for: session)
            }
        }
        acts.dispatch(send)
    }

    /// `session`'s act in this dispatch, opened now if it has none.
    func act(for session: ExactSession) -> PersonAct {
        if let open = opened.first(where: { $0.session === session }) { return open.act }
        let act = PersonAct()
        opened.append((session, act))
        return act
    }

    /// Run the window's dispatch with each touched session's act current in it.
    private func dispatch(_ send: () -> Void) {
        func nest(_ index: Int) {
            guard index < opened.count else { return send() }
            opened[index].session.within(opened[index].act) { nest(index + 1) }
        }
        nest(0)
    }
}
#endif
