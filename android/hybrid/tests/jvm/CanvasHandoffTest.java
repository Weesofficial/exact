package exact.android;

import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Canvas;
import android.graphics.RenderNode;
import android.view.MotionEvent;
import android.view.VelocityTracker;
import android.view.accessibility.AccessibilityNodeInfo;
import android.widget.OverScroller;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import kotlin.Unit;
import static android.view.MotionEvent.*;
import static exact.android.SceneKt.*;

// Exercise hit testing, gesture arbitration, scroll reports and release on the production canvas.
final class CanvasHandoffTest {
    private static final class ScrollContext extends Context implements OverScroller.Frames {
        boolean halfway;
        public boolean halfway() { return halfway; }
    }

    private final ScrollContext context = new ScrollContext();
    private final SceneState scene = new SceneState();
    private final SceneNode list = new SceneNode(3);
    private final ExactCanvasView canvas;
    private final List<Float> reports = new ArrayList<>();
    private final List<Float> moves = new ArrayList<>();
    private final List<Integer> commits = new ArrayList<>();
    private final List<String> presses = new ArrayList<>();
    private long time;

    private CanvasHandoffTest() {
        this(true);
    }

    private CanvasHandoffTest(boolean sheetGesture) {
        context.getResources().getDisplayMetrics().density = 1f;
        var sheet = new SceneNode(1);
        sheet.setWidth(400);
        sheet.setHeight(700);
        sheet.setChildren(new int[]{3});
        if (sheetGesture) sheet.setGestureSpec("pan scroll=handoff");
        list.setParentId(1);
        list.setKind(KIND_SCROLL);
        list.setFlags(FLAG_SCROLLS | FLAG_PRESSABLE);
        list.setWidth(400);
        list.setHeight(700);
        list.setContentHeight(1000);
        list.setQuietLo(0);
        list.setQuietHi(300);
        scene.getNodes().put(1, sheet);
        scene.getNodes().put(3, list);
        scene.setRoots(new int[]{1});
        if (sheetGesture) scene.getGestureNodeIds().add(1);
        canvas = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> { presses.add(""); return Unit.INSTANCE; },
                (id, y) -> { reports.add(y); return Unit.INSTANCE; },
                (rev, id, gen, kind, value) -> {
                    if (kind == 0) presses.add(value);
                    else commits.add(kind);
                    return Unit.INSTANCE;
                },
                () -> { moves.add(list.getReportOffset()); return Unit.INSTANCE; });
        canvas.setSizeForTest(400, 700);
        canvas.syncGesturesFromScene$main();
        Native.received.clear();
        VelocityTracker.yForTest.clear();
        VelocityTracker.yForTest.put(11, -1000f);
    }

    private void send(int action, int id, int y, int other, int otherY) {
        sendAt(action, id, 80, y, other, 80, otherY, 0);
    }

    private void cancelPointer(int index, int id, int y, int other, int otherY) {
        sendAt(ACTION_POINTER_UP | (index << 8), id, 80, y, other, 80, otherY, FLAG_CANCELED);
    }

    private void sendAt(int action, int id, int x, int y, int other, int otherX, int otherY, int flags) {
        time += 20;
        var event = MotionEvent.obtain(1L, time, action, x, y, 0);
        event.setFlagsForTest(flags);
        event.setPointerIdForTest(id);
        event.setSecondForTest(other, otherX, otherY);
        if (!canvas.onTouchEvent(event)) throw new AssertionError("unhandled contact " + action);
        if (event.liveCopies != 0) throw new AssertionError("retained sample");
        event.recycle();
    }

    private void owner(int action, int y) {
        send(action, 7, y, -1, 0);
    }

    private void expect(boolean ok, String message) {
        if (!ok) throw new AssertionError(message + " scroll " + list.getScrollX() + "," + list.getScrollY()
                + " moves " + moves + " reports " + reports + " edges " + context.edgeReleases);
    }

    private void drag() {
        // The first 16 px clear touch slop. The remaining 40 scroll the list.
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        expect(moves.equals(List.of(40f)) && reports.isEmpty(), "quiet drag");
    }

    private void freshTap() {
        expect(presses.isEmpty(), "contact leaked a press");
        owner(ACTION_DOWN, 300);
        owner(ACTION_UP, 300);
        expect(presses.size() == 1, "next tap");
    }

    private void detachBreaksClickCount() {
        freshTap();
        owner(ACTION_DOWN, 300);
        owner(ACTION_UP, 300);
        canvas.detachForTest();
        owner(ACTION_DOWN, 300);
        owner(ACTION_UP, 300);
        expect(presses.equals(List.of("0,0,0,1", "0,0,0,2", "0,0,0,1")), "detach " + presses);
    }

    private void settled(float at) {
        expect(reports.equals(List.of(at)) && list.getReportOffset() == at
                && context.edgeReleases == 4 && canvas.frameForTest == null, "settled once at " + at);
        canvas.onScrollReportComplete(3, false, 0, 300);
    }

    private void swappedIndices() {
        owner(ACTION_DOWN, 316);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 316, 11, 200);
        send(ACTION_MOVE, 11, 100, 7, 316);
        expect(moves.isEmpty(), "stationary owner");
        send(ACTION_MOVE, 11, 100, 7, 260);
        send(ACTION_MOVE, 7, 250, 11, 120);
        expect(moves.equals(List.of(40f, 50f)), "owner deltas");
        send(ACTION_POINTER_UP | (1 << 8), 7, 250, 11, 120);
        owner(ACTION_UP, 250);
        settled(50);
    }

    private void secondaryChanges() {
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        send(ACTION_MOVE, 11, 90, 7, 293);
        send(ACTION_POINTER_UP, 11, 90, 7, 293);
        owner(ACTION_MOVE, 296);
        expect(moves.equals(List.of(40f, 7f, 4f)) && reports.isEmpty()
                && context.edgeReleases == 0, "drag survives second finger");
        owner(ACTION_UP, 296);
        settled(4);
    }

    private void retire() {
        drag();
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 260, 11, 200);
        send(ACTION_POINTER_UP | (1 << 8), 11, 100, 7, 260);
    }

    private void ownerLift() {
        retire();
        settled(40);
        send(ACTION_MOVE, 11, 500, -1, 0);
        send(ACTION_UP, 11, 300, -1, 0);
        settled(40);
        freshTap();
    }

    private void ownerMissing() {
        drag();
        VelocityTracker.yForTest.put(7, -400f);
        send(ACTION_MOVE, 11, 100, -1, 0);
        settled(40);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(40);
        freshTap();
    }

    private void missingAtUp() {
        drag();
        VelocityTracker.yForTest.put(7, -400f);
        send(ACTION_UP, 11, 300, -1, 0);
        settled(40);
        freshTap();
    }

    private void undecidedLift() {
        owner(ACTION_DOWN, 300);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 300, 11, 300);
        send(ACTION_POINTER_UP, 7, 300, 11, 300);
        send(ACTION_UP, 11, 300, -1, 0);
        freshTap();
    }

    private void pullBottom() {
        owner(ACTION_DOWN, 516);
        owner(ACTION_MOVE, 200);
        owner(ACTION_MOVE, 180);
        expect(context.edgePulls == 1, "bottom pull");
    }

    private void listRemovedBeforeSheet() {
        pullBottom();
        scene.getNodes().remove(3);
        canvas.onSceneUpdated();
        expect(context.edgeReleases == 4 && reports.isEmpty(), "release lost scroll owner");
        registerSheet(false);
        owner(ACTION_UP, 180);
        expect(context.edgeReleases == 4 && reports.isEmpty(), "skip obsolete offset");
    }

    private enum DragChange { FADE, NO_HEIGHT, NO_WIDTH, OTHER_DIALOG, DETACHED }

    private void changedDuringDrag(DragChange change) {
        registerSheet(false);
        VelocityTracker.yForTest.put(7, -400f);
        drag();
        var parent = scene.getNodes().get(1);
        switch (change) {
            case FADE -> parent.setOpacity(0);
            case NO_HEIGHT -> list.setHeight(0);
            case NO_WIDTH -> list.setWidth(0);
            case OTHER_DIALOG -> parent.setFlags(FLAG_DIALOG_ROOT);
            case DETACHED -> scene.setRoots(new int[0]);
        }
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 240);
        expect(moves.equals(change == DragChange.FADE ? List.of(40f, 60f) : List.of(40f)),
                "wrong capture after " + change);
        owner(ACTION_UP, 240);
        expect(canvas.frameForTest == null, "invisible list coasted after " + change);
        if (change == DragChange.FADE) {
            expect(reports.equals(List.of(60f)), "lost final offset through fade " + reports);
            canvas.onScrollReportComplete(3, false, 0, 300);
        } else expect(reports.isEmpty(), "retired list reported after " + change);
        parent.setFlags(0);
        parent.setOpacity(1);
        list.setWidth(400);
        list.setHeight(700);
        scene.setRoots(new int[]{1});
        canvas.onSceneUpdated();
        freshTap();
    }

    private void fadeDuringDrag(boolean pending, boolean cancel) {
        registerSheet(false);
        if (pending) list.setQuietHi(30);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        list.setOpacity(0);
        canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        if (pending) owner(ACTION_MOVE, 240);
        owner(cancel ? ACTION_CANCEL : ACTION_UP, 240);
        expect(canvas.frameForTest == null && reports.equals(List.of(40f)), "lost last visible move " + reports);
        canvas.onSceneUpdated();
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(reports.equals(pending ? List.of(40f, 60f) : List.of(40f)), "lost queued offset on fade " + reports);
        if (pending) canvas.onScrollReportComplete(3, false, 0, 300);
        list.setOpacity(1);
        canvas.onSceneUpdated();
        freshTap();
        expect(reports.size() == (pending ? 2 : 1), "replayed the same offset after fade");
    }

    private void hiddenBeforeSlop(BeforeSlop change, boolean sheet) {
        if (sheet) canvas.gestureTransform$main(1).setTy(50);
        else registerSheet(false);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 312);
        change.interrupt(canvas, list, scene.getNodes().get(1));
        owner(ACTION_MOVE, 260);
        owner(ACTION_UP, 260);
        if (change == BeforeSlop.VISIBLE) {
            expect(list.getScrollY() == 40 && moves.equals(List.of(40f)) && reports.equals(List.of(40f)),
                    "partial opacity cancelled a visible list");
            return;
        }
        expect(list.getScrollY() == 0 && moves.isEmpty() && reports.isEmpty(),
                "a hidden list resumed the old finger before slop " + change);
        if (sheet) expect(Native.received.equals(List.of("7:0:-34", "7:1:-38", "7:1:-90", "7:2:-90")),
                "the sheet lost its contact " + Native.received);
        freshTap();
        drag();
        owner(ACTION_UP, 260);
    }

    private void topListRetiresBeforeSlop(boolean remove) {
        owner(ACTION_DOWN, 300);
        expect(Native.received.equals(List.of("7:0:-50")), "missing undecided sheet contact");
        if (remove) scene.getNodes().remove(3);
        else list.setInputToken$main(null);
        canvas.onSceneUpdated();
        var retired = List.copyOf(Native.received);
        owner(ACTION_MOVE, 250);
        owner(ACTION_MOVE, 370);
        owner(ACTION_UP, 370);
        expect(Native.received.equals(retired), "retired list restarted the sheet " + Native.received);
        expect(retired.size() == 2 && retired.get(1).startsWith("7:3:"), "expected one cancellation " + retired);
        expect(moves.isEmpty() && reports.isEmpty(), "obsolete list scrolled");
        if (remove) scene.getNodes().put(3, list);
        freshTap();
    }

    private void sheetKeepsClaimAfterRetirement() {
        owner(ACTION_DOWN, 300);
        owner(ACTION_MOVE, 340);
        list.setInputToken$main(null);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 365);
        owner(ACTION_UP, 365);
        expect(Native.received.equals(List.of("7:0:-50", "7:1:-10", "7:1:15", "7:2:15")),
                "list renewal cancelled the claimed sheet " + Native.received);
        freshTap();
    }

    private void listRenewedBeforeFirstMove() {
        list.setScrollY(80);
        owner(ACTION_DOWN, 316);
        var sent = List.copyOf(Native.received);
        list.setInputToken$main(null);
        list.setScrollY(0);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 430);
        owner(ACTION_UP, 430);
        expect(Native.received.equals(sent), "renewal before slop started a sheet drag");
        expect(moves.isEmpty() && reports.isEmpty(), "renewal reported a drag before slop");
        freshTap();
    }

    private void rejectedNativeRestart() {
        registerSheet(false);
        scene.setTrackNativeViews(true);
        var child = new SceneNode(4);
        child.setParentId(3);
        child.setKind(KIND_NATIVE_VIEW);
        child.setWidth(400);
        child.setHeight(700);
        scene.getNodes().put(4, child);
        list.setChildren(new int[]{4});
        var down = MotionEvent.obtain(1, 1, ACTION_DOWN, 80, 316, 0);
        var move = MotionEvent.obtain(1, 21, ACTION_MOVE, 80, 260, 0);
        try {
            expect(canvas.dispatchNativeViewHandoffTouch$main(4, down), "first native contact");
            expect(canvas.dispatchNativeViewHandoffTouch$main(4, move), "first native move");
            expect(moves.equals(List.of(40f)) && reports.isEmpty(), "missing quiet native drag");
            child.setY(400);
            expect(!canvas.dispatchNativeViewHandoffTouch$main(4, down), "moved child accepted restart");
        } finally {
            move.recycle();
            down.recycle();
        }
        settled(40);
        freshTap();
    }

    private void retiredListDoesNotRestartSheet() {
        pullBottom();
        var sent = List.copyOf(Native.received);
        // A renewed list can keep its numeric id and generation.
        list.setInputToken$main(null);
        list.setScrollY(0);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 220);
        owner(ACTION_CANCEL, 220);
        expect(Native.received.equals(sent), "retired contact restarted sheet");
        expect(context.edgeReleases == 4 && reports.isEmpty(), "retired drag settled twice");
        freshTap();
    }

    private void edgeRelease() {
        pullBottom();
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 180, 11, 200);
        send(ACTION_POINTER_UP, 7, 180, 11, 100);
        settled(300);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(300);
        freshTap();
    }

    // One mandatory destination at 100 on the observed axis.
    private void enableSnap() {
        boolean across = list.getReportsScrollX();
        scene.readSnap$main(3, 32, ByteBuffer.allocate(18).put((byte) (across ? 1 : 2)).put((byte) 1)
                .putFloat(0).putFloat(0).putFloat(0).putFloat(0).flip());
        snapArea(4, 100, false);
    }

    private void snapArea(int id, int offset, boolean always) {
        boolean across = list.getReportsScrollX();
        scene.readSnap$main(id, 64, ByteBuffer.allocate(23).putInt(3)
                .put((byte) (across ? 1 : 0)).put((byte) (across ? 0 : 1)).put((byte) (always ? 1 : 0))
                .putFloat(offset).putFloat(offset).putFloat(40).putFloat(40).flip());
    }

    private void scrollFrame(boolean halfway) {
        var frame = canvas.frameForTest;
        expect(frame != null, "missing scroll frame");
        canvas.frameForTest = null;
        context.halfway = halfway;
        frame.run();
    }

    private void horizontalDrag(int distance) {
        int x = 300 - 16 - distance;
        sendAt(ACTION_DOWN, 7, 300, 300, -1, 0, 0, 0);
        sendAt(ACTION_MOVE, 7, x, 300, -1, 0, 0, 0);
        sendAt(ACTION_UP, 7, x, 300, -1, 0, 0, 0);
    }

    private void interruptedHorizontalSnap() {
        list.setContentWidth(700);
        list.scrollFlags = 2;
        enableSnap();
        snapArea(4, 100, true);
        snapArea(5, 200, true);
        horizontalDrag(40);
        scrollFrame(true);
        expect(list.getScrollX() == 70 && canvas.frameForTest != null, "halfway to the first stop");
        horizontalDrag(180);
        scrollFrame(false);
        expect(list.getScrollX() == 200, "second horizontal stop");
    }

    // A wheel run counts the stops from its own start, not from the start of an earlier drag.
    private void wheelAfterSnappedDrag() {
        list.setContentHeight(1600);
        enableSnap();
        for (int i = 0; i < 4; i++) snapArea(4 + i, i * 100, true);
        VelocityTracker.yForTest.put(7, -1200f);
        drag();
        owner(ACTION_UP, 260);
        scrollFrame(false);
        expect(list.getScrollY() == 100, "stop of the drag");
        var step = MotionEvent.obtain(1L, time, ACTION_SCROLL, 80, 300, 0);
        step.wheelForTest = -130;
        expect(canvas.scrollByWheel$main(step, false) && list.getScrollY() == 230, "wheel step");
        canvas.getWheelEnd$main().run();
        scrollFrame(false);
        expect(list.getScrollY() == 200, "stop of the wheel");
    }

    private enum Interruption { FLICK, TAP, REVERSE, WRITE, ACCESSIBILITY, COAST }

    private void interruptedSnap(Interruption action) {
        list.setContentHeight(1600);
        enableSnap();
        snapArea(4, 100, true);
        snapArea(5, 200, true);
        snapArea(6, 300, true);
        snapArea(7, 0, true);
        if (action == Interruption.COAST) scene.removeSnap$main(3);
        VelocityTracker.yForTest.put(7, -1200f);
        drag();
        owner(ACTION_UP, 260);
        scrollFrame(true);
        expect(list.getScrollY() == (action == Interruption.COAST ? 190 : 70)
                && canvas.frameForTest != null, "missing intermediate frame");
        if (action == Interruption.COAST) enableSnap();
        if (action == Interruption.TAP) freshTap();
        owner(ACTION_DOWN, 316);
        if (action == Interruption.WRITE) {
            var row = ByteBuffer.allocate(4).putFloat(70).flip();
            var write = SceneMetadataKt.readScrollRequest(scene, list, 8, row);
            SceneMetadataKt.applyScrollBounds(list, null, write, false);
            canvas.applyAuthoredScroll$main();
        }
        if (action == Interruption.ACCESSIBILITY) {
            var ax = canvas.getAccessibilityNodeProvider();
            expect(ax.performAction(3, AccessibilityNodeInfo.ACTION_SCROLL_FORWARD, null)
                    && ax.performAction(3, AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD, null)
                    && list.getScrollY() == 70, "page away and back");
        }
        boolean reverse = action == Interruption.REVERSE;
        if (reverse) VelocityTracker.yForTest.put(7, 1200f);
        int y = reverse ? 372 : 260;
        owner(ACTION_MOVE, y);
        owner(ACTION_UP, y);
        scrollFrame(false);
        int expected = switch (action) {
            case FLICK, COAST -> 200;
            case REVERSE -> 0;
            default -> 100;
        };
        expect(list.getScrollY() == expected, "wrong stop after " + action);
    }

    private void finishFrame(float at) {
        var task = canvas.frameForTest;
        expect(task != null && reports.isEmpty(), "expected pending frame");
        canvas.frameForTest = null;
        task.run();
        settled(at);
        freshTap();
    }

    private void snapAfterCancel() {
        enableSnap();
        retire();
        send(ACTION_CANCEL, 11, 100, -1, 0);
        finishFrame(100);
    }

    private void horizontalSnap() {
        list.setContentWidth(700);
        list.scrollFlags = 2;
        enableSnap();
        owner(ACTION_DOWN, 300);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 300, 11, 200);
        sendAt(ACTION_MOVE, 11, 90, 100, 7, 24, 300, 0);
        expect(list.getScrollX() == 40 && list.getScrollY() == 0, "owner axis");
        sendAt(ACTION_POINTER_UP | (1 << 8), 11, 90, 100, 7, 24, 300, 0);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        finishFrame(100);
    }

    private void smoothRevealInSheet() {
        presentSheetOverCoveredPage();
        list.scrollFlags = (byte) 128; // Windowed lists start within a quarter viewport of the row.
        var row = new SceneNode(5);
        row.setParentId(3);
        row.setWidth(100);
        row.setHeight(32);
        row.setY(240);
        list.setChildren(new int[]{5});
        scene.getNodes().put(5, row);
        var batch = ByteBuffer.allocate(24).putInt(5).putInt(1).putInt(0).putInt(0).putInt(1).putInt(0);
        canvas.revealRows$main(batch.flip(), true);
        var frame = canvas.frameForTest;
        expect(frame != null && list.getScrollY() == 65, "missing sheet glide");
        row.setY(254);
        canvas.onSceneUpdated();
        expect(canvas.frameForTest == frame && reports.isEmpty(), "sheet glide retired before its frame");
        canvas.frameForTest = null;
        frame.run();
        expect(list.getScrollY() == 254 && reports.equals(List.of(254f)) && canvas.frameForTest == null,
                "the sheet must settle once at the remeasured row " + reports);
    }

    private SceneNode presentSheetOverCoveredPage() {
        registerSheet(false);
        var page = new SceneNode(4);
        page.setFlags(FLAG_COVERED);
        page.setChildren(new int[]{1});
        scene.getNodes().put(4, page);
        scene.setRoots(new int[]{4});
        var sheet = scene.getNodes().get(1);
        sheet.setParentId(4);
        sheet.setFlags(FLAG_DIALOG_ROOT);
        canvas.setRenderRootOverride(1);
        return sheet;
    }

    private void sheetOverCoveredPage() {
        var sheet = presentSheetOverCoveredPage();
        drag();
        sheet.setFlags(FLAG_DIALOG_ROOT | FLAG_COVERED);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 220);
        owner(ACTION_UP, 220);
        expect(list.getScrollY() == 40 && moves.equals(List.of(40f)),
                "a covered sheet kept scrolling");
    }

    static CanvasContactTest contact() {
        var f = new CanvasHandoffTest(false);
        return new CanvasContactTest(f.canvas, f.scene, f.list, f.reports);
    }

    private void registerSheet(boolean present) {
        if (present) scene.getGestureNodeIds().add(1);
        else scene.getGestureNodeIds().clear();
        scene.setGesturesVersion(scene.getGesturesVersion() + 1);
        canvas.syncGesturesFromScene$main();
    }

    private void sheetRemovedBeforeLift() {
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        registerSheet(false);
        send(ACTION_MOVE, 11, 100, 7, 260);
        expect(moves.equals(List.of(40f)), "stationary owner after removal");
        send(ACTION_POINTER_UP | (1 << 8), 11, 100, 7, 260);
        settled(40);
        send(ACTION_MOVE, 11, 20, -1, 0);
        send(ACTION_UP, 11, 20, -1, 0);
        settled(40);
        freshTap();
    }

    private void sheetReplacedDuringDrag() {
        enableSnap();
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        registerSheet(false);
        registerSheet(true);
        send(ACTION_POINTER_UP | (1 << 8), 11, 100, 7, 260);
        settled(40);
        send(ACTION_MOVE, 11, 60, -1, 0);
        send(ACTION_CANCEL, 11, 60, -1, 0);
        settled(40);
        // Sheet coordinates are relative to its center at y=350.
        expect(Native.received.equals(List.of("7:0:-34", "7:3:-90")),
                "duplicate sheet input " + Native.received);
        freshTap();
    }

    private void interruptedAfterRemoval() {
        drag();
        registerSheet(false);
        settled(40);
        // A new DOWN can replace the old stream without a final UP.
        freshTap();
        settled(40);
    }

    private void replaceDraggingList(boolean pending) {
        registerSheet(false);
        if (pending) list.setQuietHi(30);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        expect(list.getScrollY() == 40 && reports.equals(pending ? List.of(40f) : List.of()), "initial drag");
        scene.setRevision(scene.getRevision() + 1);
        list.setInputToken$main(null);
        var write = SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
        expect(SceneMetadataKt.applyScrollBounds(list, null, write, false), "missing replacement write");
        canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        if (pending) {
            canvas.onScrollReportComplete(3, false, 0, 300);
            expect(list.getQuietHi() == 30, "old reply silenced replacement write");
        }
        owner(ACTION_UP, 260);
        expect(reports.equals(pending ? List.of(40f, 120f) : List.of(120f)),
                "retired drag erased replacement write " + reports);
        canvas.onScrollReportComplete(3, false, 0, 200);
        expect(list.getQuietHi() == 200, "lost reply for new list");
        freshTap();
    }

    private void sheetRemovedWithScrollWrite() {
        drag();
        scene.setRevision(scene.getRevision() + 1);
        SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
        list.setScrollY(120);
        registerSheet(false);
        canvas.onSceneUpdated();
        owner(ACTION_UP, 260);
        expect(reports.isEmpty() && list.getScrollY() == 120 && context.edgeReleases == 4,
                "authored offset reported as a user drag");
        freshTap();
    }

    private void sheetRemovedWithOtherAxisWrite() {
        list.setContentWidth(700);
        drag();
        scene.setRevision(scene.getRevision() + 1);
        SceneMetadataKt.readScrollRequest(scene, list, 4, ByteBuffer.allocate(4).putFloat(120).flip());
        list.setScrollX(120);
        registerSheet(false);
        canvas.onSceneUpdated();
        owner(ACTION_CANCEL, 260);
        settled(40);
        freshTap();
    }

    private void sheetRemovedDuringPress() {
        owner(ACTION_DOWN, 300);
        registerSheet(false);
        owner(ACTION_UP, 300);
        freshTap();
    }

    private void unrelatedSyncDuringDrag() {
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        registerSheet(true);
        send(ACTION_MOVE, 11, 50, 7, 240);
        expect(moves.equals(List.of(40f, 60f)) && reports.isEmpty(), "unchanged sheet");
        send(ACTION_POINTER_UP | (1 << 8), 11, 50, 7, 240);
        send(ACTION_UP, 11, 50, -1, 0);
        settled(60);
        freshTap();
    }

    private void sheetRemovedDuringSnap() {
        enableSnap();
        retire();
        registerSheet(false);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        finishFrame(100);
    }

    private void sheetRemovedAfterLift() {
        retire();
        registerSheet(false);
        send(ACTION_MOVE, 11, 80, -1, 0);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(40);
        freshTap();
    }

    private void hiddenPlacementFling(boolean cover) {
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        VelocityTracker.yForTest.put(7, -400f);
        retire();
        send(ACTION_UP, 11, 100, -1, 0);
        var frame = canvas.frameForTest;
        scene.setRevision(scene.getRevision() + 1);
        publishList(true);
        expect(frame != null && list.getScrollY() == 40 && sent.stream().noneMatch(
                r -> r.getCompleted() || Integer.valueOf(7).equals(r.getSequence())),
                "the correction must wait for the fling " + sent);

        var route = scene.getNodes().get(1);
        if (cover) route.setFlags(route.getFlags() | FLAG_COVERED);
        else list.setInert(true);
        canvas.onSceneUpdated();
        var epochs = sent.stream().filter(r -> Integer.valueOf(0).equals(r.getSequence()))
                .map(ListReport::getEpoch).toList();
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        expect(epochs.equals(List.of(1, 1)) && ends.equals(List.of(40f)) && canvas.frameForTest == null,
                "the hidden list must settle once before the next frame " + sent);
        var rest = sent.get(sent.size() - 1);
        expect(rest.getResting() && list.getScrollY() == 40, "correction before the owner reply");
        scene.getPlacements$main().delivered(scene, rest);
        var answers = sent.stream().filter(r -> Integer.valueOf(7).equals(r.getSequence())).toList();
        expect(answers.size() == 1 && !answers.get(0).getCancelled() && answers.get(0).getRun() == 11
                && answers.get(0).getApplied() == 12f && answers.get(0).getOffset() == 52f
                && list.getScrollY() == 52f, "lost or repeated correction " + sent);

        var settled = List.copyOf(sent);
        route.setFlags(route.getFlags() & ~FLAG_COVERED);
        list.setInert(false);
        canvas.onSceneUpdated();
        frame.run();
        expect(sent.equals(settled) && reports.isEmpty() && list.getScrollY() == 52f
                && moves.equals(List.of(40f)) && canvas.frameForTest == null, "late frame moved the list " + sent);
        freshTap();
    }

    private void flingAfterLift() {
        VelocityTracker.yForTest.put(7, -400f);
        retire();
        send(ACTION_UP, 11, 100, -1, 0);
        finishFrame(140); // 40 + 400/4, from the owner's velocity alone.
    }

    private void sheetTakeover() {
        enableSnap();
        drag();
        owner(ACTION_MOVE, 300);
        owner(ACTION_MOVE, 320);
        settled(0);
        owner(ACTION_CANCEL, 320);
        settled(0);
        freshTap();
    }

    private void cancelledOwnerSnap() {
        enableSnap();
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        cancelPointer(1, 11, 100, 7, 260);
        expect(canvas.frameForTest == null, "cancelled owner started a snap");
        settled(40);
        send(ACTION_MOVE, 11, 70, -1, 0);
        send(ACTION_UP, 11, 70, -1, 0);
        settled(40);
        freshTap();
    }

    private void cancelledOwnerFling() {
        VelocityTracker.yForTest.put(7, -400f);
        drag();
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 260, 11, 100);
        cancelPointer(0, 7, 260, 11, 100);
        expect(canvas.frameForTest == null, "cancelled owner started a fling");
        settled(40);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(40);
        freshTap();
    }

    private void cancelledSecondary() {
        VelocityTracker.yForTest.put(7, -400f);
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        cancelPointer(0, 11, 100, 7, 260);
        owner(ACTION_MOVE, 250);
        expect(moves.equals(List.of(40f, 50f)) && reports.isEmpty(), "owner drag after secondary cancel");
        owner(ACTION_UP, 250);
        finishFrame(150);
    }

    private void cancelledSheetOwner() {
        owner(ACTION_DOWN, 300);
        owner(ACTION_MOVE, 340);
        send(ACTION_POINTER_DOWN, 11, 100, 7, 340);
        cancelPointer(1, 11, 100, 7, 345);
        send(ACTION_MOVE, 11, 70, -1, 0);
        send(ACTION_UP, 11, 70, -1, 0);
        expect(Native.received.equals(List.of("7:0:-50", "7:1:-10", "7:3:-5")),
                "expected sheet cancellation, got " + Native.received);
        freshTap();
    }

    private void cancelledDrag() {
        enableSnap();
        drag();
        owner(ACTION_CANCEL, 260);
        settled(40);
        freshTap();
    }

    private void mountList(List<ListReport> sent) {
        var placement = scene.getPlacements$main();
        placement.attach(report -> { sent.add(report); return Unit.INSTANCE; }, node -> Unit.INSTANCE);
        publishList(false);
        sent.clear();
    }

    private void publishList(boolean correct) {
        var placement = scene.getPlacements$main();
        var mounts = ByteBuffer.allocate(36).putInt(0x504c5845).putInt(1)
                .putInt(3).putInt(list.getGeneration()).putInt(correct ? 7 : 0);
        if (correct) mounts.putInt(1).putInt(1).putInt(11).putFloat(12);
        placement.read(scene, mounts.flip(), new int[0]);
        placement.commit(scene);
    }

    private void expectClaimedScroll(boolean windowed, List<ListReport> sent) {
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        expect(context.edgeReleases == 4 && canvas.frameForTest == null
                && ends.equals(windowed ? List.of(40f) : List.of())
                && reports.equals(windowed ? List.of() : List.of(40f)),
                "claimed gesture must settle the drag once " + sent);
    }

    private enum FlingChange { NO_SCROLL, RENEWED, INERT, TRANSPARENT_PARENT, VISIBLE }

    private void flingWithReportInFlight(FlingChange change) {
        list.setQuietHi(30);
        VelocityTracker.yForTest.put(7, -400f);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        owner(ACTION_MOVE, 240);
        owner(ACTION_UP, 240);
        var frame = canvas.frameForTest;
        expect(frame != null && moves.equals(List.of(40f, 60f)) && reports.equals(List.of(40f)),
                "expected a fling with its second sample deferred");
        var parent = scene.getNodes().get(1);
        switch (change) {
            case NO_SCROLL -> list.setFlags(FLAG_PRESSABLE);
            case RENEWED -> list.setInputToken$main(null);
            case INERT -> list.setInert(true);
            case TRANSPARENT_PARENT -> parent.setOpacity(0);
            case VISIBLE -> parent.setOpacity(0.5f);
        }
        canvas.onSceneUpdated();
        boolean visible = change == FlingChange.VISIBLE;
        expect(canvas.frameForTest == (visible ? frame : null), "wrong fling lifetime " + change);
        list.setFlags(FLAG_SCROLLS | FLAG_PRESSABLE);
        list.setInert(false);
        parent.setOpacity(1);
        canvas.onSceneUpdated();
        frame.run();
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(reports.equals(visible ? List.of(40f, 160f) : List.of(40f)) &&
                list.getScrollY() == (visible ? 160 : 60) && canvas.frameForTest == null,
                "wrong offset after " + change);
        if (change == FlingChange.RENEWED) {
            expect(list.getQuietHi() == 30, "old reply silenced a renewed list");
            owner(ACTION_DOWN, 316);
            owner(ACTION_MOVE, 260);
            expect(reports.equals(List.of(40f, 100f)), "renewed drag did not report its first move");
            owner(ACTION_CANCEL, 260);
        }
        freshTap();
    }

    private void directGestureWithReportInFlight() {
        scene.getNodes().get(1).setGestureSpec("pan");
        registerSheet(true);
        list.setQuietHi(30);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        owner(ACTION_MOVE, 240);
        expect(moves.equals(List.of(40f, 60f)) && reports.equals(List.of(40f)), "pending second sample");
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 240, 11, 240);
        expect(context.edgeReleases == 4 && reports.equals(List.of(40f)), "claim while report is pending");
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(reports.equals(List.of(40f, 60f)), "claim lost the final offset inside the new quiet interval");
        canvas.onScrollReportComplete(3, false, 0, 300);
        send(ACTION_POINTER_UP | (1 << 8), 7, 240, 11, 240);
        owner(ACTION_UP, 240);
        expect(context.edgeReleases == 4 && canvas.frameForTest == null && reports.equals(List.of(40f, 60f)),
                "duplicate settlement after claim");
    }

    private void directGestureTakesScroll(boolean windowed) {
        scene.getNodes().get(1).setGestureSpec("pan");
        registerSheet(true);
        var sent = new ArrayList<ListReport>();
        if (windowed) mountList(sent);
        drag();
        expect(context.edgeReleases == 0 && sent.stream().noneMatch(ListReport::getCompleted), "premature rest");
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 260, 11, 260);
        expectClaimedScroll(windowed, sent);
        if (!windowed) canvas.onScrollReportComplete(3, false, 0, 300);
        send(ACTION_POINTER_UP | (1 << 8), 7, 260, 11, 260);
        owner(ACTION_UP, 260);
        expectClaimedScroll(windowed, sent);
    }

    // The video host subscribes even when no native view is linked.
    static final class StylePlayback {
        public static void main(String[] args) {
            new CanvasHandoffTest(false).fadeOverlay(KIND_VIDEO, true);
            new CanvasHandoffTest(false).fadeOverlay(KIND_VIDEO, false);
            new CanvasHandoffTest(false).stylePlayback();
        }
    }

    private void fadeOverlay(int kind, boolean ancestor) {
        var box = scene.getNodes().get(1);
        list.setKind(kind);
        list.setFlags(0);
        var fading = ancestor ? box : list;
        var timing = new CanvasTiming(0, 1, 0.2f, 0, 0, 0, 0);
        fading.setMotion$main(new CanvasMotion(0, 0, 0, 0, 0, 1, null, timing, null, 0, 0, 0));
        scene.getMotionIds$main().add(fading.getId());
        SceneMetadataKt.rebuildGestureAncestors(scene);
        if (kind == KIND_VIDEO) {
            canvas.setVideoAncestorCheck(id -> id == 1);
            canvas.setVideoVisibleCheck$main(id -> ExactVideoHost.Companion.projectVideoGeometry(
                    scene, list, 0, canvas::gestureTransform$main) != null);
            canvas.setVideoPreLayerPunch((c, node, w, h, d, vh, hidden, transform, punch) -> {
                ExactVideoHost.Companion.punchVideoDescendants(c, scene, node, w, h, d, vh, hidden,
                        transform, canvas.getVideoAncestorCheck(), punch, 0);
                return Unit.INSTANCE;
            });
        } else {
            canvas.setNativeViewAncestorCheck$main(id -> id == 1 && fading.getOpacity() > 0);
            canvas.setNativeViewPunchClipOut$main((c, id, d, w, h) ->
                    fading.getOpacity() > 0 ? -1 : ExactCanvasView.PUNCH_SKIP_HIDDEN);
            canvas.setNativeViewPreLayerPunch$main((c, node, w, h, d, vh, hidden, transform, punch) ->
                    punch.invoke(c, list, list.getWidth(), list.getHeight()));
        }
        scene.setGesturesVersion(1);
        canvas.syncGesturesFromScene$main();
        var sample = canvas.gestureTransform$main(fading.getId());
        // Fade out, reverse midway, then fade in from zero with a delay.
        for (float[] frame : new float[][]{{0, 1}, {0, .5f}, {1, .5f}, {0, 0}, {1, 0}, {1, .5f}, {1, 1}}) {
            fading.setOpacity(frame[0]);
            sample.setOpacityOverride(frame[1]);
            var draw = new android.graphics.Canvas();
            canvas.draw(draw);
            boolean open = draw.ops.stream().takeWhile(op -> !op.op.equals("saveLayerAlpha")).anyMatch(op -> op.isClear);
            boolean closed = draw.ops.stream().noneMatch(op -> op.isClear);
            expect(frame[0] == 0 ? closed : open,
                    "overlay " + kind + " ancestor=" + ancestor + " target=" + frame[0] + " sample=" + frame[1] + draw.ops);
        }
    }

    // Plain hosts load CanvasHandoffTest without the optional GrowingEditText class.
    private static final class ScaledField {
        static void run() {
            var test = new CanvasHandoffTest(false);
            var scene = test.scene;
            var canvas = test.canvas;
            var list = test.list;
            var context = test.context;
            var box = scene.getNodes().get(1);
            box.setWidth(200);
            box.setHeight(80);
            list.setX(50);
            list.setY(20);
            list.setWidth(100);
            list.setHeight(40);
            list.setChildren(new int[]{4, 5});
            var field = new SceneNode(4);
            field.setKind(KIND_FIELD);
            field.setParentId(3);
            field.setX(-10);
            field.setY(-5);
            field.setWidth(120);
            field.setHeight(50);
            var cover = new SceneNode(5);
            cover.setKind(KIND_BOX);
            cover.setParentId(3);
            cover.setFlags(FLAG_PRESSABLE);
            cover.setX(50);
            cover.setY(25);
            cover.setWidth(25);
            cover.setHeight(15);
            scene.getNodes().put(4, field);
            scene.getNodes().put(5, cover);
            scene.getEditableIds().add(4);

            var root = new FieldScrollLayout(context);
            var host = new ExactFieldHost(context, "test", root, scene, canvas, () -> true, null,
                    (i, r, g, v, s, done) -> {}, (i, r, g, v, s, done) -> {},
                    (i, r, g, focus) -> Unit.INSTANCE, () -> false);
            var edit = new GrowingEditText(context);
            root.addView(edit);
            var binding = host.new FieldBinding(4, edit, null);
            host.bindings.put(4, binding);

            var timing = new CanvasTiming(0, 1, 0, 0, 0, 0, 0);
            box.setMotion$main(new CanvasMotion(0, 0, 0, 120, 60, 3, timing, null, timing, 0, 0, 0));
            scene.getMotionIds$main().add(1);
            scene.setGesturesVersion(1);
            Native.style = new double[]{0, 0, 1, 0, 1, Double.NaN, 0, 0};
            canvas.syncGesturesFromScene$main();
            Native.style = new double[]{60, 30, 2, 0, 1, Double.NaN, 0, 0};
            android.view.Choreographer.tick();
            Native.style = null;

            // The viewport clips 10 px on each side and 5 px above and below before scaling.
            var lp = (android.widget.FrameLayout.LayoutParams) edit.getLayoutParams();
            test.expect(lp != null && lp.leftMargin == 40 && lp.topMargin == 20 && edit.getParent() == root
                    && edit.getScaleX() == 2 && edit.getScaleY() == 2, "editor missed the frame");
            var draw = new android.graphics.Canvas();
            root.drawFields(draw, 3);
            test.expect(draw.ops.stream().anyMatch(op -> op.op.equals("scale") && op.l == .5f && op.t == .5f),
                    "viewport applied scale twice");
            edit.setPositionForTest(lp.leftMargin, lp.topMargin);
            edit.setScreenLocForTest(lp.leftMargin, lp.topMargin);
            var info = android.view.accessibility.AccessibilityNodeInfo.obtain();
            var bounds = new android.graphics.Rect(40, 20, 280, 120);
            info.setBoundsInScreen(bounds);
            edit.clipAccessibilityBounds(info);
            info.getBoundsInScreen(bounds);
            test.expect(bounds.equals(new android.graphics.Rect(60, 30, 260, 110)), "unscaled accessibility clip");
            test.expect(!binding.acceptDown(MotionEvent.obtain(0, 1, ACTION_DOWN, 70, 35, 0)), "tap through cover");
            test.expect(binding.acceptDown(MotionEvent.obtain(0, 2, ACTION_DOWN, 30, 15, 0)), "visible tap rejected");
            android.view.Choreographer.tick();
            test.expect(host.bindings.get(4) == binding && edit.getScaleX() == 1 && edit.getScaleY() == 1,
                    "editor did not return to its original scale");
        }
    }

    private void stylePlayback() {
        var box = scene.getNodes().get(1);
        var timing = new CanvasTiming(0, 1, 0.2f, 0, 0, 0, 0);
        box.setWidth(200);
        box.setHeight(80);
        // A choice of none must seed both properties for a later timed change.
        var row = ByteBuffer.allocate(72).putInt(0x4e544f4d).putInt(1).putInt(1);
        row.putInt(0).putInt(0).putInt(0).putFloat(0).putFloat(0).putFloat(1);
        row.putInt(16 | 32).put(new byte[24]).putFloat(0).putFloat(0);
        CanvasMotionKt.readMotion(scene, row.flip());
        scene.setGesturesVersion(1);
        canvas.syncGesturesFromScene$main();
        expect(Native.received.equals(List.of("3:-1:1.0", "0:-1:0.0")), "missing initial style values");
        Native.received.clear();
        box.setOpacity(0);
        box.setMotion$main(new CanvasMotion(0, 0, 0, 20, 10, 1, null, timing, timing, 50, 25, 0));
        list.setKind(KIND_BOX);
        list.setFlags(0);
        list.setBgColor(0x40ff0000);
        list.setBackdrop$main(new MaterialBackdrop(10, 0xffff0000));
        var tail = ByteBuffer.allocate(41).putInt(0x45585446).put((byte) 2).putInt(0).putInt(1).putInt(1);
        tail.putFloat(20).putFloat(10).putFloat(50).putFloat(25).putFloat(0).putFloat(15);
        scene.getTransforms$main().applyTail(tail.flip(), scene);
        var video = new ArrayList<Float>();
        canvas.setVideoTransformListener$main(() -> {
            video.add(scene.getTransforms$main().dx(box) + canvas.gestureTransform$main(1).getTx());
            return Unit.INSTANCE;
        });
        Native.style = new double[]{0, 0, 1, 0, 1, Double.NaN, 0, 0};
        scene.setGesturesVersion(2);
        canvas.syncGesturesFromScene$main();
        expect(Native.received.equals(List.of("3:0:0.0", "0:0:20.0")), "missing timed targets");
        Native.received.clear();
        var draw = new android.graphics.Canvas();
        canvas.draw(draw);
        expect(!list.getInAlphaLayer$main(), "glass lost blur during the delay");

        Native.style = new double[]{10, 5, 1, 0, 0.5, Double.NaN, 25, 12.5};
        android.view.Choreographer.tick();
        var sample = canvas.gestureTransform$main(1);
        expect(sample.getTx() == -60 && sample.getTy() == -15, "translation applied twice");
        expect(sample.getRotateDeg() == 15 && sample.getOpacityOverride() == 0.5f, "lost fade on rotation");
        draw.ops.clear();
        canvas.draw(draw);
        expect(box.getRenderNode() == null && list.getInAlphaLayer$main(), "cached fade or missing glass fallback");
        expect(draw.ops.stream().anyMatch(op -> op.op.equals("saveLayerAlpha") && op.alpha == 128), "missing fade");
        expect(video.equals(List.of(60f)), "video missed the frame " + video);

        android.animation.ValueAnimator.enabled = false;
        Native.style = new double[]{20, 10, 1, 0, 0, Double.NaN, 50, 25};
        android.view.Choreographer.tick();
        expect(Native.received.equals(List.of("3:-1:0.0", "0:-1:20.0")), "disabled tracks still running");
        expect(video.equals(List.of(60f, 120f)), "video missed the endpoint");
    }

    /** The holes in the page, then in each recording, for a view in a faded row of a list on a faded page. */
    private List<Long> holesOfFadedPage(boolean stretched, boolean still) {
        var view = new SceneNode(4);
        view.setKind(KIND_NATIVE_VIEW);
        view.setParentId(5);
        view.setWidth(100);
        view.setHeight(40);
        var row = new SceneNode(5);
        row.setParentId(3);
        row.setWidth(100);
        row.setHeight(40);
        row.setOpacity(0.5f);
        row.setChildren(new int[]{4});
        scene.getNodes().put(4, view);
        scene.getNodes().put(5, row);
        list.setChildren(new int[]{5});
        scene.getNodes().get(1).setOpacity(0.5f);
        canvas.setNativeViewAncestorCheck$main(id -> id == 1 || id == 3 || id == 5);
        canvas.setNativeViewPunchClipOut$main((target, id, density, w, h) -> -1);
        canvas.setNativeViewPreLayerPunch$main((target, node, w, h, density, height, lifted, transform, punch) -> {
            punch.invoke(target, view, 100f, 40f);
            return Unit.INSTANCE;
        });
        if (still) canvas.getEdges$main().setBehind(List.of(id -> id == 3));
        drag();
        context.edgeStretched = stretched;
        var frame = new ArrayList<Canvas>();
        frame.add(new Canvas() {
            @Override public boolean isHardwareAccelerated() { return true; }
            @Override public void drawRenderNode(RenderNode node) { frame.add(node.recorded); }
        });
        SdkLevel.at(31, () -> canvas.draw(frame.get(0)));
        return frame.stream().map(c -> c.ops.stream().filter(op -> op.isClear).count()).toList();
    }

    private static void stretchedList() {
        // One hole before the page's layer opens, one before the row's, and one for the view.
        expectHoles(List.of(3L), new CanvasHandoffTest().holesOfFadedPage(false, false), "at rest");
        expectHoles(List.of(0L, 1L), new CanvasHandoffTest().holesOfFadedPage(true, false), "stretched");
        expectHoles(List.of(3L), new CanvasHandoffTest().holesOfFadedPage(true, true), "a list that stays still");
    }

    private static void expectHoles(List<Long> expected, List<Long> actual, String when) {
        if (!expected.equals(actual)) throw new AssertionError(when + ": holes " + actual + ", expected " + expected);
    }

    // Run this subset against the canvas built without list placement.
    static final class PlainFling {
        public static void main(String[] args) {
            CanvasContactTest.plain();
            for (var change : FlingChange.values()) new CanvasHandoffTest(false).flingWithReportInFlight(change);
        }
    }

    private static void rippleHostReportsItsFrames() {
        for (boolean hardware : new boolean[]{true, false}) {
            var view = new android.view.View(new Context());
            view.hardwareForTest = hardware;
            int[] queued = {0};
            new ViewRippleHost(view).invalidate(() -> queued[0]++);
            if (queued[0] != (hardware ? 0 : 1)) throw new AssertionError("only a software frame is taken as queued");
            view.getViewTreeObserver().dispatchFrameCommitForTest();
            if (queued[0] != 1) throw new AssertionError("a frame reports once that it is queued: " + queued[0]);
        }
    }

    static void run() {
        new CanvasHandoffTest().detachBreaksClickCount();
        rippleHostReportsItsFrames();
        ScaledField.run();
        new CanvasHandoffTest(false).fadeOverlay(KIND_NATIVE_VIEW, true);
        new CanvasHandoffTest(false).fadeOverlay(KIND_NATIVE_VIEW, false);
        stretchedList();
        for (var change : DragChange.values()) new CanvasHandoffTest().changedDuringDrag(change);
        for (boolean cancel : new boolean[]{false, true}) {
            new CanvasHandoffTest().fadeDuringDrag(false, cancel);
            new CanvasHandoffTest().fadeDuringDrag(true, cancel);
        }
        for (var change : BeforeSlop.values()) {
            new CanvasHandoffTest().hiddenBeforeSlop(change, false);
            if (change != BeforeSlop.VISIBLE) new CanvasHandoffTest().hiddenBeforeSlop(change, true);
        }
        var pending = new CanvasHandoffTest();
        pending.registerSheet(false);
        LayoutPanTestKt.testScrollFlagBeforeSlop(pending.canvas, pending.scene);
        pending.expect(pending.presses.equals(List.of("0,0,0,1")), "lost tap or accidental press on scroll loss");
        pending.expect(pending.commits.equals(List.of(29, 37, 29, 16)), "lost layout pan " + pending.commits);
        new CanvasHandoffTest().topListRetiresBeforeSlop(false);
        new CanvasHandoffTest().topListRetiresBeforeSlop(true);
        new CanvasHandoffTest().sheetKeepsClaimAfterRetirement();
        new CanvasHandoffTest().directGestureTakesScroll(true);
        new CanvasHandoffTest().directGestureTakesScroll(false);
        for (boolean lifted : List.of(false, true)) {
            var trial = new CanvasHandoffTest();
            trial.registerSheet(false);
            LayoutPanTestKt.testScrollReportRetirement(trial.canvas, trial.list, trial.reports, lifted);
        }
        new CanvasHandoffTest().directGestureWithReportInFlight();
        new CanvasHandoffTest().swappedIndices();
        new CanvasHandoffTest().secondaryChanges();
        new CanvasHandoffTest().ownerLift();
        new CanvasHandoffTest().ownerMissing();
        new CanvasHandoffTest().missingAtUp();
        new CanvasHandoffTest().undecidedLift();
        new CanvasHandoffTest().edgeRelease();
        new CanvasHandoffTest().listRenewedBeforeFirstMove();
        new CanvasHandoffTest().rejectedNativeRestart();
        new CanvasHandoffTest().retiredListDoesNotRestartSheet();
        new CanvasHandoffTest().listRemovedBeforeSheet();
        new CanvasHandoffTest().snapAfterCancel();
        new CanvasHandoffTest().horizontalSnap();
        new CanvasHandoffTest(false).interruptedHorizontalSnap();
        new CanvasHandoffTest(false).wheelAfterSnappedDrag();
        for (var action : Interruption.values()) new CanvasHandoffTest(false).interruptedSnap(action);
        new CanvasHandoffTest().sheetOverCoveredPage();
        new CanvasHandoffTest().smoothRevealInSheet();
        new CanvasHandoffTest().sheetRemovedBeforeLift();
        new CanvasHandoffTest().sheetReplacedDuringDrag();
        new CanvasHandoffTest().interruptedAfterRemoval();
        new CanvasHandoffTest().replaceDraggingList(false);
        new CanvasHandoffTest().replaceDraggingList(true);
        new CanvasHandoffTest().sheetRemovedWithScrollWrite();
        new CanvasHandoffTest().sheetRemovedWithOtherAxisWrite();
        new CanvasHandoffTest().sheetRemovedDuringPress();
        new CanvasHandoffTest().unrelatedSyncDuringDrag();
        new CanvasHandoffTest().sheetRemovedDuringSnap();
        new CanvasHandoffTest().sheetRemovedAfterLift();
        new CanvasHandoffTest().flingAfterLift();
        new CanvasHandoffTest().hiddenPlacementFling(true);
        new CanvasHandoffTest().hiddenPlacementFling(false);
        new CanvasHandoffTest().sheetTakeover();
        new CanvasHandoffTest().cancelledOwnerSnap();
        new CanvasHandoffTest().cancelledOwnerFling();
        new CanvasHandoffTest().cancelledSecondary();
        new CanvasHandoffTest().cancelledSheetOwner();
        new CanvasHandoffTest().cancelledDrag();
        new CanvasHandoffTest().flingWithReportInFlight(FlingChange.INERT);
        VelocityTracker.yForTest.clear();
        System.out.println("CanvasHandoffTest passed");
    }
}
