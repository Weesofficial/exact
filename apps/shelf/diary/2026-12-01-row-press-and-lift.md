surfaces: ios
agent: Claude Code, Claude Opus 5.5
task: a Library row's long press lifted a rectangle cut off at the row's edge, and its press showed no highlight, unlike a hand-built UIKit list on the folded iPhone Duo

### Rough
A book row showed no gray when pressed, tapped or held. Its swipe to remove moves the row's content into a one-row UIKit table while a finger is on it, and Exact's painted rows then could not find the row's press.

A long press lifted the row's own box, which ends short of the side strip, while UIKit's list lifts the whole cell, under the strip too. UIKit's preview stands in for the pressed view from the press's start and draws only what that view holds, so the gray drawn under the row never showed in it.

Swiping back from a book, the selected row's gray stopped short of the strip. While the book screen covers the list, the list's scroll view gives its reach under the strip back, and the gray was laid out from that narrower scroll view.

### Lean in
Exact's painted rows now find a swipe row's press wherever its content is, draw the gray across the list's scroll view, which reaches under the strip, and keep a copy of the gray inside the row while the press holds, so UIKit's preview shows it. A covered list's selected row keeps its gray's width for the swipe back.

A row's menu lifts the row's own box, which UIKit rounds as it lifts it. A `UICollectionView` list lifts its whole cell, with the part under the side strip as empty room in the platter; Shelf leaves that part out.
