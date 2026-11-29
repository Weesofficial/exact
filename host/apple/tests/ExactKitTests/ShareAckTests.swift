import Darwin
import Foundation
import XCTest
@testable import ExactCore
@testable import ExactKit
@testable import ExactSharing

// Durable share acknowledgement (LLP 1133.024 D1, D3, D4):
// strict FIFO head-of-line, non-retiring teardown/kill, atomic move-and-sync
// through same-volume staging, idempotent 200 retries, and 400/404/409/502 errors.
final class ShareAckTests: XCTestCase {
    private func makeShareDir(_ root: URL, name: String, text: String, files: [(String, String)] = []) throws -> URL {
        let fm = FileManager.default
        let dir = root.appendingPathComponent(name, isDirectory: true)
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        var fileEntries: [[String: Any]] = []
        for (stored, content) in files {
            try Data(content.utf8).write(to: dir.appendingPathComponent(stored))
            fileEntries.append([
                "file": stored,
                "name": stored,
                "type": "text/plain",
                "member": "files",
            ])
        }
        let record: [String: Any] = [
            "v": 1,
            "text": text,
            "files": fileEntries,
            "dropped": [:],
        ]
        let data = try JSONSerialization.data(withJSONObject: record)
        try data.write(to: dir.appendingPathComponent("share.json"))
        return dir
    }

    private func statInode(_ url: URL) throws -> (UInt64, UInt64) {
        var st = stat()
        let rc: Int32 = url.withUnsafeFileSystemRepresentation { path in
            guard let path else { return -1 }
            return lstat(path, &st)
        }
        XCTAssertEqual(rc, 0)
        return (UInt64(st.st_dev), UInt64(st.st_ino))
    }

    func testCanonicalUUIDAndRequestValidation() throws {
        XCTAssertEqual(
            ShareInbox.canonicalUUID("550E8400-E29B-41D4-A716-446655440000"),
            "550e8400-e29b-41d4-a716-446655440000"
        )
        XCTAssertNil(ShareInbox.canonicalUUID("not-a-uuid"))
        XCTAssertNil(ShareInbox.canonicalUUID("../550e8400-e29b-41d4-a716-446655440000"))

        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-req-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: nil)
        XCTAssertTrue(inbox.isAcknowledged)

        // Valid uppercase UUID basename normalizes to lowercase `shareId`.
        let upper = "550E8400-E29B-41D4-A716-446655440000"
        let goodDir = try makeShareDir(shares, name: upper, text: "hello")
        let req = try XCTUnwrap(inbox.request(goodDir))
        XCTAssertEqual(req["shareId"] as? String, upper.lowercased())

        // Non-UUID basename in acknowledged mode is treated as corrupt and retired so it cannot wedge FIFO.
        let badDir = try makeShareDir(shares, name: "not-a-uuid", text: "bad")
        XCTAssertNil(inbox.request(badDir))
        XCTAssertFalse(fm.fileExists(atPath: badDir.path))
    }

    func testForgedShareIdStrippedFromIncomingLocations() {
        XCTAssertEqual(
            ExactSession.stripShareIdParam("/share?_exact_share=FORGED123456"),
            "/share"
        )
        XCTAssertEqual(
            ExactSession.stripShareIdParam("/share?text=hi&_exact_share=FORGED123456&url=https://x.test#top"),
            "/share?text=hi&url=https://x.test#top"
        )
        XCTAssertEqual(
            ExactSession.stripShareIdParam("/share?%5Fexact%5Fshare=FORGED123456&text=ok"),
            "/share?text=ok"
        )
        XCTAssertEqual(
            ExactSession.stripShareIdParam("/share?text=plain#frag"),
            "/share?text=plain#frag"
        )
        // `?` inside a `#fragment` must not be mistaken for a query string.
        XCTAssertEqual(
            ExactSession.stripShareIdParam("/page#preview?_exact_share=example"),
            "/page#preview?_exact_share=example"
        )
        XCTAssertEqual(
            ExactSession.stripShareIdParam("/page?_exact_share=FORGED#preview?_exact_share=keep"),
            "/page#preview?_exact_share=keep"
        )
        // Literal tabs/newlines/carriage-returns stripped by URL normalization must not bypass filtering.
        XCTAssertEqual(
            ExactSession.stripShareIdParam("/share?_exact_\tshare=LIVE&text=evil"),
            "/share?text=evil"
        )
        XCTAssertEqual(
            ExactSession.stripShareIdParam(" /share?_exact_\nshare=LIVE "),
            "/share"
        )
    }

    func testCoordinatorRetiresViaSameVolumeStagingAndPreservesOnDestroyAndRetry() throws {
        ExactSharing.install()
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-coord-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        // Exercise `stagingDirectory: nil` (EXACT_AGENT_SHARE_INBOX path) to verify synthetic sibling staging.
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: nil)

        let uuid1 = UUID().uuidString.lowercased()
        let dir1 = try makeShareDir(shares, name: uuid1.uppercased(), text: "first", files: [("1.txt", "precious")])
        let (dev1, ino1) = try statInode(dir1)
        let lockFd1 = try XCTUnwrap(ShareInbox.acquireLock(dir1))

        let session1 = ExactApp.shared.makeSession(label: "ack-s1")
        let session2 = ExactApp.shared.makeSession(label: "ack-s2")
        defer {
            session1.destroy()
            session2.destroy()
        }

        // Register active share on session1 (`landed = false`).
        ShareAckCoordinator.shared.begin(
            session: session1, inbox: inbox, dir: dir1, uuid: uuid1, dev: dev1, ino: ino1, lockFd: lockFd1
        )
        XCTAssertTrue(ShareAckCoordinator.shared.hasLiveActive())
        XCTAssertEqual(ShareAckCoordinator.shared.active?.landed, false)
        XCTAssertNil(ShareInbox.acquireLock(dir1), "active share lock must stay held")

        // Destroying session1 before acknowledgement releases lock WITHOUT retiring dir1!
        session1.destroy()
        XCTAssertFalse(ShareAckCoordinator.shared.hasLiveActive())
        XCTAssertTrue(fm.fileExists(atPath: dir1.appendingPathComponent("share.json").path))
        XCTAssertTrue(fm.fileExists(atPath: dir1.appendingPathComponent("1.txt").path))

        // Session2 re-acquires and lands the surviving share.
        let lockFd2 = try XCTUnwrap(ShareInbox.acquireLock(dir1))
        ShareAckCoordinator.shared.begin(
            session: session2, inbox: inbox, dir: dir1, uuid: uuid1, dev: dev1, ino: ino1, lockFd: lockFd2
        )
        ShareAckCoordinator.shared.markLanded(uuid: uuid1, for: session2)
        XCTAssertEqual(ShareAckCoordinator.shared.active?.landed, true)

        // Inject a transient staging failure: make root read-only so creating sibling staging fails (502),
        // verifying `dir1` and its `share.json` remain completely untouched (never unlinked in place!).
        try fm.setAttributes([.posixPermissions: 0o500], ofItemAtPath: root.path)
        let active = try XCTUnwrap(ShareAckCoordinator.shared.active)
        if case .retired = ShareAckCoordinator.shared.retireActiveDurably(active) {
            try? fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: root.path)
            XCTFail("expected transient error when staging parent is read-only")
        }
        try fm.setAttributes([.posixPermissions: 0o700], ofItemAtPath: root.path)
        XCTAssertTrue(ShareAckCoordinator.shared.hasLiveActive(), "transient error must keep active ownership")
        XCTAssertTrue(fm.fileExists(atPath: dir1.appendingPathComponent("share.json").path), "acknowledged mode must never unlink share.json in place")
        XCTAssertTrue(fm.fileExists(atPath: dir1.appendingPathComponent("1.txt").path))

        // Retry once writable succeeds durably and removes dir1 from `shares/`.
        switch ShareAckCoordinator.shared.retireActiveDurably(active) {
        case .retired: break
        case .transientError(let msg): XCTFail("unexpected retry error: \(msg)")
        }
        XCTAssertFalse(ShareAckCoordinator.shared.hasLiveActive())
        XCTAssertFalse(fm.fileExists(atPath: dir1.path))
    }

    func testSweepIncompletePreservesCompleteAcknowledgedSharesRegardlessOfAge() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-sweep-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let staging = root.appendingPathComponent("staging", isDirectory: true)
        try fm.createDirectory(at: staging, withIntermediateDirectories: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: staging)

        let uuid = UUID().uuidString.lowercased()
        let dir = try makeShareDir(shares, name: uuid, text: "keep forever")
        let ancient = Date().addingTimeInterval(-86400 * 30)
        try fm.setAttributes([.modificationDate: ancient], ofItemAtPath: dir.appendingPathComponent("share.json").path)
        try fm.setAttributes([.modificationDate: ancient], ofItemAtPath: dir.path)

        inbox.sweepIncomplete(olderThan: 0)
        XCTAssertTrue(fm.fileExists(atPath: dir.appendingPathComponent("share.json").path))
    }

    func testStrictFIFOBlocksSecondShareAndRecentlyRetiredIsIdempotent() throws {
        ExactSharing.install()
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-fifo-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: nil)

        let uuid1 = UUID().uuidString.lowercased()
        let uuid2 = UUID().uuidString.lowercased()
        let dir1 = try makeShareDir(shares, name: uuid1, text: "first")
        let dir2 = try makeShareDir(shares, name: uuid2, text: "second")
        let (dev1, ino1) = try statInode(dir1)
        let lockFd1 = try XCTUnwrap(ShareInbox.acquireLock(dir1))

        let session = ExactApp.shared.makeSession(label: "ack-fifo")
        defer { session.destroy() }

        // While uuid1 is active, `hasLiveActive()` prevents any second share (uuid2) from claiming.
        ShareAckCoordinator.shared.begin(
            session: session, inbox: inbox, dir: dir1, uuid: uuid1, dev: dev1, ino: ino1, lockFd: lockFd1
        )
        XCTAssertTrue(ShareAckCoordinator.shared.hasLiveActive())
        XCTAssertTrue(fm.fileExists(atPath: dir2.appendingPathComponent("share.json").path))

        // Retiring uuid1 durably and recording it in `recentlyRetired` frees FIFO for uuid2
        // and lets repeat `acknowledgeShare(uuid1)` resolve idempotently.
        let active = try XCTUnwrap(ShareAckCoordinator.shared.active)
        if case .transientError(let msg) = ShareAckCoordinator.shared.retireActiveDurably(active) {
            XCTFail("unexpected retire failure: \(msg)")
        }
        session.recordRecentlyRetiredShare(uuid1)
        XCTAssertTrue(session.hasRecentlyRetiredShare(uuid1))
        XCTAssertFalse(session.hasRecentlyRetiredShare(uuid2))
        XCTAssertFalse(ShareAckCoordinator.shared.hasLiveActive())
        XCTAssertEqual(inbox.complete().map(\.lastPathComponent), [uuid2])
    }

    func testShareAckWireDecodesAndRoundTripsThroughSessionAndCoordinator() throws {
        ExactSharing.install()
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-e2e-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: nil)

        let uuid1 = "550e8400-e29b-41d4-a716-446655440000"
        let dir1 = try makeShareDir(shares, name: uuid1, text: "hello-e2e")
        let (dev1, ino1) = try statInode(dir1)

        // Verify `Batch.decodeWire` accepts `shareAck` with `shareId` (never colliding with numeric `id`).
        let ackWire = Data("{\"ops\":[{\"op\":\"shareAck\",\"ticket\":42,\"shareId\":\"\(uuid1)\"}],\"timers\":false,\"motion\":false}".utf8)
        let decoded = Batch.decodeWire(ackWire)
        XCTAssertNil(decoded.error, "shareAck wire batch must decode without error")
        XCTAssertEqual(decoded.ops.count, 1)
        XCTAssertEqual(decoded.ops[0].op, .shareAck)
        XCTAssertEqual(decoded.ops[0].payload["shareId"] as? String, uuid1)

        // Boot a real session with `share-ack.contract`, claim share 1 via Rust, then drive
        // the decoded `shareAck` batch through `ExactSession.apply` -> `ShareAckCoordinator` -> Rust revoke.
        let plan = try fixturePlan("SHARE_ACK")
        let session = ExactApp.shared.makeSession(label: "ack-e2e")
        defer { session.destroy() }
        XCTAssertNil(session.boot(plan: plan, size: CGSize(width: 390, height: 844)).error)

        let statusText: () -> String = {
            session.presenter.views.values.first { $0.props["testId"] == "status" }?.props["text"] ?? ""
        }
        let navRoot = try XCTUnwrap(session.presenter.views.values.first { $0.props["testId"] == "root" })
        let lockFd1 = try XCTUnwrap(ShareInbox.acquireLock(dir1))
        let claimReq: [String: Any] = [
            "root": Int(navRoot.id),
            "target": target,
            "share": ["v": 1, "text": "hello-e2e", "files": [], "dropped": [:]],
            "inbox": dir1.path,
            "inboxInode": [dev1, ino1],
            "shareId": uuid1,
        ]
        let claimData = try JSONSerialization.data(withJSONObject: claimReq)
        let claimBatch = session.runtime.share(String(decoding: claimData, as: UTF8.self), now: session.now())
        XCTAssertNil(claimBatch.error)
        session.apply(claimBatch, barrier: true)
        ShareAckCoordinator.shared.begin(
            session: session, inbox: inbox, dir: dir1, uuid: uuid1, dev: dev1, ino: ino1, lockFd: lockFd1
        )
        ShareAckCoordinator.shared.markLanded(uuid: uuid1, for: session)
        XCTAssertEqual(statusText(), "share:\(uuid1):hello-e2e")

        // An unarmed/canceled `shareAck` wire batch must be refused by `ack-admit` before
        // touching disk so a canceled ticket can never retire an active share (LLP 1133.024 D4).
        session.apply(decoded, barrier: true)
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.05))
        XCTAssertTrue(fm.fileExists(atPath: dir1.path), "unarmed/canceled shareAck must not retire share dir on disk")
        XCTAssertEqual(statusText(), "share:\(uuid1):hello-e2e", "unarmed/canceled shareAck must not revoke shareId")
        XCTAssertTrue(ShareAckCoordinator.shared.hasLiveActive())

        // A carried `boot(plan:)` preserves both the Rust claim and Swift's coordinator lease.
        XCTAssertNil(session.boot(plan: plan, size: CGSize(width: 390, height: 844)).error)
        XCTAssertTrue(ShareAckCoordinator.shared.hasLiveActive(), "carried boot(plan:) must keep live coordinator lease")
        XCTAssertEqual(statusText(), "share:\(uuid1):hello-e2e")

        // Durably retire `active` and revoke in Rust -> disk entry removed and `shareId` cleared.
        let active1 = try XCTUnwrap(ShareAckCoordinator.shared.active)
        switch ShareAckCoordinator.shared.retireActiveDurably(active1) {
        case .retired: break
        case .transientError(let msg): XCTFail("retireActiveDurably failed: \(msg)")
        }
        let revokeData = try JSONSerialization.data(withJSONObject: ["op": "revoke", "id": uuid1])
        let revokeBatch = session.runtime.share(String(decoding: revokeData, as: UTF8.self), now: session.now())
        XCTAssertNil(revokeBatch.error)
        session.apply(revokeBatch, barrier: true)
        XCTAssertFalse(fm.fileExists(atPath: dir1.path), "durable retirement must remove share dir on disk")
        XCTAssertEqual(statusText(), "share::hello-e2e", "revoke must clear shareId in runner")
        XCTAssertFalse(ShareAckCoordinator.shared.hasLiveActive())

        // Reconciling a Swift-only lease that Rust does not hold releases the coordinator
        // without deleting the share directory on disk.
        let uuid2 = "660e8400-e29b-41d4-a716-446655440000"
        let dir2 = try makeShareDir(shares, name: uuid2, text: "survives-reboot")
        let (dev2, ino2) = try statInode(dir2)
        let lockFd2 = try XCTUnwrap(ShareInbox.acquireLock(dir2))
        ShareAckCoordinator.shared.begin(
            session: session, inbox: inbox, dir: dir2, uuid: uuid2, dev: dev2, ino: ino2, lockFd: lockFd2
        )
        ShareAckCoordinator.shared.markLanded(uuid: uuid2, for: session)
        XCTAssertTrue(ShareAckCoordinator.shared.hasLiveActive())
        XCTAssertNil(session.boot(plan: plan, size: CGSize(width: 390, height: 844)).error)
        XCTAssertFalse(ShareAckCoordinator.shared.hasLiveActive(), "reconcile must release lease absent from Rust")
        XCTAssertTrue(fm.fileExists(atPath: dir2.appendingPathComponent("share.json").path))
    }

    func testUnfinishedRetiringShareIsPreservedBySweepAndRecoveredOnScan() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-recover-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let staging = root.appendingPathComponent("staging", isDirectory: true)
        try fm.createDirectory(at: shares, withIntermediateDirectories: true)
        try fm.createDirectory(at: staging, withIntermediateDirectories: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: staging)

        // Simulate a crash after `rename` into `staging/retiring-*` and a `502` sync failure.
        let uuid = "880e8400-e29b-41d4-a716-446655440000"
        let retiringName = "retiring-0123456789abcdef0123456789abcdef-\(uuid)"
        let retiringDir = try makeShareDir(staging, name: retiringName, text: "must-recover", files: [("1.txt", "data")])
        let ancient = Date().addingTimeInterval(-86400 * 10)
        try fm.setAttributes([.modificationDate: ancient], ofItemAtPath: retiringDir.appendingPathComponent("share.json").path)
        try fm.setAttributes([.modificationDate: ancient], ofItemAtPath: retiringDir.path)

        // Sweeping old staging dirs must never delete an unconfirmed `retiring-*` directory.
        inbox.sweepIncomplete(olderThan: 0)
        XCTAssertTrue(fm.fileExists(atPath: retiringDir.appendingPathComponent("share.json").path))

        // Next inbox scan recovers it back into `shares/<uuid>` intact.
        let scan = inbox.completeChecked()
        XCTAssertFalse(scan.hadTransientError)
        XCTAssertEqual(scan.entries.map(\.lastPathComponent), [uuid])
        XCTAssertTrue(fm.fileExists(atPath: shares.appendingPathComponent("\(uuid)/1.txt").path))
        XCTAssertFalse(fm.fileExists(atPath: retiringDir.path))
    }

    func testLockedHeadCannotBeOvertakenByNewerShare() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-head-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: nil)

        let uuid1 = "110e8400-e29b-41d4-a716-446655440000"
        let uuid2 = "220e8400-e29b-41d4-a716-446655440000"
        let dir1 = try makeShareDir(shares, name: uuid1, text: "older")
        let dir2 = try makeShareDir(shares, name: uuid2, text: "newer")
        let t1 = Date().addingTimeInterval(-120)
        let t2 = Date().addingTimeInterval(-60)
        try fm.setAttributes([.modificationDate: t1], ofItemAtPath: dir1.appendingPathComponent("share.json").path)
        try fm.setAttributes([.modificationDate: t2], ofItemAtPath: dir2.appendingPathComponent("share.json").path)

        let lockFd1 = try XCTUnwrap(ShareInbox.acquireLock(dir1))
        let blocked = inbox.completeChecked()
        XCTAssertEqual(blocked.entries, [], "newer unlocked share must not overtake locked older head")
        XCTAssertTrue(blocked.hadTransientError)

        close(lockFd1)
        let ready = inbox.completeChecked()
        XCTAssertFalse(ready.hadTransientError)
        XCTAssertEqual(ready.entries.map(\.lastPathComponent), [uuid1, uuid2])

        // Under default `"delivered"` mode, locked older entries are still skipped (origin/main behavior).
        let deliveredInbox = ShareInbox(target: ["action": "/share", "params": ["text": "text"]], directory: shares, stagingDirectory: nil)
        let lockFdAgain = try XCTUnwrap(ShareInbox.acquireLock(dir1))
        defer { close(lockFdAgain) }
        let deliveredScan = deliveredInbox.completeChecked()
        XCTAssertFalse(deliveredScan.hadTransientError)
        XCTAssertEqual(deliveredScan.entries.map(\.lastPathComponent), [uuid2])
    }

    func testPostRenameSyncFailureRollsBackAtBothPhasesAndSurvivesTeardown() throws {
        ExactSharing.install()
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-ack-sync-fail-\(UUID().uuidString)", isDirectory: true)
        defer {
            ShareInbox.syncHook = nil
            try? fm.removeItem(at: root)
        }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let staging = root.appendingPathComponent("staging", isDirectory: true)
        let target: [String: Any] = ["action": "/share", "claim": "acknowledged", "params": ["text": "text"]]
        let inbox = ShareInbox(target: target, directory: shares, stagingDirectory: staging)

        let uuid = "aa0e8400-e29b-41d4-a716-446655440000"
        let dir = try makeShareDir(shares, name: uuid, text: "precious", files: [("1.txt", "body")])
        let (dev, ino) = try statInode(dir)
        let lockFd = try XCTUnwrap(ShareInbox.acquireLock(dir))

        let session = ExactApp.shared.makeSession(label: "ack-sync-fail")
        defer { session.destroy() }
        ShareAckCoordinator.shared.begin(
            session: session, inbox: inbox, dir: dir, uuid: uuid, dev: dev, ino: ino, lockFd: lockFd
        )
        ShareAckCoordinator.shared.markLanded(uuid: uuid, for: session)
        let active = try XCTUnwrap(ShareAckCoordinator.shared.active)

        // Phase 2 failure: `sync(shares/)` fails AFTER `rename(shares -> retiring-*)`.
        ShareInbox.syncHook = { url in url.path != shares.path }
        if case .retired = ShareAckCoordinator.shared.retireActiveDurably(active) {
            XCTFail("expected 502 transientError when shares/ sync fails")
        }
        XCTAssertTrue(fm.fileExists(atPath: dir.appendingPathComponent("share.json").path), "Phase 2 sync failure must roll back into shares/")
        XCTAssertNil(active.movedName)

        // Phase 4 failure: `sync(staging/)` fails AFTER `rename(retiring-* -> done-*)`.
        var stagingSyncs = 0
        ShareInbox.syncHook = { url in
            if url.path == staging.path {
                stagingSyncs += 1
                // Succeed on Phase 2 sync of staging/, fail on Phase 4 final sync of staging/.
                return stagingSyncs == 1
            }
            return true
        }
        if case .retired = ShareAckCoordinator.shared.retireActiveDurably(active) {
            XCTFail("expected 502 transientError when final staging/ sync fails")
        }
        XCTAssertTrue(fm.fileExists(atPath: dir.appendingPathComponent("share.json").path), "Phase 4 sync failure must roll back into shares/")
        XCTAssertTrue(fm.fileExists(atPath: dir.appendingPathComponent("1.txt").path))

        // Clearing the injected sync failure lets retry retire durably.
        ShareInbox.syncHook = nil
        switch ShareAckCoordinator.shared.retireActiveDurably(active) {
        case .retired: break
        case .transientError(let msg): XCTFail("unexpected failure on healthy retry: \(msg)")
        }
        XCTAssertFalse(fm.fileExists(atPath: dir.path))
    }

    func testDeliveredModeRecoversInterruptedRetiringShareAndScalarStripHandlesCombiningMarks() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("share-delivered-recover-\(UUID().uuidString)", isDirectory: true)
        defer { try? fm.removeItem(at: root) }
        let shares = root.appendingPathComponent("shares", isDirectory: true)
        let staging = root.appendingPathComponent("staging", isDirectory: true)
        try fm.createDirectory(at: shares, withIntermediateDirectories: true)
        let uuid = "cc0e8400-e29b-41d4-a716-446655440000"
        _ = try makeShareDir(staging, name: "retiring-deadbeef-\(uuid)", text: "interrupted")

        // A subsequent build switched back to default `"delivered"` mode must still recover `retiring-*`.
        let deliveredInbox = ShareInbox(target: ["action": "/share", "params": ["text": "text"]], directory: shares, stagingDirectory: staging)
        let scan = deliveredInbox.completeChecked()
        XCTAssertFalse(scan.hadTransientError)
        XCTAssertEqual(scan.entries.map(\.lastPathComponent), [uuid])

        // Combining mark right after `?` must not fuse with `?` and hide `_exact_share` on Apple.
        let combining = "/share?\u{0301}&_exact_share=forged&keep=1#frag"
        XCTAssertEqual(ExactSession.stripShareIdParam(combining), "/share?\u{0301}&keep=1#frag")
    }
}
