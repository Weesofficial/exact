#if os(iOS)
import UIKit
import XCTest
@testable import ExactKit
@testable import ExactNavigation
@testable import ExactGroupedLists

/// A custom grouped row, its views carried into a list cell, drawn as a
/// standard cell beside it is (Harmony, 2026-10-21). UIKit, so a simulator
/// runs it.
final class GroupedCustomRowsIOSTests: GroupedListFixture {
    func testCustomRadioRowsKeepControlAndWholeRowActivation() throws {
        let path = try XCTUnwrap(ProcessInfo.processInfo.environment["EXACT_GROUPED_REVEAL_PLAN"])
        ExactGroupedLists.install()
        let session = ExactApp.shared.makeSession(label: "authored-radio-rows")
        defer { session.destroy(); window?.isHidden = true }
        let view = ExactView(session: session), root = UIViewController()
        guard let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene else {
            throw missing("scene", "native accessibility activation needs UIKit in a hosted app")
        }
        window = UIWindow(windowScene: scene)
        window.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        window.rootViewController = root
        window.makeKeyAndVisible()
        view.frame = root.view.bounds
        root.view.addSubview(view)
        XCTAssertNil(session.boot(plan: try Data(contentsOf: URL(fileURLWithPath: path)), size: view.bounds.size).error)
        view.layoutIfNeeded()
        let p = session.presenter
        func node(_ name: String) throws -> NodeView {
            try XCTUnwrap(p.views.values.first { $0.props["testId"] == name })
        }
        let row = try node("radio-height")
        let l = try XCTUnwrap(host(p).lists.values.first { $0.rows[row.id] != nil })
        var heard: [UInt32] = []
        let control = p.onControlValue
        p.onControlValue = { id, value, input, change in
            if input { heard.append(id) }
            control?(id, value, input, change)
        }
        let agent = Agent(session: session)
        for (rowName, controlName, label) in [("radio-height", "height-choice", "Height choice"),
                                               ("radio-ground", "ground-choice", "Explicit ground"),
                                               ("radio-nested", "nested-choice", "Nested choice")] {
            let row = try node(rowName), radio = try node(controlName)
            XCTAssertNil(agent.reveal(["id": Int(radio.id)])["error"])
            l.collection.layoutIfNeeded()
            let cell = try XCTUnwrap(l.cell(row.id) as? UICollectionViewListCell)
            XCTAssertTrue(l.rows[row.id]?.custom == true)
            XCTAssertTrue(row.superview === cell.contentView, "authored content is carried")
            XCTAssertTrue(cell.accessories.isEmpty, "a custom row keeps its own radio")
            XCTAssertFalse(radio.isHidden)
            XCTAssertFalse(radio.hiddenByHost)
            XCTAssertTrue(radio.isDescendant(of: cell.contentView))
            let native = try XCTUnwrap(p.controls.controls[radio.id])
            XCTAssertTrue(native.isAccessibilityElement)
            XCTAssertEqual(native.accessibilityLabel, label)
            XCTAssertFalse(native.accessibilityTraits.contains(.selected))
            let middle = radio.convert(CGPoint(x: radio.bounds.midX, y: radio.bounds.midY), to: window)
            let hit = try XCTUnwrap(window.hitTest(middle, with: nil))
            XCTAssertTrue(hit === radio || hit.isDescendant(of: radio), "the visible control receives the touch")
            let count = heard.count
            XCTAssertNil(agent.tap(["id": Int(radio.id)])["error"])
            XCTAssertEqual(Array(heard.dropFirst(count)), [radio.id], "one input per control tap")
            XCTAssertEqual(heard.last, radio.id, "the control's tap reaches its input handler")
            waitFor("the radio is checked") { radio.props["checked"] == "true" }
            XCTAssertFalse(radio.isHidden)
            XCTAssertTrue(cell.accessories.isEmpty, "checking adds no native cell accessory")
            if let control = p.controls.controls[radio.id] {
                XCTAssertTrue(control.accessibilityTraits.contains(.selected))
            }
        }
        func assertChoice(_ value: String, _ radio: NodeView) throws {
            waitFor("the bound radio is checked") { radio.props["checked"] == "true" }
            let state = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(session.agent(#"{"op":"state"}"#).utf8)) as? [String: Any])
            XCTAssertEqual((state["slots"] as? [String: Any])?["choice"] as? String, value)
            let control = try XCTUnwrap(p.controls.controls[radio.id])
            XCTAssertTrue(control.accessibilityTraits.contains(.selected))
            XCTAssertFalse(radio.isHidden)
        }
        for (targetName, rowName, value) in [("radio-height", "radio-height", "height"),
                                          ("radio-ground", "radio-ground", "ground"),
                                          ("radio-label", "radio-height", "height"),
                                          ("radio-ground-label", "radio-ground", "ground")] {
            let row = try node(rowName), radio = try node("\(value)-choice")
            XCTAssertNil(agent.reveal(["id": Int(row.id)])["error"])
            l.collection.layoutIfNeeded()
            let cell = try XCTUnwrap(l.cell(row.id) as? UICollectionViewListCell)
            let count = heard.count
            XCTAssertNil(agent.tap(["id": Int(try node(targetName).id)])["error"])
            XCTAssertEqual(Array(heard.dropFirst(count)), [radio.id], "one input per row or label tap")
            try assertChoice(value, radio)
            XCTAssertEqual(heard.last, radio.id)
            XCTAssertTrue(cell.accessories.isEmpty, "the carried control shows the selection")
        }
        XCTAssertEqual(heard.count, 7)
        XCTAssertEqual(try node("height-choice").props["checked"], "false")
        XCTAssertEqual(try node("nested-choice").props["checked"], "false")
        for value in ["height", "ground", "nested", "height"] {
            let radio = try node("\(value)-choice")
            XCTAssertNil(agent.reveal(["id": Int(radio.id)])["error"])
            let native = try XCTUnwrap(p.controls.controls[radio.id])
            let count = heard.count
            XCTAssertFalse(native.accessibilityTraits.contains(.selected))
            let activated = native.accessibilityActivate()
            XCTAssertTrue(activated)
            guard activated else { continue }
            waitFor("one input from accessibility activation") { heard.count > count }
            XCTAssertEqual(Array(heard.dropFirst(count)), [radio.id])
            try assertChoice(value, radio)
            XCTAssertTrue(native.accessibilityActivate(), "a checked choice accepts activation")
            XCTAssertEqual(heard.count, count + 1, "a checked choice sends no second input")
            XCTAssertEqual(native.accessibilityLabel, value == "ground" ? "Explicit ground" : "\(value.capitalized) choice")
        }
        let height = try node("height-choice"), label = try node("radio-label")
        let native = try XCTUnwrap(p.controls.controls[height.id])
        p.apply(wireBatch([["op": "props", "id": label.id, "set": ["text": "Updated height"]]]))
        XCTAssertEqual(native.accessibilityLabel, "Updated height", "the row's name follows its text")
        p.apply(wireBatch([["op": "props", "id": height.id, "set": ["accessibilityLabel": "Explicit height"]]]))
        XCTAssertEqual(native.accessibilityLabel, "Explicit height")
        p.apply(wireBatch([["op": "props", "id": height.id, "clear": ["accessibilityLabel"]]]))
        XCTAssertEqual(native.accessibilityLabel, "Updated height", "clearing an explicit label restores the row name")
    }

    /// A custom row first, a standard row of the same symbol after it.
    func customFirst() -> GroupedListModel {
        GroupedListModel(style: "inset-grouped", sections: [
            .init(view: 2, header: nil, footer: nil, rows: [
                Row(view: 21, custom: true, pressable: true),
                Row(view: 10, symbol: "person.circle", title: "Profile", accessory: "disclosure", pressable: true),
                Row(view: 11, title: "Notifications", secondary: "On", accessory: "disclosure", pressable: true),
            ]),
        ])
    }

    func testCarriedLabelsSpeakAsOneCell() throws {
        var title: String? = "First and last"
        var value = "$20"
        let p = presenter {
            GroupedListModel(style: "inset-grouped", sections: [
                .init(view: 2, header: nil, footer: nil, rows: [
                    Row(view: 21, custom: true, title: title, secondary: value),
                    Row(view: 10, custom: title == nil, title: title, secondary: value),
                ]),
            ])
        }
        p.apply(wireBatch([
            ["op": "props", "id": 21, "set": ["groupedPlainLabel": "true"]],
            ["op": "create", "id": 30, "kind": "view"],
            ["op": "create", "id": 31, "kind": "text", "props": ["text": "First   and    last"]],
            ["op": "create", "id": 32, "kind": "text", "props": ["text": "$20"]],
            ["op": "create", "id": 33, "kind": "image", "props": ["accessibilityLabel": "Favourite"]],
            ["op": "children", "id": 30, "ids": [33, 31, 32]],
            ["op": "children", "id": 21, "ids": [30]],
        ]))
        let carried = try cell(p, 21), standard = try cell(p, 10)
        XCTAssertTrue(p.views[21]?.superview === carried.contentView)
        XCTAssertTrue(standard.contentConfiguration is UIListContentConfiguration)
        XCTAssertTrue(carried.isAccessibilityElement)
        XCTAssertEqual(standard.accessibilityLabel, "First and last, $20")
        XCTAssertEqual(carried.accessibilityLabel, standard.accessibilityLabel)
        value = "$21"
        p.apply(wireBatch([["op": "props", "id": 32, "set": ["text": "$21"]]]))
        XCTAssertEqual(carried.accessibilityLabel, "First and last, $21")
        title = nil
        p.apply(wireBatch([["op": "props", "id": 31, "set": ["text": ""]]]))
        XCTAssertFalse(carried.isAccessibilityElement)
        XCTAssertNil(carried.accessibilityLabel)
        XCTAssertTrue(try XCTUnwrap(p.views[33]).isAccessibilityElement)
        p.apply(wireBatch([["op": "props", "id": 33, "set": ["accessibilityElementsHidden": "true"]]]))
        XCTAssertTrue(try XCTUnwrap(p.views[33]).accessibilityElementsHidden)
    }

    func testACustomRowsSymbolIsAListCellsImageAndItsLineStartsUnderItsContent() throws {
        let p = presenter { self.customFirst() }
        // The fixture's 17-point symbol and offsets are the default text size's
        window.traitOverrides.preferredContentSizeCategory = .large
        window.layoutIfNeeded() // traits reach the views at layout
        let l = try list(p)
        l.collection.layoutIfNeeded()
        // Read the card's width and UIKit's cell margins, which the device decides
        let card = try cell(p, 10).bounds.width, margins = try XCTUnwrap(l.margins()), left = margins.cellLeft, right = margins.cellRight
        // The kernel's boxes for a row of a leading symbol (the sheet's 24 by 20, at the left margin), its content 40
        // points from the symbol's leading edge to the right margin, and its chevron at the right margin.
        p.apply(wireBatch([
            ["op": "create", "id": 30, "kind": "image", "props": ["imageSource": "symbol:person", "symbolName": "person.circle"], "style": ["font_size": 17.0, "object_fit": "contain"]],
            ["op": "create", "id": 31, "kind": "image", "props": ["imageSource": "symbol:forward-chevron", "symbolName": "chevron.forward"], "style": ["font_size": 17.0]],
            ["op": "children", "id": 21, "ids": [30, 31]],
            ["op": "frame", "id": 21, "x": 0.0, "y": 0.0, "w": Double(card), "h": 61.0],
            ["op": "frame", "id": 30, "x": Double(left), "y": 20.5, "w": 24.0, "h": 20.0],
            ["op": "frame", "id": 31, "x": Double(card - right - 10), "y": 23.0, "w": 10.0, "h": 14.0],
        ]))
        let row = try XCTUnwrap(p.views[21]), leaf = try XCTUnwrap(p.views[30])
        row.kernelContentBox = CGRect(x: left + 40, y: 0, width: card - right - (left + 40), height: 61)
        // The next batch carries the row again, which notes its line and lays
        // the list out again for it.
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "custom"]]]))
        l.collection.layoutIfNeeded()
        let custom = try cell(p, 21), standard = try cell(p, 10)
        XCTAssertTrue(row.superview === custom.contentView)
        XCTAssertTrue(leaf.listSymbol, "the first child, a symbol")
        XCTAssertFalse(try XCTUnwrap(p.views[31]).listSymbol, "an accessory's chevron is no leading symbol")
        // UIKit draws a cell's image at the large scale of the body's size at
        // the default text size (its `preferredSymbolConfiguration`), at its
        // own size, centred.
        func images(_ v: UIView) -> [UIImageView] { (v as? UIImageView).map { [$0] } ?? v.subviews.flatMap(images) }
        let theirs = try XCTUnwrap(images(standard.contentView).first { $0.frame.width > 20 })
        let ours = try XCTUnwrap(leaf.symbolView)
        let drawn = try XCTUnwrap(ours.image).size
        XCTAssertEqual(drawn.width, theirs.bounds.width, accuracy: 0.5, "the symbol as wide as the standard row's")
        XCTAssertEqual(drawn.height, theirs.bounds.height, accuracy: 0.5, "and as tall")
        XCTAssertEqual(ours.bounds.width, drawn.width, accuracy: 0.5, "its view its own size, so drawn unscaled")
        XCTAssertEqual(ours.bounds.height, drawn.height, accuracy: 0.5)
        XCTAssertFalse(leaf.bounds.contains(ours.frame), "the symbol overhangs the sheet's box")
        XCTAssertTrue(ours.superview === leaf && !leaf.clipsToBounds && leaf.layer.mask == nil, "and nothing trims it to that box")
        XCTAssertEqual(ours.convert(ours.bounds, to: custom).midX, theirs.convert(theirs.bounds, to: standard).midX, accuracy: 0.5,
                       "centred where the standard row's is")
        // The line under the custom row starts under its content, where the
        // standard row's starts under its text.
        func lines(_ v: UIView) -> [UIView] { (String(describing: type(of: v)).contains("Separator") ? [v] : []) + v.subviews.flatMap(lines) }
        let found = lines(l.collection).map { $0.convert($0.bounds, to: l.collection) }
        let under = { (cell: UICollectionViewCell) -> CGRect? in
            let frame = cell.convert(cell.bounds, to: l.collection)
            return found.first { abs($0.maxY - frame.maxY) < 1.5 }.map { $0.offsetBy(dx: -frame.minX, dy: 0) }
        }
        let mine = try XCTUnwrap(under(custom), "a line under the custom row")
        let theirLine = try XCTUnwrap(under(standard), "a line under the standard row")
        XCTAssertEqual(mine.minX, left + 40, accuracy: 0.5, "under its content")
        XCTAssertEqual(mine.minX, theirLine.minX, accuracy: 0.5, "as the standard row's")
        // Its content moves in a batch that keeps its height: the line follows.
        row.kernelContentBox = CGRect(x: left, y: 0, width: card - right - left, height: 61)
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "moved"]]]))
        l.collection.layoutIfNeeded()
        let moved = lines(l.collection).map { $0.convert($0.bounds, to: l.collection) }
        let frame = custom.convert(custom.bounds, to: l.collection)
        let line = try XCTUnwrap(moved.first { abs($0.maxY - frame.maxY) < 1.5 })
        XCTAssertEqual(line.minX - frame.minX, left, accuracy: 0.5, "the line where the content now starts")
    }

    /// A carried row's leading symbol laid out again in the same box leaves its image view's geometry as it was:
    /// a fling lays out again each row it carries into a cell or takes home (`symbolGeometryChanges`).
    func testACarriedRowsSymbolLaidOutAgainLeavesItsViewWhereItIs() throws {
        let p = presenter { self.customFirst() }
        p.apply(wireBatch([
            ["op": "create", "id": 30, "kind": "image", "props": ["imageSource": "symbol:person", "symbolName": "person.circle"], "style": ["font_size": 17.0, "object_fit": "contain"]],
            ["op": "children", "id": 21, "ids": [30]],
            ["op": "frame", "id": 21, "x": 0.0, "y": 0.0, "w": 370.0, "h": 61.0],
            ["op": "frame", "id": 30, "x": 16.0, "y": 20.5, "w": 24.0, "h": 20.0],
        ]))
        let row = try XCTUnwrap(p.views[21]), leaf = try XCTUnwrap(p.views[30])
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "custom"]]]))
        try list(p).collection.layoutIfNeeded()
        XCTAssertTrue(row.superview === (try cell(p, 21)).contentView, "the row is carried into its cell")
        XCTAssertTrue(leaf.listSymbol, "its first child is its leading symbol")
        let view = try XCTUnwrap(leaf.symbolView)
        // At its own size, centred in its box, as UIKit draws a standard cell's image
        func assertPlaced(_ step: String) {
            let box = leaf.contentBox()
            XCTAssertNotNil(view.image, step)
            XCTAssertFalse(view.frame.isEmpty, "\(step): the symbol is placed")
            XCTAssertEqual(view.frame.size, view.image?.size ?? .zero, "\(step): at the symbol's own size")
            XCTAssertNotEqual(view.frame.size, box.size, "\(step): not at its box's")
            XCTAssertEqual(view.frame.midX, box.midX, accuracy: 0.001, "\(step): centred in its box")
            XCTAssertEqual(view.frame.midY, box.midY, accuracy: 0.001, step)
        }
        assertPlaced("carried")
        let resized = symbolGeometryChanges(of: view) {
            p.apply(wireBatch([["op": "frame", "id": 30, "x": 16.0, "y": 19.5, "w": 26.0, "h": 22.0]]))
            leaf.layoutIfNeeded()
        }
        assertPlaced("in a new box")
        XCTAssertTrue(resized.contains { $0.hasPrefix("position") }, "a new box moves the symbol's view: \(resized)")
        XCTAssertTrue(leaf.listSymbol)
        let moves = symbolGeometryChanges(of: view) {
            leaf.setNeedsLayout()
            leaf.layoutIfNeeded()
        }
        assertPlaced("laid out again")
        XCTAssertEqual(moves, [], "laid out again in the same box, the symbol's view stays where it is")
    }

    /// A leading symbol stands at the row's inset, its content's edge, and the
    /// line starts at the text after it, as UIKit's does beside a cell's image;
    /// an accessory after the symbol is no text.
    func testTheLineStartsAtTheTextAfterALeadingSymbol() throws {
        let p = presenter { self.customFirst() }
        p.apply(wireBatch([
            ["op": "create", "id": 30, "kind": "image", "props": ["imageSource": "symbol:person", "symbolName": "person.circle"], "style": ["font_size": 17.0, "object_fit": "contain"]],
            ["op": "create", "id": 32, "kind": "text", "props": ["text": "Profile"]],
            ["op": "create", "id": 31, "kind": "image", "props": ["imageSource": "symbol:forward-chevron", "symbolName": "chevron.forward"], "style": ["font_size": 17.0]],
            ["op": "children", "id": 21, "ids": [30, 32, 31]],
            ["op": "frame", "id": 21, "x": 0.0, "y": 0.0, "w": 370.0, "h": 61.0],
            ["op": "frame", "id": 30, "x": 16.0, "y": 20.5, "w": 24.0, "h": 20.0],
            ["op": "frame", "id": 32, "x": 55.0, "y": 21.0, "w": 200.0, "h": 19.0],
            ["op": "frame", "id": 31, "x": 344.0, "y": 23.0, "w": 10.0, "h": 14.0],
        ]))
        let row = try XCTUnwrap(p.views[21])
        row.kernelContentBox = CGRect(x: 16, y: 0, width: 338, height: 61)
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "custom"]]]))
        XCTAssertEqual(try XCTUnwrap(try list(p).lineStart(21)), 55, accuracy: 0.5, "at the text, past the symbol")
        p.apply(wireBatch([["op": "children", "id": 21, "ids": [30, 31]]]))
        XCTAssertEqual(try XCTUnwrap(try list(p).lineStart(21)), 16, accuracy: 0.5, "a chevron is no text: the content's edge")
    }

    /// Right to left the kernel mirrors the row's insets, and the line starts
    /// past its symbol from the right; a row the model drops takes its mark
    /// with it.
    func testRightToLeftTheLineIsTheKernelsAndADroppedRowTakesItsMark() throws {
        var dropped = false
        let p = presenter(style: ["direction": "rtl"]) { dropped ? GroupedListModel(style: "inset-grouped", sections: [.init(view: 2, header: nil, footer: nil, rows: [
            Row(view: 10, symbol: "person.circle", title: "Profile", accessory: "disclosure", pressable: true),
        ])]) : self.customFirst() }
        p.apply(wireBatch([
            ["op": "create", "id": 30, "kind": "image", "props": ["imageSource": "symbol:person", "symbolName": "person.circle"], "style": ["font_size": 17.0, "object_fit": "contain"]],
            ["op": "children", "id": 21, "ids": [30]],
            ["op": "frame", "id": 21, "x": 0.0, "y": 0.0, "w": 370.0, "h": 61.0],
            ["op": "frame", "id": 30, "x": 330.0, "y": 20.5, "w": 24.0, "h": 20.0],
        ]))
        let row = try XCTUnwrap(p.views[21]), image = try XCTUnwrap(p.views[30])
        row.kernelContentBox = CGRect(x: 16, y: 0, width: 298, height: 61)
        let l = try list(p)
        XCTAssertEqual(l.collection.effectiveUserInterfaceLayoutDirection, .rightToLeft, "the list's direction")
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "custom"]]]))
        l.collection.collectionViewLayout.invalidateLayout()
        l.collection.layoutIfNeeded()
        // Where UIKit draws it is not read here: this fixture's window has no
        // scene, and the list layout's environment stays left to right in it.
        XCTAssertEqual(try XCTUnwrap(try list(p).lineStart(21)), 56, accuracy: 0.5, "from the right, past the symbol")
        XCTAssertTrue(image.listSymbol)
        dropped = true
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "dropped"]]]))
        XCTAssertFalse(image.listSymbol, "the row the model dropped takes its mark")
    }

    /// An image its author sized or fitted is left as laid out, and a mark
    /// goes with the list.
    func testAnAuthoredImageIsLeftAsLaidOutAndAMarkGoesWithTheList() throws {
        let p = presenter { self.customFirst() }
        p.apply(wireBatch([
            ["op": "create", "id": 30, "kind": "image", "props": ["imageSource": "symbol:person", "symbolName": "person.circle"], "style": ["font_size": 17.0, "object_fit": "cover"]],
            ["op": "children", "id": 21, "ids": [30]],
            ["op": "frame", "id": 30, "x": 16.0, "y": 20.5, "w": 24.0, "h": 20.0],
        ]))
        let image = try XCTUnwrap(p.views[30])
        XCTAssertFalse(image.listSymbol, "its author's fit")
        p.apply(wireBatch([["op": "style", "id": 30, "style": ["font_size": 17.0, "object_fit": "contain", "written": ["width", "height"]]],
                           ["op": "frame", "id": 30, "x": 16.0, "y": 14.0, "w": 32.0, "h": 32.0]]))
        XCTAssertFalse(image.listSymbol, "its author's size")
        // The sheet's slot, at whatever size its ramps give it.
        p.apply(wireBatch([["op": "style", "id": 30, "style": ["font_size": 17.0, "object_fit": "contain"]],
                           ["op": "frame", "id": 30, "x": 16.0, "y": 16.5, "w": 32.11, "h": 26.76]]))
        XCTAssertTrue(image.listSymbol, "the sheet's slot")
        // A fit its author wrote, even the sheet's own value, is theirs.
        p.apply(wireBatch([["op": "style", "id": 30, "style": ["font_size": 17.0, "object_fit": "contain", "written": ["object_fit"]]]]))
        XCTAssertFalse(image.listSymbol, "its author's contain")
        p.apply(wireBatch([["op": "style", "id": 30, "style": ["font_size": 17.0, "object_fit": "contain"]]]))
        XCTAssertTrue(image.listSymbol)
        // At an accessibility size too, drawn at UIKit's smaller size there.
        window.traitOverrides.preferredContentSizeCategory = .accessibilityLarge
        window.layoutIfNeeded() // traits reach the views at layout
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "large"]]]))
        XCTAssertTrue(image.listSymbol, "an accessibility size")
        let base = UIImage.SymbolConfiguration(pointSize: 33)
        XCTAssertEqual(image.symbolShape(base), base.applying(UIImage.SymbolConfiguration(pointSize: 25.14)).applying(UIImage.SymbolConfiguration(scale: .large)))
        window.traitOverrides.preferredContentSizeCategory = .extraExtraExtraLarge
        window.layoutIfNeeded()
        p.apply(wireBatch([["op": "props", "id": 21, "set": ["testId": "xxxl"]]]))
        XCTAssertTrue(image.listSymbol, "the largest size short of them")
        host(p).lists[1]?.remove()
        XCTAssertFalse(image.listSymbol, "gone with the list")
    }

    /// A cell UIKit gives to another custom row takes that row's height,
    /// which is no resize: the layout already knows each row's height. When
    /// it was one, two cells handed back and forth between rows of two
    /// heights at a long list's bottom edge laid the list out again on every
    /// turn, and Hackers' feed spun a core at rest (LLP 1141.001 D13).
    func testACellTakingAnotherRowsHeightLaysNothingOutAgain() throws {
        let p = presenter {
            var m = self.model()
            m.sections[0].header = nil
            m.sections[0].footer = nil
            m.sections[0].rows[0] = Row(view: 10, custom: true, pressable: true)
            m.sections[0].rows[1] = Row(view: 11, custom: true, pressable: true)
            return m
        }
        p.apply(wireBatch([["op": "frame", "id": 10, "x": 16.0, "y": 0.0, "w": 354.0, "h": 85.0],
                           ["op": "frame", "id": 11, "x": 16.0, "y": 85.0, "w": 354.0, "h": 79.0]]))
        let l = try list(p)
        // (Not `cell`: its XCTUnwrap records a failure while a cell is on its way.)
        let listCell = { (id: UInt32) -> UICollectionViewListCell? in l.collection.layoutIfNeeded(); return l.cell(id) as? UICollectionViewListCell }
        waitFor("the cells take their rows' heights and the list is laid out") {
            [10, 11].map { (listCell($0) as? GroupedCell)?.height } == [85, 79] && !l.resized
        }
        let a = try XCTUnwrap(try cell(p, 10) as? GroupedCell), b = try XCTUnwrap(try cell(p, 11) as? GroupedCell)
        let pathA = try XCTUnwrap(l.collection.indexPath(for: a)), pathB = try XCTUnwrap(l.collection.indexPath(for: b))
        // UIKit shows each cell for the other's row, then gives them back.
        l.collectionView(l.collection, willDisplay: a, forItemAt: pathB)
        l.collectionView(l.collection, willDisplay: b, forItemAt: pathA)
        XCTAssertTrue(try XCTUnwrap(p.views[11]).superview === a.contentView)
        XCTAssertEqual(a.height, 79, "the cell takes its new row's height")
        XCTAssertFalse(l.resized, "which the layout already has")
        l.collectionView(l.collection, willDisplay: a, forItemAt: pathA)
        l.collectionView(l.collection, willDisplay: b, forItemAt: pathB)
        XCTAssertFalse(l.resized)
        // A row whose own height changes still lays the list out again.
        p.apply(wireBatch([["op": "frame", "id": 11, "x": 16.0, "y": 85.0, "w": 354.0, "h": 120.0]]))
        waitFor("row 11's cell grows to 120") { listCell(11).map { abs($0.bounds.height - 120) <= 0.5 } ?? false }
    }

    /// A row inserted at the top of a list of custom rows: the shown rows
    /// stay in their cells through the batch, as a collection view's cells
    /// do under an insert, and go home in the order the batch gave them.
    func testARowInsertedAboveCustomRowsLeavesTheShownOnesInTheirCells() throws {
        var inserted = false
        let p = presenter {
            var m = self.model()
            m.sections[0].rows[0] = Row(view: 10, custom: true, pressable: true)
            m.sections[0].rows[1] = Row(view: 11, custom: true, pressable: true)
            if inserted { m.sections[0].rows.insert(Row(view: 14, custom: true, pressable: true), at: 0) }
            return m
        }
        p.apply(wireBatch([["op": "frame", "id": 10, "x": 16.0, "y": 0.0, "w": 354.0, "h": 85.0],
                           ["op": "frame", "id": 11, "x": 16.0, "y": 85.0, "w": 354.0, "h": 79.0]]))
        let l = try list(p)
        let a = try cell(p, 10), row = try XCTUnwrap(p.views[10])
        XCTAssertTrue(row.superview === a.contentView)
        inserted = true
        let insert = wireBatch([
            ["op": "create", "id": 14, "kind": "button", "props": ["testId": "row14"], "handlers": ["press"], "style": [:]],
            ["op": "children", "id": 4, "ids": [14, 10, 11, 12]],
            ["op": "frame", "id": 14, "x": 16.0, "y": 0.0, "w": 354.0, "h": 70.0],
            ["op": "frame", "id": 10, "x": 16.0, "y": 70.0, "w": 354.0, "h": 85.0],
            ["op": "frame", "id": 11, "x": 16.0, "y": 155.0, "w": 354.0, "h": 79.0],
        ])
        host(p).prepare(insert.ops)
        XCTAssertTrue(row.superview === a.contentView, "a frame and its parent's children leave it in its cell")
        p.apply(insert)
        XCTAssertTrue(row.superview === a.contentView, "nor did the batch move it")
        XCTAssertEqual(row.frame.minY, 0, "at its cell's top")
        XCTAssertTrue(try XCTUnwrap(p.views[14]).superview === (try cell(p, 14)).contentView, "the new row in its own cell")
        // Home, each is where the batch put it, in its order.
        l.restore()
        let group = try XCTUnwrap(p.views[4]).container
        XCTAssertEqual(group.subviews.compactMap { ($0 as? NodeView)?.id }, [14, 10, 11, 12])
        XCTAssertEqual(row.frame.minY, 70, "and its box")
        // A prop on the row itself takes it home alone for the batch.
        p.apply(wireBatch([["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 402.0, "h": 874.0]]))
        let b = try cell(p, 11)
        host(p).prepare(wireBatch([["op": "props", "id": 10, "set": ["testId": "first"]]]).ops)
        XCTAssertTrue(row.superview === group, "the row read at home")
        XCTAssertTrue(try XCTUnwrap(p.views[11]).superview === b.contentView, "its neighbour still in its cell")
    }

    /// A swipe row inserted while a sheet is up (r25's contacts: the
    /// contact its form saves) offers its actions once the sheet closes.
    /// The sheet made it inert as it was mounted, and the batches after
    /// change nothing in it, so its row keeps what it read then: only the
    /// row's own `inert` may take its actions away.
    func testASwipeRowInsertedUnderASheetSwipesOnceItCloses() throws {
        var rows = [Row(view: 30, title: "Plain")]
        ExactGroupedLists.install()
        let p = Presenter()
        host(p).model = { $0 == 1 ? GroupedListModel(sections: [.init(view: 2, header: nil, footer: nil, rows: rows)]) : nil }
        let scene = UIApplication.shared.connectedScenes.first as? UIWindowScene
        let screen = scene.map { UIWindow(windowScene: $0) } ?? UIWindow()
        screen.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        let owner = UIViewController(), background = UIViewController()
        screen.rootViewController = owner
        screen.makeKeyAndVisible()
        window = screen
        addTeardownBlock { owner.presentedViewController?.dismiss(animated: false); screen.isHidden = true }
        p.viewport.frame = owner.view.bounds
        owner.view.addSubview(p.viewport)
        owner.addChild(background)
        background.view.frame = owner.view.bounds
        owner.view.addSubview(background.view)
        background.didMove(toParent: owner)
        p.apply(wireBatch([
            ["op": "create", "id": 1, "kind": "list", "props": ["listStyle": "inset-grouped"], "style": ["overflow_y": "scroll"]],
            ["op": "create", "id": 2, "kind": "view", "props": ["semanticTag": "section"], "style": [:]],
            ["op": "create", "id": 4, "kind": "view", "props": [:], "style": [:]],
            ["op": "create", "id": 30, "kind": "view", "props": [:], "style": [:]],
            ["op": "create", "id": 90, "kind": "view", "props": ["navigationPresentation": "modal"], "style": [:]],
            ["op": "children", "id": 1, "ids": [2]], ["op": "children", "id": 2, "ids": [4]], ["op": "children", "id": 4, "ids": [30]],
            ["op": "roots", "ids": [1]],
            ["op": "frame", "id": 1, "x": 0.0, "y": 0.0, "w": 402.0, "h": 874.0],
            ["op": "frame", "id": 30, "x": 16.0, "y": 0.0, "w": 354.0, "h": 52.0],
        ]))
        background.view.addSubview(try XCTUnwrap(p.views[1]))
        p.modalHost.present(try XCTUnwrap(p.views[90]), navigation: UIViewController(), from: background, preceding: nil, owner: owner)
        XCTAssertTrue(try XCTUnwrap(p.views[1]).inert, "the sheet makes the list inert")

        rows.insert(Row(view: 21, custom: true), at: 0)
        p.apply(wireBatch([
            ["op": "create", "id": 21, "kind": "view", "props": ["swipeContent": "body", "swipeTrailing": "delete"],
             "style": ["overflow_x": "scroll", "overflow_y": "hidden"]],
            ["op": "create", "id": 22, "kind": "view", "props": ["id": "body"], "style": [:]],
            ["op": "create", "id": 23, "kind": "button", "props": ["id": "delete", "accessibilityLabel": "Delete", "destructive": "true"],
             "handlers": ["press"], "style": [:]],
            ["op": "children", "id": 4, "ids": [21, 30]], ["op": "children", "id": 21, "ids": [22, 23]],
            ["op": "frame", "id": 21, "x": 16.0, "y": 0.0, "w": 386.0, "h": 52.0],
            ["op": "frame", "id": 22, "x": 0.0, "y": 0.0, "w": 370.0, "h": 52.0],
            ["op": "frame", "id": 23, "x": 370.0, "y": 0.0, "w": 60.0, "h": 52.0],
            ["op": "frame", "id": 30, "x": 16.0, "y": 52.0, "w": 354.0, "h": 52.0],
        ]))
        p.modalHost.closeTop(animated: false)
        XCTAssertFalse(try XCTUnwrap(p.views[21]).inert, "the sheet closed")
        // A batch that changes nothing in the row keeps it as it is.
        p.apply(wireBatch([["op": "props", "id": 4, "set": ["testId": "rows"], "clear": [String]()]]))
        let trailing = try list(p).swipeActions(at: IndexPath(item: 0, section: 0), leading: false)
        XCTAssertEqual(trailing?.actions.count, 1, "its Delete, as the rows that were there before the sheet")
        // Its cell, configured under the sheet, takes a tap and is an element
        // (r28's expenses: a saved expense neither opened nor was read until relaunch).
        try list(p).collection.layoutIfNeeded()
        let cell = try XCTUnwrap(list(p).cell(21))
        XCTAssertTrue(cell.isUserInteractionEnabled, "a tap reaches it")
        XCTAssertFalse(cell.accessibilityElementsHidden, "VoiceOver reads it")
    }
}
#endif
