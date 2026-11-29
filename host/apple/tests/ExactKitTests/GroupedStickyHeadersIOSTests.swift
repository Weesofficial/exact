#if os(iOS)
import UIKit
import XCTest
@testable import ExactGroupedLists
@testable import ExactKit

/// A section header its author made sticky (`position: sticky`) stays at the list's top while its section's rows scroll
/// under it, as UIKit pins a hand-built list's header (`pinToVisibleBounds`); unsaid, it scrolls away with them, as an
/// inset grouped list's does by UIKit's default.
final class GroupedStickyHeadersIOSTests: GroupedListFixture {
    func testAStickyHeaderStaysAtTheListsTopAsItsRowsScroll() throws {
        func header(sticky: Bool) throws -> (top: CGFloat, header: CGRect) {
            let p = presenter(height: 180) {
                var m = self.model()
                m.sections[0].headerSticky = sticky
                return m
            }
            let collection = try list(p).collection
            collection.layoutIfNeeded()
            collection.setContentOffset(CGPoint(x: 0, y: collection.contentOffset.y + 60), animated: false)
            collection.layoutIfNeeded()
            let header = try XCTUnwrap(collection.collectionViewLayout.layoutAttributesForSupplementaryView(
                ofKind: UICollectionView.elementKindSectionHeader, at: IndexPath(item: 0, section: 0))).frame
            return (collection.contentOffset.y + collection.adjustedContentInset.top, header)
        }
        let pinned = try header(sticky: true)
        XCTAssertEqual(pinned.header.minY, pinned.top, accuracy: 0.5, "pinned at the list's top: \(pinned)")
        let unsaid = try header(sticky: false)
        XCTAssertLessThan(unsaid.header.minY, unsaid.top - 1, "scrolled away with its rows: \(unsaid)")
    }
}
#endif
