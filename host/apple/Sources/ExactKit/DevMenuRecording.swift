// Record Frames, the developer menu's command on iOS, tvOS and macOS (LLP 1079 D3): each platform's menu
// (DevMenuIOS.swift, DevMenuMac.swift) shows it and calls here.

#if os(iOS) || os(tvOS) || os(macOS)
import Foundation

extension DevMenu {
    /// Stop the recording that runs now, the menu's or the app's, and say where its trace went, or start one, and
    /// say so when it cannot start.
    static func toggleRecording(_ session: ExactSession) {
        if session.recordsFrames {
            session.recordFrames(false)
            showTrace(session.lastRecordedTrace, failure: "Not saved: the session's journal says why.")
        } else {
            session.recordFrames(true)
            if !session.recordsFrames { showTrace(nil, failure: "Not started: the session's journal says why.") }
        }
    }
}
#endif
