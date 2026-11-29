import ExactCore
import XCTest
@testable import ExactKit

/// A refused `openURL` names its scheme and none of the URL, whose path or
/// query can carry a token, as the painted and web hosts' refusals do.
final class OpenURLRefusalTests: XCTestCase {
    func testARefusalNamesTheSchemeAlone() {
        let cases = [
            ("unknown:/route?token=private", "unknown:"),
            (" JavaScript:alert('private')", "javascript:"),
            ("ftp://example.com/private?token=private", "ftp:"),
            ("/Users/private/gone.txt?token=private", "a URL with no scheme"),
            ("not a url: private", "a URL with no scheme"),
            ("", "a URL with no scheme"),
        ]
        for (target, named) in cases {
            let said = ExactEnv.refusedOpenName(target)
            XCTAssertEqual(said, named, target)
            XCTAssertFalse(said.contains("private"), target)
        }
    }

    func testAnOrdinaryDeclaredSchemeOpenJournalsOnlyItsScheme() throws {
        let session = ExactApp.shared.makeSession()
        let phases = HostPhases.shared.on
        defer { session.destroy(); HostPhases.shared.on = phases }
        XCTAssertNil(session.boot(size: CGSize(width: 390, height: 844)).error)
        let sentinels = ["credentialSentinel", "passwordSentinel", "hostSentinel", "pathSentinel", "querySentinel", "fragmentSentinel"]
        let url = try XCTUnwrap(URL(string: "zed://credentialSentinel:passwordSentinel@hostSentinel/pathSentinel?token=querySentinel#fragmentSentinel"))
        var opened: [URL] = []
        var answers: [Bool] = []
        var registrations = 0
        XCTAssertTrue(session.openDeclaredScheme(url, open: { target, done in
            opened.append(target)
            done(false)
        }, registered: { _ in registrations += 1; return true }, schemes: ["zed"], agent: false,
            answer: { answers.append($0) }))
        XCTAssertEqual(opened, [url])
        XCTAssertEqual(answers, [false])
        XCTAssertEqual(registrations, 0)
        let journal = session.agent(#"{"op":"logs","since":0}"#)
        let entries = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(journal.utf8)) as? [String: Any])
        let lines = try XCTUnwrap(entries["lines"] as? [String])
        let messages = lines.map { $0.replacingOccurrences(of: #"^t=[^ ]+ "#, with: "", options: .regularExpression) }
        XCTAssertEqual(messages.filter { $0.hasPrefix("openURL zed:") }, [
            "openURL zed: opens the declared scheme",
            "openURL zed: not opened, no app registered for zed:",
        ], journal)
        for sentinel in sentinels { XCTAssertFalse(journal.contains(sentinel), journal) }

        XCTAssertTrue(session.openDeclaredScheme(url, open: { target, done in
            XCTAssertEqual(target, url)
            done(true)
        }, schemes: ["zed"], agent: false, answer: { answers.append($0) }))
        XCTAssertEqual(answers, [false, true])
        XCTAssertFalse(session.openDeclaredScheme(url, open: { _, _ in XCTFail("undeclared URL opened") },
            registered: { _ in XCTFail("undeclared URL checked"); return true }, schemes: [], agent: false,
            answer: { _ in XCTFail("undeclared URL answered") }))
    }

    func testAnAgentDeclaredSchemeOpenKeepsItsRequestedTarget() throws {
        for registered in [false, true] {
            let session = ExactApp.shared.makeSession()
            let phases = HostPhases.shared.on
            defer { session.destroy(); HostPhases.shared.on = phases }
            XCTAssertNil(session.boot(size: CGSize(width: 390, height: 844)).error)
            let url = try XCTUnwrap(URL(string: "zed://agentSentinel/" + String(repeating: "x", count: 220) + "?beyondTruncationSentinel"))
            let shown = String(url.absoluteString.prefix(200))
            var checked: [URL] = []
            var answers: [Bool] = []
            XCTAssertTrue(session.openDeclaredScheme(url, open: { _, _ in XCTFail("agent opened a URL") },
                registered: { checked.append($0); return registered }, schemes: ["zed"], agent: true,
                answer: { answers.append($0) }))
            XCTAssertEqual(checked, [url])
            XCTAssertEqual(answers, [registered])
            let journal = session.agent(#"{"op":"logs","since":0}"#)
            let entries = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(journal.utf8)) as? [String: Any])
            let lines = try XCTUnwrap(entries["lines"] as? [String])
            let messages = lines.map { $0.replacingOccurrences(of: #"^t=[^ ]+ "#, with: "", options: .regularExpression) }
            var expected = ["openURL zed: \(shown) (journaled, not opened under the agent)"]
            if !registered { expected.append("openURL zed: not opened, no app registered for zed: (\(shown))") }
            XCTAssertEqual(messages.filter { $0.hasPrefix("openURL zed:") }, expected, journal)
            XCTAssertFalse(journal.contains("beyondTruncationSentinel"), journal)
        }
    }
}
