// Compiled with Gamepad.swift by indices.test.mjs: an index that names no slot, from a request
// or from a drive's pad, answers or falls back rather than trapping. The registry is the
// drive's (`ExactPads.driven`), so no pad attached to the machine is read or moved.
import ExactPackage
import Foundation
import GameController

@main
private struct IndexTests {
    static func main() {
        var failures: [String] = []
        func check(_ what: String, _ ok: Bool, _ got: Any) { if !ok { failures.append("\(what): got \(got)") } }

        // A slot outside the table is not taken; the pad gets the lowest free one.
        let slots = ExactPads()
        let a = NSObject(), b = NSObject(), c = NSObject()
        check("a negative slot", slots.take(a, at: -1) == 0, slots.index(of: a) as Any)
        check("a slot past the most", slots.take(b, at: ExactPads.most) == 1, slots.index(of: b) as Any)
        check("a free slot", slots.take(c, at: 5) == 5, slots.index(of: c) as Any)
        for pad in [a, b, c] { slots.free(pad) }

        let pads = ExactPads(driven: true, injected: [
            ["index": -2.0, "id": "negative"],
            ["index": 1e20, "id": "huge"],
            ["index": 1.5, "id": "fraction"],
            ["id": "pressed", "pressed": [1e20, 0.0]],
        ])
        let context = ExactPackageContext(agent: false, session: "indices", changed: { _ in }, log: { _ in }, now: { 0 }, pads: pads)
        let module = GamepadModule(context: context)
        func ask(_ name: String, _ args: [String: Any]) -> [String: Any] {
            var answer: [String: Any] = ["error": "no answer"]
            module.later(name, args, preferred: nil) { answer = $0 }
            return answer
        }
        let list = ask("getGamepads", [:])
        let listed = (list["gamepads"] as? [[String: Any]] ?? []).map { "\($0["index"] ?? "") \($0["id"] ?? "")" }
        check("the drive's pads, each in the lowest free slot", listed == ["0 negative", "1 huge", "2 fraction", "3 pressed"], listed)
        check("the pressed pad is current", list["current"] as? Int == 3, list["current"] as Any)

        for index in [1e20, -1, 1.5, 7] as [Double] {
            for name in ["playEffect", "resetEffects", "setLight"] {
                var args: [String: Any] = ["index": index, "type": "dual-rumble", "duration": 10.0]
                if name == "setLight" { args["color"] = ["r": 255.0, "g": 0.0, "b": 0.0] }
                let answer = ask(name, args)
                check("\(name) at \(index)", answer["error"] as? String == "NotFoundError", answer)
            }
        }
        check("a reset without an index is the current pad's", ask("resetEffects", [:])["result"] as? String == "complete", "")
        check("a reset at a pad", ask("resetEffects", ["index": 2.0])["result"] as? String == "complete", "")

        // Fallback `GCController.input` standard mapping: FlipPad (no sticks) vs Siri Remote (no B).
        let flipButtons: [GCButtonElementName: GamepadElementReading] = [
            .a: GamepadElementReading(label: "A", symbol: "a.circle", pressed: true, touched: true, value: 1),
            .b: GamepadElementReading(label: "B", symbol: "b.circle", pressed: false, touched: false, value: 0),
            .menu: GamepadElementReading(label: "Menu", symbol: "line.3.horizontal.circle", pressed: true, touched: true, value: 1),
        ]
        let flip = gamepadStandardInput(
            button: { flipButtons[$0] },
            dpad: { $0 == .directionPad ? ((true, 1), (false, 0), (false, 0), (false, 0), 0, 1) : nil }
        )
        check("no-stick pad with A, B and dpad maps standard", flip != nil, flip as Any)
        check("standard element count is 17", flip?.elements.count == 17, flip?.elements.count as Any)
        check("button A reading preserved", flip?.elements[0]?.pressed == true && flip?.elements[0]?.touched == true && flip?.elements[0]?.symbol == "a.circle", flip?.elements[0] as Any)
        check("dpad up reading reports touched and symbol", flip?.elements[12]?.pressed == true && flip?.elements[12]?.touched == true && flip?.elements[12]?.value == 1 && flip?.elements[12]?.symbol == "dpad.up.fill", flip?.elements[12] as Any)
        check("absent thumbsticks at rest", flip?.axes == [0, 0, 0, 0], flip?.axes as Any)

        let flipRow = gamepadShape(
            index: 0, name: "8BitDo FlipPad", category: "MFi Gamepad", family: "generic",
            standard: flip, effects: [], light: false, injected: false, values: true, now: 42
        )
        check("public row reports mapping standard", flipRow["mapping"] as? String == "standard", flipRow["mapping"] as Any)
        let rowButtons = flipRow["buttons"] as? [[String: Any]] ?? []
        check("public row has 17 buttons", rowButtons.count == 17, rowButtons.count)
        check("public row dpad up pressed and touched", rowButtons[12]["pressed"] as? Bool == true && rowButtons[12]["touched"] as? Bool == true, rowButtons[12])
        let rowAxes = flipRow["axes"] as? [Double] ?? []
        check("public row absent axes are +0.0 without -0.0", rowAxes.count == 4 && rowAxes.allSatisfy { $0 == 0 && $0.sign == .plus }, rowAxes)
        let appleSymbols = (flipRow["apple"] as? [String: Any])?["symbols"] as? [String] ?? []
        check("public row dpad symbols populated", Array(appleSymbols[12...15]) == ["dpad.up.fill", "dpad.down.fill", "dpad.left.fill", "dpad.right.fill"], appleSymbols)
        check("public row timestamp populated", flipRow["timestamp"] as? Double == 42, flipRow["timestamp"] as Any)

        // Deterministic poll samples prevent hash-order invalidation on idle ticks.
        let sampleA = gamepadSample(for: flip)
        let sampleB = gamepadSample(for: flip)
        check("identical snapshots compare equal", sampleA != nil && sampleA == sampleB, sampleA as Any)

        let siriButtons: [GCButtonElementName: GamepadElementReading] = [
            .a: GamepadElementReading(label: "A", symbol: "a.circle", pressed: false, touched: false, value: 0),
            .x: GamepadElementReading(label: "X", symbol: "x.circle", pressed: false, touched: false, value: 0),
        ]
        let siri = gamepadStandardInput(
            button: { siriButtons[$0] },
            dpad: { $0 == .directionPad ? ((false, 0), (false, 0), (false, 0), (false, 0), 0, 0) : nil }
        )
        check("Siri Remote without B stays non-standard", siri == nil, siri as Any)
        let siriRow = gamepadShape(
            index: 1, name: "Siri Remote", category: "Siri Remote", family: "generic",
            standard: siri, effects: [], light: false, injected: false, values: true, now: 42
        )
        check("Siri Remote public row keeps empty mapping and null values",
              siriRow["mapping"] as? String == "" && siriRow["buttons"] is NSNull && siriRow["axes"] is NSNull && siriRow["timestamp"] is NSNull,
              siriRow)
        check("Siri Remote poll sample is nil", gamepadSample(for: siri) == nil, "")

        for failure in failures { print("FAIL: \(failure)") }
        print("gamepad indices: \(failures.count) failures")
        exit(failures.isEmpty ? 0 : 1)
    }
}
