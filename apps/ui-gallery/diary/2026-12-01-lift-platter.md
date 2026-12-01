surfaces: iOS (iPhone Duo simulator, iOS 27.1; iPad simulator, iOS 27.0)
agent: Claude (Opus 5.5)
task: Lift a tile with no background on a padded platter with continuous corners, without moving the page's layout.

### Rough

A tile of photos above a name, with no fill or radius of its own, lifted for its drag as a tight square rectangle, and nothing an author could write changed that short of padding the tile, which moves the layout. UIKit takes any outline for a lift and a ground to fill it, but Exact lifted a node only in its own outline.

### Lean in

`-exact-lift-shape="inset(-12px round 20px)"` lifts the tile on a platter 12 points past each edge with 20-point corners, concentric with its photos' 8; the page doesn't move. The drag page's three new tiles show it: four photos, one photo with a menu (the drag and the menu share the platter), and a filled card whose fill spreads under its platter.

### Needed

- an outline for a node's lift past its box: provided by `-exact-lift-shape` (LLP 1077 D20, LLP 1094.000 D4)
- a ground for that platter: provided by `-exact-lift-background`, UIKit's own where the tile has no fill

### Checkpoints

- finding what UIKit draws for an outline past the view: smooth (a hand-built probe, held and filmed by XCUITest: the platter shows at its padded size from the lift's first frame)
- choosing the ground: rough (UIKit's default ground boxed light text and symbols in white, so a node's own outline keeps the drag's clear ground and only a platter takes UIKit's)
