// Acknowledged inbox share coordination (LLP 1133.024 D3, D4):
// holds at most one active unacknowledged share across all sessions of the
// process, keeps its exclusive `flock` open until `acknowledgeShare(id)`
// durably moves it out of `shares/` into a same-volume staging directory and
// syncs both directories, revokes its tokens in the runner, and wakes the next
// queued share on the next main-queue turn.
import Darwin
import Foundation
import ExactKit

extension ShareInbox {
    /// Whether this target declares `"claim": "acknowledged"` (LLP 1133.024 D1).
    var isAcknowledged: Bool {
        (target as? [String: Any])?["claim"] as? String == "acknowledged"
    }

    /// Same-volume staging directory used for atomic retirement under acknowledged
    /// mode (never falls back to unlinking `share.json` in place, LLP 1133.024 D4).
    var ackStagingDirectory: URL {
        stagingDirectory ?? directory.deletingLastPathComponent()
            .appendingPathComponent(".exact-share-staging-\(directory.lastPathComponent)", isDirectory: true)
    }

    /// Validates a canonical hyphenated UUID (`8-4-4-4-12` hex) and returns its
    /// lowercase spelling, or `nil` if malformed.
    static func canonicalUUID(_ raw: String) -> String? {
        let bytes = Array(raw.utf8)
        guard bytes.count == 36 else { return nil }
        for (i, b) in bytes.enumerated() {
            if i == 8 || i == 13 || i == 18 || i == 23 {
                guard b == 45 else { return nil }
            } else {
                let hex = (b >= 48 && b <= 57) || (b >= 65 && b <= 70) || (b >= 97 && b <= 102)
                guard hex else { return nil }
            }
        }
        return raw.lowercased()
    }
}

/// Process-wide owner of the single active unacknowledged share (main-thread only).
final class ActiveAcknowledgedShare {
    weak var session: ExactSession?
    let inbox: ShareInbox
    let dir: URL
    let uuid: String
    let dev: UInt64
    let ino: UInt64
    var lockFd: Int32
    var landed: Bool
    /// Set once `renameat(2)` moved `dir` into `staging/retiring-*` (or `done-*`)
    /// so a retry after a transient sync error finishes without re-renaming, and
    /// teardown/relaunch can recover an unsynced directory back to `shares/`.
    var movedName: String?
    var movedNonce: String?
    var movedIsDone: Bool = false

    init(session: ExactSession, inbox: ShareInbox, dir: URL, uuid: String, dev: UInt64, ino: UInt64, lockFd: Int32) {
        self.session = session
        self.inbox = inbox
        self.dir = dir
        self.uuid = uuid
        self.dev = dev
        self.ino = ino
        self.lockFd = lockFd
        self.landed = false
    }

    /// Best-effort rollback of any unconfirmed staged move back into `shares/<uuid>`
    /// using pinned parent descriptors before releasing `lockFd`.
    func rollbackMovedIfNeeded() {
        guard let name = movedName else { return }
        let staging = inbox.ackStagingDirectory
        let stagingFd = ShareInbox.openDirectoryFd(staging)
        guard stagingFd >= 0 else { return }
        defer { close(stagingFd) }
        let sharesFd = ShareInbox.openDirectoryFd(inbox.directory)
        guard sharesFd >= 0 else { return }
        defer { close(sharesFd) }
        if ShareInbox.renameAt(fromFd: stagingFd, fromName: name, toFd: sharesFd, toName: dir.lastPathComponent) == 0 {
            _ = ShareInbox.syncDirectoryFd(sharesFd, url: inbox.directory)
            _ = ShareInbox.syncDirectoryFd(stagingFd, url: staging)
            movedName = nil
            movedNonce = nil
            movedIsDone = false
        }
    }

    func closeLockIfOpen() {
        if lockFd >= 0 {
            close(lockFd)
            lockFd = -1
        }
    }

    deinit {
        rollbackMovedIfNeeded()
        closeLockIfOpen()
    }
}

/// Process-wide strict FIFO coordinator for `"claim": "acknowledged"` shares
/// (LLP 1133.024 D4). All access runs on the main queue.
final class ShareAckCoordinator {
    nonisolated(unsafe) static let shared = ShareAckCoordinator()
    private(set) var active: ActiveAcknowledgedShare?
    /// Session whose retired share is still delivering its revocation reply to Rust,
    /// preventing a second share from overtaking revocation across `held`/`busy` retries.
    private weak var finishingSession: ExactSession?

    /// Returns true if a live session currently holds an active unacknowledged share
    /// or is finishing a retirement revocation reply; reaps stale ownership without
    /// retiring the directory if its session died.
    func hasLiveActive() -> Bool {
        if let current = active {
            if current.session == nil || current.session?.state == .destroyed {
                current.rollbackMovedIfNeeded()
                current.closeLockIfOpen()
                active = nil
            } else {
                return true
            }
        }
        if let finishing = finishingSession {
            if finishing.state == .destroyed {
                finishingSession = nil
            } else {
                return true
            }
        }
        return false
    }

    /// Marks `session` as finishing the runner revocation reply for a just-retired share.
    func beginFinishingRetirement(for session: ExactSession) {
        finishingSession = session
    }

    /// Clears the finishing-retirement guard once `session`'s revocation reply completes.
    func finishRetirement(for session: ExactSession) {
        if finishingSession === session {
            finishingSession = nil
        }
    }

    /// Registers a newly claimed acknowledged share (`landed = false`), taking
    /// sole ownership of `lockFd`.
    func begin(session: ExactSession, inbox: ShareInbox, dir: URL, uuid: String, dev: UInt64, ino: UInt64, lockFd: Int32) {
        if let prev = active {
            prev.rollbackMovedIfNeeded()
            prev.closeLockIfOpen()
        }
        active = ActiveAcknowledgedShare(
            session: session, inbox: inbox, dir: dir, uuid: uuid, dev: dev, ino: ino, lockFd: lockFd
        )
    }

    /// Marks the active share owned by `session` with `uuid` as landed (`pending == 0`).
    func markLanded(uuid: String, for session: ExactSession) {
        guard let current = active, current.session === session, current.uuid == uuid else { return }
        current.landed = true
    }

    /// Releases the active share without retiring its directory if owned by `session`
    /// and matching `uuid` (used when an apply batch is dropped before landing).
    @discardableResult
    func releaseIfOwned(by session: ExactSession, uuid: String) -> Bool {
        guard let current = active, current.session === session, current.uuid == uuid else { return false }
        current.rollbackMovedIfNeeded()
        current.closeLockIfOpen()
        active = nil
        return true
    }

    /// Releases any active share or finishing-retirement guard owned by `session`
    /// without retiring its directory (called on session teardown or fresh reboot
    /// so a surviving session or next launch recovers it).
    @discardableResult
    func releaseOwned(by session: ExactSession) -> Bool {
        var released = false
        if let current = active, current.session === session {
            current.rollbackMovedIfNeeded()
            current.closeLockIfOpen()
            active = nil
            released = true
        }
        if finishingSession === session {
            finishingSession = nil
            released = true
        }
        return released
    }

    enum RetireResult {
        case retired
        case transientError(String)
    }

    /// Atomically moves `active.dir` through same-volume `ackStagingDirectory`
    /// using pinned parent directory descriptors (`open(..., O_DIRECTORY | O_NOFOLLOW)`
    /// + `fstatat` + `renameat` + `fsync`):
    /// 1. `renameat` `shares/<uuid>` -> `staging/retiring-<nonce>-<uuid>` and sync both parents
    ///    (rolling back to `shares/<uuid>` on sync failure so a 502 + crash never loses the share;
    ///    `recoverUnfinishedRetirements()` also recovers any surviving `retiring-*` on relaunch).
    /// 2. `renameat` `staging/retiring-*` -> `staging/done-*` and sync `staging/`. On sync
    ///    failure, roll back `done-*` to `shares/<uuid>` or `retiring-*` before returning `502`;
    ///    only if both rollbacks also fail (so `done-*` remains committed on disk) treat retirement
    ///    as committed so `502` never lies about a directory the sweeper will delete.
    /// 3. Best-effort remove `done-*`, close `lockFd`, and clear `active`.
    func retireActiveDurably(_ current: ActiveAcknowledgedShare) -> RetireResult {
        let staging = current.inbox.ackStagingDirectory
        let leaf = current.dir.lastPathComponent
        let fm = FileManager.default
        do {
            try fm.createDirectory(at: staging, withIntermediateDirectories: true)
        } catch {
            return .transientError("acknowledgeShare: could not prepare staging directory: \(error.localizedDescription)")
        }
        let sharesFd = ShareInbox.openDirectoryFd(current.inbox.directory)
        guard sharesFd >= 0 else {
            return .transientError("acknowledgeShare: could not open inbox directory (errno \(errno))")
        }
        defer { close(sharesFd) }
        let stagingFd = ShareInbox.openDirectoryFd(staging)
        guard stagingFd >= 0 else {
            return .transientError("acknowledgeShare: could not open staging directory (errno \(errno))")
        }
        defer { close(stagingFd) }

        if current.movedName == nil {
            guard current.lockFd >= 0 else {
                return .transientError("acknowledgeShare: share lock is no longer held")
            }
            var fdStat = stat()
            while true {
                if fstat(current.lockFd, &fdStat) == 0 { break }
                if errno == EINTR { continue }
                return .transientError("acknowledgeShare: could not stat locked share directory")
            }
            guard (fdStat.st_mode & S_IFMT) == S_IFDIR,
                  UInt64(fdStat.st_dev) == current.dev,
                  UInt64(fdStat.st_ino) == current.ino
            else {
                return .transientError("acknowledgeShare: locked share directory inode changed")
            }
            var dirStat = stat()
            let statRc: Int32 = leaf.withCString { name in
                while true {
                    let rc = fstatat(sharesFd, name, &dirStat, AT_SYMLINK_NOFOLLOW)
                    if rc < 0 && errno == EINTR { continue }
                    return rc
                }
            }
            guard statRc == 0,
                  (dirStat.st_mode & S_IFMT) == S_IFDIR,
                  UInt64(dirStat.st_dev) == current.dev,
                  UInt64(dirStat.st_ino) == current.ino
            else {
                return .transientError("acknowledgeShare: inbox directory inode no longer matches")
            }
            let nonce = UUID().uuidString.replacingOccurrences(of: "-", with: "")
            let retiringName = "retiring-\(nonce)-\(leaf)"
            guard ShareInbox.renameAt(fromFd: sharesFd, fromName: leaf, toFd: stagingFd, toName: retiringName) == 0 else {
                return .transientError("acknowledgeShare: could not move share to staging (errno \(errno))")
            }
            current.movedName = retiringName
            current.movedNonce = nonce
            current.movedIsDone = false
        }
        guard let stagedName = current.movedName else {
            return .transientError("acknowledgeShare: missing staged retirement path")
        }
        if !current.movedIsDone {
            let syncedShares = ShareInbox.syncDirectoryFd(sharesFd, url: current.inbox.directory)
            let syncedStaging = ShareInbox.syncDirectoryFd(stagingFd, url: staging)
            guard syncedShares && syncedStaging else {
                if ShareInbox.renameAt(fromFd: stagingFd, fromName: stagedName, toFd: sharesFd, toName: leaf) == 0 {
                    _ = ShareInbox.syncDirectoryFd(sharesFd, url: current.inbox.directory)
                    _ = ShareInbox.syncDirectoryFd(stagingFd, url: staging)
                    current.movedName = nil
                    current.movedNonce = nil
                }
                return .transientError("acknowledgeShare: could not sync inbox directories after retiring share")
            }
            let nonce = current.movedNonce ?? UUID().uuidString.replacingOccurrences(of: "-", with: "")
            let doneName = "done-\(nonce)-\(leaf)"
            guard ShareInbox.renameAt(fromFd: stagingFd, fromName: stagedName, toFd: stagingFd, toName: doneName) == 0 else {
                return .transientError("acknowledgeShare: could not finalize staged retirement (errno \(errno))")
            }
            current.movedName = doneName
            current.movedIsDone = true
        }
        guard let doneName = current.movedName else {
            return .transientError("acknowledgeShare: missing finalized retirement path")
        }
        if !ShareInbox.syncDirectoryFd(stagingFd, url: staging) {
            // Try rolling back to `shares/<uuid>` first, else `retiring-*`. Only
            // report `502` when rollback succeeded and `done-*` no longer exists;
            // if both rollbacks fail, `done-*` remains committed on disk and the
            // sweeper will remove it, so finish retirement cleanly.
            if ShareInbox.renameAt(fromFd: stagingFd, fromName: doneName, toFd: sharesFd, toName: leaf) == 0 {
                _ = ShareInbox.syncDirectoryFd(sharesFd, url: current.inbox.directory)
                _ = ShareInbox.syncDirectoryFd(stagingFd, url: staging)
                current.movedName = nil
                current.movedNonce = nil
                current.movedIsDone = false
                return .transientError("acknowledgeShare: could not sync staging after finalizing retirement")
            }
            if let nonce = current.movedNonce {
                let retiringName = "retiring-\(nonce)-\(leaf)"
                if ShareInbox.renameAt(fromFd: stagingFd, fromName: doneName, toFd: stagingFd, toName: retiringName) == 0 {
                    current.movedName = retiringName
                    current.movedIsDone = false
                    return .transientError("acknowledgeShare: could not sync staging after finalizing retirement")
                }
            }
        }
        let doneURL = staging.appendingPathComponent(doneName, isDirectory: true)
        try? fm.removeItem(at: doneURL)
        if current.inbox.stagingDirectory == nil {
            _ = staging.withUnsafeFileSystemRepresentation { path in
                path.map { rmdir($0) }
            }
        }
        current.movedName = nil
        current.movedNonce = nil
        current.movedIsDone = false
        current.closeLockIfOpen()
        if active === current {
            active = nil
        }
        return .retired
    }
}

extension ExactSession {
    /// Handles a `shareAck` cancel op emitted when the runner forgets a ticket.
    func cancelShareAck(ticket: UInt64) {
        shareAckCancel(ticket)
    }

    /// Handles a `shareAck` op from Rust (`exact-share-ack:`, LLP 1133.024 D3, D4).
    func acknowledgeShare(ticket: UInt64, id: String, issued: SessionLease) {
        guard issued.session === self, state != .destroyed else { return }
        if consumeCancelledShareAck(ticket) { return }
        guard let cid = ShareInbox.canonicalUUID(id) else {
            sendShareAckReply(
                ticket: ticket, status: 400,
                message: "acknowledgeShare(id): id must be a canonical UUID string",
                id: nil, revoke: false, issued: issued
            )
            return
        }
        if hasRecentlyRetiredShare(cid) {
            sendShareAckReply(ticket: ticket, status: 200, message: "", id: cid, revoke: false, issued: issued)
            return
        }
        guard let active = ShareAckCoordinator.shared.active,
              active.session === self,
              active.uuid == cid
        else {
            if ShareInbox.main?.isAcknowledged != true {
                sendShareAckReply(
                    ticket: ticket, status: 501,
                    message: "acknowledgeShare: this host has no durable share inbox (LLP 1133.024 D3)",
                    id: cid, revoke: false, issued: issued
                )
            } else {
                sendShareAckReply(
                    ticket: ticket, status: 404,
                    message: "acknowledgeShare: share \(cid) is not active on this session",
                    id: cid, revoke: false, issued: issued
                )
            }
            return
        }
        guard active.landed else {
            sendShareAckReply(
                ticket: ticket, status: 409,
                message: "acknowledgeShare: share attachments are still landing",
                id: cid, revoke: false, issued: issued
            )
            return
        }
        // Admit `(ticket, cid)` against Rust's live `PendingAcks` BEFORE mutating
        // the filesystem so a cancel published by the owner before Swift applied it
        // can never retire the share on disk.
        let admitPayload: [String: Any] = ["op": "ack-admit", "ticket": ticket, "id": cid]
        guard let admitData = try? JSONSerialization.data(withJSONObject: admitPayload) else { return }
        let admitBatch = runtime.share(String(decoding: admitData, as: UTF8.self), now: now())
        if admitBatch.held || admitBatch.busy {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.01) { [weak self] in
                self?.acknowledgeShare(ticket: ticket, id: id, issued: issued)
            }
            return
        }
        if admitBatch.error != nil {
            // Ticket was already canceled or forgotten in Rust; do not retire disk.
            return
        }
        switch ShareAckCoordinator.shared.retireActiveDurably(active) {
        case .retired:
            ShareAckCoordinator.shared.beginFinishingRetirement(for: self)
            recordRecentlyRetiredShare(cid)
            sendShareAckReply(
                ticket: ticket, status: 200, message: "", id: cid, revoke: true, issued: issued, wakeNext: true
            )
        case .transientError(let message):
            sendShareAckReply(ticket: ticket, status: 502, message: message, id: cid, revoke: false, issued: issued)
        }
    }

    private func revokeRetiredShare(_ id: String, wakeNext: Bool) {
        guard state != .destroyed else {
            if wakeNext {
                ShareAckCoordinator.shared.finishRetirement(for: self)
                ShareInboxPing.wakeRecipient()
            }
            return
        }
        let payload: [String: Any] = ["op": "revoke", "id": id]
        guard let data = try? JSONSerialization.data(withJSONObject: payload) else {
            if wakeNext {
                ShareAckCoordinator.shared.finishRetirement(for: self)
                ShareInboxPing.wakeRecipient()
            }
            return
        }
        let batch = runtime.share(String(decoding: data, as: UTF8.self), now: now())
        if batch.held || batch.busy {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.01) { [weak self] in
                guard let self else {
                    if wakeNext { ShareInboxPing.wakeRecipient() }
                    return
                }
                self.revokeRetiredShare(id, wakeNext: wakeNext)
            }
            return
        }
        var woken = false
        let finish: () -> Void = { [weak self] in
            guard !woken else { return }
            woken = true
            if let self { ShareAckCoordinator.shared.finishRetirement(for: self) }
            if wakeNext {
                DispatchQueue.main.async { [weak self] in
                    if let self, self.state != .destroyed { self.claimInbox() }
                    else { ShareInboxPing.shared.recipient?.claimInbox() }
                }
            }
        }
        apply(batch, barrier: true, onLanded: finish, onDropped: finish)
    }

    private func sendShareAckReply(
        ticket: UInt64,
        status: Int,
        message: String,
        id: String?,
        revoke: Bool,
        issued: SessionLease,
        wakeNext: Bool = false
    ) {
        if state == .destroyed {
            if wakeNext {
                ShareAckCoordinator.shared.finishRetirement(for: self)
                ShareInboxPing.wakeRecipient()
            }
            return
        }
        // If a carried reload bumped the session generation during a `held`/`busy`
        // retry, never settle the old `ticket`, but still revoke `id` by canonical
        // UUID so carried tokens are cleared before waking the next inbox share.
        if issued.session !== self {
            if revoke, let id {
                revokeRetiredShare(id, wakeNext: wakeNext)
            } else if wakeNext {
                ShareAckCoordinator.shared.finishRetirement(for: self)
                ShareInboxPing.wakeRecipient()
            }
            return
        }
        var payload: [String: Any] = [
            "op": "ack",
            "ticket": ticket,
            "status": status,
            "message": message,
            "revoke": revoke,
        ]
        if let id { payload["id"] = id }
        guard let data = try? JSONSerialization.data(withJSONObject: payload) else {
            if wakeNext {
                ShareAckCoordinator.shared.finishRetirement(for: self)
                ShareInboxPing.wakeRecipient()
            }
            return
        }
        let batch = runtime.share(String(decoding: data, as: UTF8.self), now: now())
        if batch.held || batch.busy {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.01) { [weak self] in
                guard let self else {
                    if wakeNext { ShareInboxPing.wakeRecipient() }
                    return
                }
                self.sendShareAckReply(
                    ticket: ticket, status: status, message: message, id: id, revoke: revoke, issued: issued, wakeNext: wakeNext
                )
            }
            return
        }
        if !wakeNext {
            apply(batch, barrier: true)
            return
        }
        var woken = false
        let finish: () -> Void = { [weak self] in
            guard !woken else { return }
            woken = true
            if let self {
                ShareAckCoordinator.shared.finishRetirement(for: self)
            }
            // Schedule the next queued inbox share after revocation has landed,
            // resolving a live recipient at run time so closing `self` or an
            // intermediate window never drops the wake.
            DispatchQueue.main.async { [weak self] in
                if let self, self.state != .destroyed {
                    self.claimInbox()
                } else {
                    ShareInboxPing.shared.recipient?.claimInbox()
                }
            }
        }
        apply(batch, barrier: true, onLanded: finish, onDropped: finish)
    }
}
