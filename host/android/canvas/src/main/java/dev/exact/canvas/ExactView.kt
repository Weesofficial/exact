package dev.exact.canvas

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.RectF
import android.graphics.fonts.Font
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import android.view.ViewTreeObserver
import java.io.File
import java.nio.IntBuffer

/** Canvas reader for exact2's op stream (host/painted/src/canvas.rs; LLP 1076 §3.3).
 * Rows are RenderNodes recorded on a worker (async=0: main) and retained until freed.
 * A scroll frame translates the scroller's row group without repainting it.
 */
class ExactView(context: Context, private val live: Boolean, private val onFirst: () -> Unit) : View(context) {
    /** Keys and text input reach the app (the activity's [ExactActivity.input]); see [Keys]. */
    var keys: Keys? = null
    /** The stream's platform elements (op 28). */
    var natives: Natives? = null
        set(value) {
            field?.retiring = null
            field?.origins = null
            field = value
            value?.origins = nativeOrigins
            value?.retiring = { contacts.retired(it) }
        }
    /** The app's text fields, each the platform's own ([Fields], LLP 1115.001 D8): op 28, kind 4, draws one. */
    internal var fields: Fields? = null
    /** The app's bars, over this view ([Bars], LLP 1115.001 D11): told with the stream they belong to. */
    internal var bars: Bars? = null
    /** Delivers the stream's accessibility tree ([Access], LLP 1115.001 D13); owner=0 also checks service availability. */
    internal var access: ((IntArray) -> Unit)? = null
    private var accessible = false
    private var accessAgain = false
    internal fun accessible(on: Boolean) {
        if (on) { accessible = true; accessAgain = true; invalidate() } else if (accessible) { accessible = false; Native.accessOff() }
    }
    /** The row whose body [ingest] is in (0: none), and the elements the unrowed stream names. */
    private val flatAlpha = (context as Activity).intent.getStringExtra("flatalpha") != "0"
    private var ingestRow = 0
    /** Each row's top in stream pixels and scroller group (0: none), used by [rowShows]. */
    private val rowTop = android.util.SparseIntArray()
    private val rowGroup = android.util.SparseIntArray()
    private var ingestGroup = 0
    private val ingestGroups = ArrayList<Int>(4)
    private val liveGroups = HashSet<Int>()
    private val recordedGroups = HashSet<Int>()
    private val fieldMatrix = android.graphics.Matrix()
    /** offscreen=0: a layer's dash is recorded each frame wherever its row is, to compare ([Layers.rowShows]). */
    private val skipOffscreen = (context as Activity).intent.getStringExtra("offscreen") != "0"

    /** Each kept row's recorded height and width (px). */
    private val rowTall = android.util.SparseIntArray(); private val rowWide = android.util.SparseIntArray()

    /** Shows rows within a margin of one third of the view after pending scrolls; undrawn rows count as visible. */
    private fun rowShows(row: Int): Boolean {
        // Sparse arrays of ints (a top as its float's bits): a stream names every row it draws, and a HashMap boxed
        // each key and value (two entries a row a stream).
        val k = rowTop.indexOfKey(row)
        if (k < 0) return true
        val y = java.lang.Float.intBitsToFloat(rowTop.valueAt(k))
        val at = y + groupOffsetY(rowGroup.get(row, 0))
        val margin = height / 3f
        return at + rowTall.get(row, height) > -margin && at < height + margin
    }
    private val unrowedSeen = HashSet<Int>()
    private val nativeLayerRows = ArrayList<Pair<Int, Int>>()
    internal var started = false
    private var ops: IntBuffer? = null
    private var first = true
    private val fonts = java.util.concurrent.ConcurrentHashMap<Int, Font>()
    private val images = HashMap<Int, Bitmap>()
    private val animated = HashMap<Int, android.graphics.drawable.AnimatedImageDrawable>()
    private val rowDrawings = RowDrawings {
        resolving(Player(fonts)).also { it.width = width; it.height = height; it.window.set(main.window) }
    }
    private val rows = HashMap<Int, android.graphics.RenderNode>()
    private val retirement = RowRetirement()
    private val pending = retirement.pending
    private val cancelled = HashSet<Int>()
    /** Each scroller's rows, one RenderNode, moved (translated) on frames exact2 did not paint. */
    private val groups = HashMap<Int, android.graphics.RenderNode>()
    internal val nativeOrigins = PaintedOrigins()
    /** The copies of [images], [animated] and [slots] a row recorded on the worker reads: shared by the rows a stream
     * records until the map changes (a fast fling records many rows a frame; a copy each cost the main thread ~5%). */
    private var picturesCopy: Map<Int, Bitmap>? = null
    private var playingCopy: Map<Int, android.graphics.drawable.AnimatedImageDrawable>? = null
    private var heldCopy: Map<Int, android.graphics.RenderNode>? = null
    /** Nodes exact2's reader animates, sampled every frame while any plays. */
    private val layers: Layers = Layers({ node, ops, ox, oy, memo, scale ->
        // A layer recorded again (a dash phase, a colour, a pixelated image's scale, a drawing HWUI let go): its paths
        // are read once. Through [relayer], as the drawing HWUI let go is recorded while [main] replays a row.
        val c = node.beginRecording()
        relayer.memo = memo; relayer.layerScale = scale
        try { relayer.replayAt(c, IntBuffer.wrap(ops), 0, ops.size, ox, oy, node, fallback = layerFallback(layers.recordingRow, node, relayer.window)) } finally { relayer.memo = null; relayer.layerScale = 1f }
        node.endRecording()
    }) { fonts[it] }.also { it.origins = nativeOrigins; if (skipOffscreen) it.rowShows = Layers.RowShows { row -> rowShows(row) } }
    /** layerbounds=0: layers' nodes cover everything, unclipped (each move or fade damages the window), to compare. */
    private val layerBounds = (context as Activity).intent.getStringExtra("layerbounds") != "0"
    private val bounds = Bounds().also { it.row = { id -> rows[id] }; it.slot = { id -> slots.nodes[id] } }
    private val measured = RectF()
    private val placed = android.graphics.Rect()
    @Volatile internal var deviceScale = Device.scale(context) // the scale ExactActivity.window last told exact2
    /** Resolve the stream's node references against the live scene. */
    private fun resolving(p: Player): Player {
        p.origins = nativeOrigins; p.density = { deviceScale }
        p.dotsAtOnce = (context as Activity).intent.getStringExtra("dots") != "0"
        p.layer = { id -> layers.drawn(id)?.also { slots.refill(Slots.layer(id)) } }
        p.shared = { shared.node(it) }
        p.image = { images[it] }
        p.animated = { animated[it] }
        p.native = { natives?.node(it) ?: fields?.node(it) }
        fun row(id: Int) = rows[id]?.let { slots.refill(id); rowDrawings.drawn(it) }
        p.row = { id -> row(id) ?: pending[id]?.let { row(it) } }
        p.group = { id -> groups.getOrPut(id) { android.graphics.RenderNode("exact group").apply { setClipToBounds(false) } } }
        p.holder = { id -> scrolling.holder(id) }
        p.slot = { slots.nodes[it] }
        return p
    }
    private val main: Player = resolving(Player(fonts)).also { it.onGroupRecorded = { id -> recordedGroups.add(id) } }
    /** Records a layer again from its kept drawing ([Layers]), which can come while [main] replays a row: a Player's
     * scratch state is one replay's. */
    private val relayer: Player = resolving(Player(fonts))
    private val background = Player(fonts).also { it.origins = nativeOrigins; it.density = { deviceScale } }
    private val shared = SharedElements(main, { images[it] }, layers::mapShared, layers::sharedOpacity) { id, rect ->
        rect.offset(groupOffsetX(id), groupOffsetY(id))
    }
    /** Each picture's slot; its own Player records one again while [main] may be mid-replay. */
    private val slots = Slots(Player(fonts).also { p -> p.image = { images[it] }; p.animated = { animated[it] } },
        { images.containsKey(it) }).also { it.changed = { heldCopy = null } }
    private val worker = java.util.concurrent.Executors.newSingleThreadExecutor()
    private val completions = android.os.Handler(Looper.getMainLooper())
    private val async = (context as Activity).intent.getStringExtra("async") != "0"
    /** Timers, and the paint a scroll owes once it pauses (only then the collection pass it left behind). */
    private val timer = Runnable { if (running && prefetch && Native.owed()) Native.refine(-1, 0f); pump() }
    /** step or pump took this frame's stream: onDraw replays it without asking again. */
    private var taken = false
    /** The last owner publication changed only retained nodes or their translations. */
    private var rootRetained = false
    /** An ownerless async boot ([Native.startAsync]), or a cold owner boot that holds the first draw. */
    var booting = false
    // The first app frame dismisses the starting window even if the reader has nothing to draw yet ([Owner.coldDraw]).
    private val bootDraw = ViewTreeObserver.OnPreDrawListener { owner?.coldDraw(this) ?: !booting }
    /** The window's size in pixels, which a host that boots here boots in ([Native.start]). */
    var window = 0 to 0
    /** What the host says to draw around the page ([Native.chrome]), when exact2 runs here: told as it changes. */
    var chrome: (IntArray) -> Unit = {}
    /** What exact2 asks of the platform ([Native.requests], LLP 1115.001 D5), when it runs here: taken after each
     * turn and whenever it wakes this thread ([asking]). With an [owner], the owner takes them. */
    internal var asked: (IntArray) -> Unit = {}
    private fun asking() { Native.requests()?.let(asked) }
    /** exact2's own thread, when it has one ([Owner]); null: exact2 runs here, on the main thread. */
    internal var owner: Owner? = null
        set(value) { field = value; value?.timerReader(this) }
    internal var touchDown = false
    private var timerApplied = 0L
    /** When the ingest of the streams [timerReport] tells of began and ended (`System.nanoTime`), 0 when none. */
    private var ingestBegan = 0L
    private var ingestEnded = 0L
    private var timerIdlePosted = false
    internal fun timerReport() {
        val o = owner
        if (o != null) {
            o.timerReport(this, touchDown || scrolling.timerActive, samplerPosted, timerApplied, ingestBegan, ingestEnded)
            ingestBegan = 0L; ingestEnded = 0L
        }
        else if (started && Native.timerObservation(touchDown || scrolling.timerActive, samplerPosted, false, false)) pump()
    }
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) touchDown = true
        if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL) touchDown = false
        return try { contacts.dispatch(event) { super.dispatchTouchEvent(event) } } finally { timerReport() }
    }
    /** Scrolls sent to the owner that no published stream includes yet, and the feed's group with its translation in
     * the last stream: the group is drawn that far moved, less what the owner has yet to apply. */
    private var mainSeq = 0
    private val sent = ArrayDeque<Pair<Int, Float>>()
    private var feed = 0
    private var feedBaseX = 0f
    private var feedBaseY = 0f
    /** A 1x1 view whose invalidation draws a frame without re-recording this one (a move). */
    var ticker: View? = null

    /** retain=0: every new stream draws the whole view again (one display list: HWUI damages the window), to compare.
     * Otherwise a stream whose top level is the last one's ([Structure]) records only what changed in place: kept rows
     * again into their predecessor's node, the groups whose rows changed; the view's own drawing stands, and HWUI's
     * damage is those nodes. */
    private val retain = (context as Activity).intent.getStringExtra("retain") != "0"
    private val structure = Structure()
    private var rootSig: IntArray? = null
    private val groupSigs = HashMap<Int, IntArray>()
    /** Each kept row's node, named (a row recorded again in place keeps its predecessor's name). */
    private val tokens = HashMap<Int, Int>()
    private var nextToken = 1

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val parent = parent as? View ?: return
        main.window.set(-left.toFloat(), -top.toFloat(), (parent.width - left).toFloat(), (parent.height - top).toFloat())
        relayer.window.set(main.window)
    }

    /** The view's size is never told to exact2 (LLP 1115.001 D3.3): the activity tells it the window and its insets,
     * the presenter places the page in it, and the view is laid out there ([ExactActivity.chrome]). */
    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        main.width = w; main.height = h
        relayer.width = w; relayer.height = h
        if (owner != null || started || w == 0 || h == 0) return
        if (booting) {
            // exact2 booted (and painted its first frame) while the activity was set up.
            started = traceSection("exact adopt") { Native.adopt() }
        } else {
            val dir = context.filesDir.absolutePath
            val store = context.noBackupFilesDir.absolutePath
            try { Native.hardwarePictures(hwbuf) } catch (e: UnsatisfiedLinkError) { }
            Native.trust(context.applicationContext)
            Native.assets(context.applicationContext.assets)
            HttpNetworkWatch.start(context.applicationContext)
            started = Native.start(window.first, window.second, Device.scale(context), dir, store, live)
        }
        // Executor replies and decoded images wake the main looper; poll drains them. A wake with no turn to take
        // still owes the next timer (a dev loop's next poll among them). The GPU module's acquisitions wake it too.
        wakes = Wakes(Looper.getMainLooper().queue) { index ->
            if (index == Wakes.ACQUIRED) Native.acquired(running) else {
                val turn = Native.poll()
                asking()
                if (turn) pump() else schedule()
            }
        }.also { it.sync() }
        invalidate()
    }

    /** The host's wake descriptors this view watches on the main looper (owner=0), until it leaves its window: a view
     * made after it (the activity made again) watches its own, and this one must not take that one's streams. */
    private var wakes: Wakes? = null

    /** Whether the activity is started. Stopped, only tasks run; frames and layer sampling wait for its return. */
    private var running = true

    /** The activity stopped ([on] false) or started again. The host is told only by the view that reads it
     * ([host]): the view of an activity that was replaced stops itself and leaves the host to its successor. */
    fun running(on: Boolean, host: Boolean = true) {
        // The owner first, whatever this view believes: it may have been stopped under the view before this one.
        if (host) owner?.running(on)
        if (on == running) return
        running = on
        if (on) {
            contacts.resume()
            if (started) { playLayers(); if (owner == null) pump() }
            return
        }
        val frames = android.view.Choreographer.getInstance()
        scrolling.stopped()
        contacts.stop()
        touching(false) // a stopped activity hears no lift
        frames.removeFrameCallback(turn); turnPosted = false
        frames.removeFrameCallback(sampler); samplerPosted = false
        frames.removeFrameCallback(holder); removeCallbacks(unpin); holdScheduled = false; holdFrom = 0L; owner?.held(false)
        removeCallbacks(timer); removeCallbacks(refiner)
        pendingStream = null
        if (host && owner == null && started) schedule()
    }

    /** A finger's scroll, its fling and its ends ([Scrolling], LLP 1115.001 D7), and the fingers past a touch's first. */
    private val scrolling = Scrolling(this)
    internal val fingers = Fingers(this, scrolling)

    internal val textSelection = TextSelection(this)
    internal val contacts = Contacts(this, scrolling)
    internal fun hold(e: MotionEvent?) = contacts.hold(e)
    internal fun cancelContact(x: Float, y: Float, tool: Int) = contacts.scrollClaimed(x, y, tool)

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        // Where the platform delivers the touch, before [Contacts] gives it to a scroll, a field or a hosted view.
        if (e.actionMasked == MotionEvent.ACTION_DOWN) touching(true)
        val taken = textSelection.touch(e) || contacts.touch(e)
        if (e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL) touching(false)
        return taken
    }

    /** exact2 is told whether a touch is down on this view ([Native.touching]). */
    private fun touching(on: Boolean) {
        if (!started) return
        val o = owner
        if (o != null) o.touching(on) else if (Native.touching(on)) pump()
    }

    /** A mouse's wheel with `ctrl` held zooms the zoomable scroller under the pointer about it (LLP 1057.001.000 §5),
     * as a desktop's does: a notch is the platform's scroll distance, in points. */
    override fun onGenericMotionEvent(e: MotionEvent): Boolean {
        if (e.actionMasked != MotionEvent.ACTION_SCROLL || e.metaState and android.view.KeyEvent.META_CTRL_ON == 0 ||
            !e.isFromSource(android.view.InputDevice.SOURCE_CLASS_POINTER) || !started) return super.onGenericMotionEvent(e)
        val notch = android.view.ViewConfiguration.get(context).scaledVerticalScrollFactor / Device.scale(context)
        val (x, y, dy) = Triple(e.x, e.y, -e.getAxisValue(MotionEvent.AXIS_VSCROLL) * notch)
        val o = owner
        if (o != null) o.call { Native.zoomWheel(x, y, dy) } else { Native.zoomWheel(x, y, dy); pump() }
        return true
    }

    /** The hit reply follows the down on the engine's thread. */
    internal fun ask(x: Float, y: Float, then: (IntArray) -> Unit) {
        val o = owner
        if (o != null) o.under(x, y) { u, at -> scrolling.replied(u, at); then(u) } else then(Native.under(x, y))
    }

    /** [Native.snapsAround], on exact2's thread when it has one. */
    internal fun snapsAround(id: Int, vertical: Boolean, release: Float, projected: Float, then: (IntArray) -> Unit) {
        val o = owner
        if (o != null) o.snapsAround(id, vertical, release, projected, then) else then(Native.snapsAround(id, vertical, release, projected))
    }

    /** Whether the touch that is down is a hosted field's that asked to keep it ([Fields.keeps]): no scroll takes it. */
    internal fun fieldKeeps() = contacts.fieldKeeps

    /** exact2 asks the software keyboard ([Requests], kind 6): hidden ([state] 0), or shown for an input (1) or a
     * textarea (3). For a hosted field ([field], LLP 1115.001 D8) the field takes the focus and shows its keyboard
     * only when editable ([state] != 0); a read-only hosted field keeps its focus with the keyboard hidden. For one
     * exact2 paints, this view's ([Keys]). */
    internal fun keyboard(state: Int, field: Int) {
        val hosted = fields
        // A field in a frame's page took the focus from exact2's: the keyboard up is the page's.
        if (state == 0 && rootView.findFocus() is android.webkit.WebView) { hosted?.blur(false); keys?.show(0, hide = false) }
        else if (field != 0 && hosted != null) { keys?.show(0, hide = false); hosted.focus(field, keyboard = state != 0) }
        else { hosted?.blur(state == 0); keys?.show(state) }
    }

    /** exact2 runs here (owner=0) and was told something of a field: what that changed is drawn. */
    internal fun turned() = pump()

    /** exact2 has heard a touch's down and not yet its end. */
    private var heard = false

    /** Forward a touch in view pixels. A negative [wait] uses the action's usual wait in milliseconds. */
    internal fun forward(action: Int, x: Float, y: Float, tool: Int, wait: Long, at: Long, history: MotionEvent? = null, sample: Int = Int.MAX_VALUE) {
        // A scroll that takes a hosted field's touch cancels it in the field: exact2 never heard of it.
        if (action == 3 && fields?.cancel() == true) return
        // Nor is a touch whose end exact2 has heard cancelled there: one that lifted before exact2's answer for its
        // down came, and became a scroll when the answer did ([Scrolling.caughtUp]).
        if (action == 3 && !heard) return
        if (action == 0) heard = true else if (action == 1 || action == 3) heard = false
        val o = owner
        // A press or release waits for exact2's answer within this frame, as a click handler holds the main thread; a
        // drag's moves barely wait, so the drag keeps its frames.
        if (o != null) {
            if (!started) return
            // A press wakes the GPU ([Warm]) and does not wait for exact2's answer (what a press shows, if anything,
            // comes with the next frame): no frame is held by the wait, and the release's response finds the GPU
            // awake (warm=0: the press waits, as a release does).
            val press = action == 0 && warm
            if (action == 2) { o.dragInput(); armHold() } else o.input()
            if (press) {
                warmer.poke(); holdFrames = 0
                android.view.Choreographer.getInstance().removeFrameCallback(holder); holdScheduled = false; armHold()
                o.held(true)
            }
            if (action == 1 || action == 3) { holdFrom = 0L; removeCallbacks(unpin); if (holdScheduled) { android.view.Choreographer.getInstance().removeFrameCallback(holder); holdScheduled = false } }
            val answered = o.touch(action, x, y, tool, if (wait >= 0) wait else if (press) 0L else if (action == 2) 2L else releaseWait, at, history, scrolling.onHeightRelease(action), scrolling.onPaired(sample))
            if (action == 1 || action == 3) o.held(false)
            if (answered) publish()
            return
        }
        val paired = scrolling.onPaired(sample)
        history?.forwardHistory(tool) { h -> scrolling.heard(null, paired, h) }
        scrolling.heard(Native.touch(action, x, y, tool, at), paired)
        // A frame only when the touch changed what exact2 draws (a down on a plain row changes nothing).
        if (started) pump()
    }

    /** The reader moved scroller [id] by ([dx], [dy]) px ([Scrolling]): exact2 is told, on its thread or here. The
     * move's number among those sent to exact2's thread (each stream names the last it includes), or 0 where exact2
     * runs here and has taken it. */
    internal fun scrolled(id: Int, dx: Float, dy: Float, rev: Int): Int {
        if (dy != 0f) travelled(dy)
        val o = owner
        if (o == null) {
            Native.scrolled(id, dx, dy, rev)
            Native.scrollers()?.let { scrolling.told(it) }
            step()
            return 0
        }
        val s = ++mainSeq
        o.scrolled(id, dx, dy, rev, s)
        return s
    }

    /** A scroller with no node of its own moved: this frame waits a moment for exact2's paint of it, as it does for
     * a drag's moves, so the content keeps up with the finger. */
    internal fun awaitScrolled() {
        val o = owner ?: return
        if (o.answer(2L) {}) publish()
    }

    /** Scroller [id]'s rows' node, once a stream drew them. */
    internal fun group(id: Int): android.graphics.RenderNode? = groups[id]
    internal fun groupOffsetX(id: Int): Float {
        var x = 0f; var cur = id
        while (cur != 0) { groups[cur]?.let { x += it.translationX }; cur = structure.groupParents[cur] ?: 0 }
        return x
    }
    internal fun groupOffsetY(id: Int): Float {
        var y = 0f; var cur = id
        while (cur != 0) { groups[cur]?.let { y += it.translationY }; cur = structure.groupParents[cur] ?: 0 }
        return y
    }
    internal fun groupParentOffsetX(id: Int): Float = groupOffsetX(structure.groupParents[id] ?: 0)
    internal fun groupParentOffsetY(id: Int): Float = groupOffsetY(structure.groupParents[id] ?: 0)
    internal fun hasParentGroup(id: Int): Boolean = structure.groupParents.containsKey(id)
    internal fun fieldVisible(node: android.graphics.RenderNode, w: Float, h: Float, out: RectF): Boolean {
        out.set(0f, 0f, w, h)
        return nativeOrigins.transform(node, fieldMatrix, out)
    }
    private fun retireGroups() {
        val it = groups.entries.iterator()
        while (it.hasNext()) {
            val (id, node) = it.next()
            if (id !in liveGroups) { node.discardDisplayList(); it.remove() }
        }
    }
    /** A frame that draws what moved, with nothing recorded again. */
    internal fun tick() { ticker?.invalidate() }
    /** The view's own drawing is recorded again from the last stream (what it names changed). */
    internal fun again() { invalidate() }

    override fun onKeyDown(keyCode: Int, event: android.view.KeyEvent): Boolean =
        keys?.down(event)?.also { if (it) pump() } ?: super.onKeyDown(keyCode, event)

    override fun onKeyUp(keyCode: Int, event: android.view.KeyEvent): Boolean =
        if (keys?.up(event) == true) { pump(); true } else super.onKeyUp(keyCode, event)

    override fun onKeyMultiple(keyCode: Int, repeatCount: Int, event: android.view.KeyEvent): Boolean =
        keys?.multiple(event)?.also { if (it) pump() } ?: super.onKeyMultiple(keyCode, repeatCount, event)

    override fun onCheckIsTextEditor(): Boolean = keys?.editing() ?: false

    override fun onCreateInputConnection(info: android.view.inputmethod.EditorInfo): android.view.inputmethod.InputConnection? =
        keys?.connection(info)

    override fun onDraw(canvas: Canvas) {
        if (!started || !running) return
        val owned = owner != null
        if (owned) takeOwned() else if (taken) taken = false else take()
        traceSection("exact replay") {
            ops?.let { main.replay(canvas, it, 0, it.limit()); nativeOrigins.publishing = false; natives?.placeFrames(); fields?.place(); retireGroups() }
            shared.draw(canvas)
            textSelection.draw(canvas)
        }
        presents.drew()
        // The first frame after startup counts even with no page ops (an empty page, or only bars).
        // Its mark goes before any turn this frame schedules.
        // Asynchronous: a traversal this frame schedules (rows made on the worker draw at the next) holds posted
        // messages behind its barrier, and the mark then waited for that frame, which waits for this one's on
        // RenderThread (30-45 ms, the first with text): 82 ms where the same launch otherwise marked 47.
        if (first) {
            first = false
            owner?.endColdDraw()
            viewTreeObserver.removeOnPreDrawListener(bootDraw)
            android.os.Handler.createAsync(android.os.Looper.getMainLooper()).post(onFirst)
            if (warm) postDelayed({ warmer.prepare() }, 300)
        }
        if (blessing) { blessing = false; android.os.Handler.createAsync(android.os.Looper.getMainLooper()).post(bless) }
        if (!owned) schedule()
    }

    /** Whether exact2 is to be told of the next drawing: the running generation's boot is good once this view drew it
     * without crashing (LLP 1030.006 D5), and exact2 answers whether it still waits for one ([Native.drew]). */
    private var blessing = true
    private val bless = Runnable {
        val o = owner
        blessing = if (o != null) o.sync(false) { Native.drew() } else Native.drew()
    }

    /** A signed update activated: its boot is good once drawn too. */
    internal fun blessNext() { blessing = true; invalidate() }

    /** The owner booted (or could not). */
    fun ownerStarted(ok: Boolean) {
        booting = false
        if (!ok) viewTreeObserver.removeOnPreDrawListener(bootDraw)
        started = ok
        contacts.started()
        invalidate()
    }

    /** A publication waits for attachment: hosted Compose views need a window before they measure. */
    fun onPublished() { if (isAttachedToWindow) publish() else post { publish() } }

    /** What the owner published, drawn; whether there was any. */
    internal fun publish(): Boolean {
        if (!started || worker.isShutdown) return false
        if (!takeOwned()) return false
        if (rootRetained) ticker?.invalidate() else invalidate()
        return true
    }

    /** While a press is held (up to [HOLD_MS]), the GPU is poked ([Warm]) every [holdEvery] frames, as a platform
     * press's ripple draws every frame: poked only at the press, the GPU went idle again before a 60 ms tap's release,
     * and the response frame's first submit took 1-4.4 ms (Pixel 10 Pro XL), 0.6-0.9 ms kept warm. Every third frame
     * kept it as warm as every frame for a fraction of the CPU (warmhold=N: every N frames; 0: only at the press). */
    private val holdEvery = (context as Activity).intent.getStringExtra("warmhold")?.toIntOrNull() ?: 3
    private var holdFrom = 0L; private var holdFrames = 0; private var holdScheduled = false
    private val unpin = Runnable { holdFrom = 0L; owner?.held(false) }
    private val holder = android.view.Choreographer.FrameCallback { holdScheduled = false; hold() }
    private fun armHold() {
        holdFrom = System.nanoTime()
        if (warm && holdEvery > 0) { if (!holdScheduled) hold() } else { removeCallbacks(unpin); postDelayed(unpin, HOLD_MS) }
    }
    private fun hold() {
        if (!warm || holdEvery <= 0 || holdFrom == 0L) return
        if (System.nanoTime() - holdFrom > HOLD_MS * 1_000_000) { owner?.held(false); return }
        if (holdFrames > 0 && holdFrames % holdEvery == 0) warmer.poke()
        holdFrames++
        if (!holdScheduled) { holdScheduled = true; android.view.Choreographer.getInstance().postFrameCallback(holder) }
    }
    private val HOLD_MS = 400L
    private val warmer = Warm()
    /** wait=N: a release waits N ms for exact2's answer (Exact.WAIT_MS by default), to compare. */
    internal val releaseWait = (context as Activity).intent.getStringExtra("wait")?.toLongOrNull() ?: Exact.WAIT_MS
    /** Each picture exact2 asked about, reported when it reaches the screen (LLP 1003.001 D9). */
    private val presents = Presents(this, { owner?.queue?.isNotEmpty() ?: true }) { t, at ->
        owner?.presented(t, at) ?: run { if (Native.picturePresented(t, at)) pump() }
    }
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (owner?.awaitingColdDraw == true) viewTreeObserver.addOnPreDrawListener(bootDraw)
        presents.attach(); viewTreeObserver.addOnDrawListener(warmer)
    }
    internal fun stopMainWakes() {
        owner?.endColdDraw()
        removeCallbacks(timer)
        wakes?.close()
        wakes = null
    }
    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnPreDrawListener(bootDraw)
        presents.detach(); viewTreeObserver.removeOnDrawListener(warmer)
        running(false, host = false)
        stopMainWakes()
        scrolling.stopped()
        val frames = android.view.Choreographer.getInstance()
        for (callback in listOf(laterFrame, regroupFrame, turn, sampler, holder)) frames.removeFrameCallback(callback)
        laterPosted = false; regrouping = false; turnPosted = false; samplerPosted = false; holdScheduled = false; holdFrom = 0L; removeCallbacks(unpin); owner?.held(false)
        warmer.destroy()
        worker.shutdown()
        super.onDetachedFromWindow()
    }
    /** warm=0: a press that changes nothing draws no frame, to compare. */
    private val warm = (context as Activity).intent.getStringExtra("warm") != "0"

    /** Every stream the owner published since the last take: each paint ingested in order, the last move applied after
     * the last paint; the feed's group then drawn where the scrolls the owner has not applied put it. */
    private fun takeOwned(): Boolean {
        if (!running) return false
        val o = owner ?: return false
        val began = System.nanoTime()
        var any = false
        var painted = false
        var allQuiet = true
        var publication = timerApplied
        var move: Owner.Pub? = null
        while (true) {
            val next = o.queue.peek() ?: break
            if (next.ops != null && natives?.prepare(next.ops, structure) { post { publish() } } == false) break
            val p = o.queue.poll() ?: break
            any = true
            publication = p.publication
            presents.ingested(p.picture)
            // The fields first: the stream that came with them draws their nodes.
            p.fields?.let { fields?.told(it) }
            p.bars?.let { bars?.told(it) }
            p.access?.let { access?.invoke(it) }
            val ops = p.ops
            if (ops != null) {
                if (p.move) { move = p; applyMoveTracks(ops) } else {
                    move = null; painted = true; feedNext = p.feed; applyStream(ops); feedBaseX = 0f; feedBaseY = 0f
                    if (!retained(ops, recordGroups = allQuiet)) allQuiet = false
                }
                feed = p.feed
            }
            while (sent.isNotEmpty() && sent.first().first <= p.seq) sent.removeFirst()
            // What the reader's own scrolling was told with this stream, in the streams' order.
            scrolling.acked(p.seq)
            p.scrollers?.let { scrolling.told(it, p.publication) }
        }
        val moveOps = move?.ops
        if (moveOps != null) {
            applyMove(moveOps)
            groups[feed]?.let { feedBaseX = it.translationX; feedBaseY = it.translationY }
        }
        if (any) { placeScrolled(); textSelection.refresh() }
        if (coverTrace && painted) traceNewRows()
        rootRetained = allQuiet
        // The root display list stands. All of its changed children have published their new placements.
        if (painted && rootRetained) { nativeOrigins.publishing = false; natives?.placeFrames(); fields?.place(); retireGroups() }
        timerApplied = publication
        if (any) { ingestBegan = began; ingestEnded = System.nanoTime() }
        timerReport()
        return any
    }

    /** Compare the root and group recordings after a publication or row completion. Once a paint in this drain
     * needs a root draw, [onDraw] records the latest groups with it. */
    private fun retained(stream: IntBuffer, recordGroups: Boolean = true): Boolean {
        val root = structure.read(stream, { main.native(it)?.uniqueId ?: 0L }, ::rowToken)
        val same = retain && !structure.opaque && root.contentEquals(rootSig)
        rootSig = root
        if (same && recordGroups) {
            recordedGroups.clear()
            for (g in structure.groups) {
                val id = g[0]
                if (id in recordedGroups || structure.groupSigs[id]?.contentEquals(groupSigs[id]) == true) continue
                if (!recordGroup(stream, g, "exact group again")) return false
            }
        }
        groupSigs.clear(); groupSigs.putAll(structure.groupSigs)
        return same
    }

    private fun rowToken(id: Int) = tokens[id] ?: pending[id]?.let { tokens[it] } ?: -id

    private fun recordGroup(stream: IntBuffer, range: IntArray, trace: String): Boolean {
        val node = groups[range[0]] ?: return false
        traceSection(trace) { main.recordGroup(stream, range, node) }
        return true
    }

    /** After a stream, and each move of the reader's own, which may make none ([Owner]): the feed, the scrollers' rows,
     * the hosted fields and a view lent to another element. */
    internal fun placeScrolled() { scrolling.place(); placeFeed(); fields?.place(); Formas.placed() }

    private fun placeFeed() {
        val g = groups[feed]
        if (g != null && scrolling.shift(feed) == null) nativeOrigins.translate(g, feedBaseX, feedY())
        nearNatives()
        if (g == null) return
        // cover=1: how far the view reaches past the feed's drawn rows (px, either side), a trace counter.
        if (coverTrace && reach()) {
            val y = feedY()
            val gap = Math.max(0f, Math.max((-y + height) - reachDown, reachUp - (-y)))
            android.os.Trace.setCounter("exact uncovered", gap.toLong())
            var missing = 0; var inView = 0; var orphan = 0
            var oldest = 0L
            val now = System.nanoTime()
            for (r in spans) if (r[1] > -y && r[0] < -y + height) {
                inView++
                if (r[2] == 0f) { missing++; if (r[3] == 0f) orphan++; oldest = Math.max(oldest, (now - (definedAt[r[4].toInt()] ?: now)) / 1000) }
            }
            android.os.Trace.setCounter("exact missing age us", oldest)
            android.os.Trace.setCounter("exact rows in view", inView.toLong())
            android.os.Trace.setCounter("exact rows missing", missing.toLong())
            android.os.Trace.setCounter("exact rows missing unknown", orphan.toLong())
        }
    }
    private val coverTrace = (context as Activity).intent.getStringExtra("cover") == "1"
    private val definedAt = HashMap<Int, Long>()
    private val traced = HashSet<Int>()
    /** cover=1: where the feed's rows first defined by the streams just taken lie from the view (px past its edge in
     * the direction they are: 0 in view), the nearest, and how many are in view. */
    private fun traceNewRows() {
        val b = ops ?: return
        val range = structure.groupRange(b, feed) ?: return
        val y = feedY()
        var nearest = Long.MAX_VALUE; var inView = 0; var n = 0
        var drawn = 0; var above = 0f; var below = 0f
        structure.forEachDirectRow(b, range) { i ->
            val id = b.get(i + 1)
            drawn++
            val t = f(b, i + 3) + y
            above = Math.max(above, -t); below = Math.max(below, t + (rows[id]?.height ?: 1) - height)
            if (definedAt.containsKey(id) && traced.add(id)) {
                n++
                val top = f(b, i + 3) + y
                val bottom = top + (rows[id]?.height ?: 1)
                val d = when { bottom < 0 -> -bottom; top > height -> top - height; else -> 0f }.toLong()
                if (d == 0L) inView++
                nearest = Math.min(nearest, d)
            }
        }
        android.os.Trace.setCounter("exact group rows", drawn.toLong())
        android.os.Trace.setCounter("exact group above px", above.toLong())
        android.os.Trace.setCounter("exact group below px", below.toLong())
        if (n > 0) {
            android.os.Trace.setCounter("exact new rows", n.toLong())
            android.os.Trace.setCounter("exact new rows in view", inView.toLong())
            android.os.Trace.setCounter("exact new row nearest px", nearest)
        }
    }

    /** lazy=0: every platform element has its view for as long as the stream keeps its row, to compare. Otherwise a
     * row's WebView or module view exists while the row is within [Structure.NEAR_AHEAD] view heights of the view in the
     * direction of the scroll and [Structure.NEAR_BEHIND] the other way ([Natives.near]; half a view more to keep one). */
    private val lazyOn = (context as Activity).intent.getStringExtra("lazy") != "0"
    private val nearAhead = (context as Activity).intent.getStringExtra("nearahead")?.toFloatOrNull() ?: Structure.NEAR_AHEAD
    private val nearBehind = (context as Activity).intent.getStringExtra("nearbehind")?.toFloatOrNull() ?: Structure.NEAR_BEHIND
    private val nearKeepMore = (context as Activity).intent.getStringExtra("nearkeep")?.toFloatOrNull() ?: Structure.NEAR_KEEP
    /** Every scroll group's rows in the last stream: ids, tops in their group's coordinates, and group id. */
    private var feedIds = IntArray(64)
    private var feedTops = FloatArray(64)
    private var feedGroups = IntArray(64)
    private var feedCount = -1
    /** The feed's group in the stream being applied (the owner names it with the stream). */
    private var feedNext = 0
    private val nearShow = HashSet<Int>()
    private val nearKeep = HashSet<Int>()
    private val nearKnown = HashSet<Int>()
    private val nearSeen = HashSet<Int>()

    /** All grouped rows in the last stream, read once a stream so switching feeds keeps nested views live. */
    private fun feedRows() {
        feedCount = -1
        val n = natives ?: return
        if (!lazyOn) return
        val b = ops ?: run { n.everywhere(); return }
        var k = 0; var sawGroup = false; var cur = 0
        ingestGroups.clear()
        var i = 0; val lim = b.limit()
        while (i < lim) {
            when (b.get(i)) {
                20 -> { sawGroup = true; ingestGroups.add(cur); cur = b.get(i + 1) }
                21 -> cur = if (ingestGroups.isEmpty()) 0 else ingestGroups.removeAt(ingestGroups.lastIndex)
                17 -> if (cur != 0) {
                    if (k == feedIds.size) { feedIds = feedIds.copyOf(2 * k); feedTops = feedTops.copyOf(2 * k); feedGroups = feedGroups.copyOf(2 * k) }
                    feedIds[k] = b.get(i + 1); feedTops[k] = f(b, i + 3); feedGroups[k] = cur; k++
                }
            }
            i = structure.end(b, i)
        }
        if (!sawGroup) { n.everywhere(); return }
        feedCount = k
        n.lazy = true
    }

    /** Tell [natives] which rows are near the view as it is drawn now. */
    private fun nearNatives() {
        val n = natives ?: return
        if (feedCount < 0 || !n.nearing) return
        val h = height.toFloat()
        val up = (if (scrollV < 0f) nearAhead else nearBehind) * h
        val down = (if (scrollV > 0f) nearAhead else nearBehind) * h
        nearShow.clear(); nearKeep.clear(); nearKnown.clear(); nearSeen.clear()
        for (k in 0 until feedCount) {
            val id = feedIds[k]
            val top = feedTops[k] + groupOffsetY(feedGroups[k])
            val bottom = top + (rows[id]?.height ?: 1)
            nearKnown.add(id)
            if (bottom > -up - nearKeepMore * h && top < h + down + nearKeepMore * h) {
                nearKeep.add(id)
                if (bottom > -up && top < h + down) nearShow.add(id)
                if (bottom > 0f && top < h) nearSeen.add(id)
            }
        }
        n.near(nearShow, nearKeep, nearKnown, nearSeen)
    }

    /** Where the feed's group is drawn: the last stream's place, less the scrolls the owner has yet to apply; where a
     * finger moved it, the reader's own place for it ([Scrolling.shift]). */
    private fun feedY(): Float {
        scrolling.shift(feed)?.let { return it }
        var residual = 0f
        for ((_, d) in sent) residual += d
        return feedBaseY - residual
    }

    /** near=0: a row out of view when exact2 painted it records on the worker however soon the scroll brings it in.
     * Otherwise a new row within [Structure.NEAR_S] of travel of the view (where the stream draws it, in the direction of the
     * scroll) records here, as one in view does: on the worker it was drawn a frame or more after it came into view
     * (its group recorded again only once it was made), and at 24k dp/s rows come into view as they are built. */
    private val nearOn = (context as Activity).intent.getStringExtra("near") != "0"
    private val nearY = HashMap<Int, Float>()
    private var scrollV = 0f
    private var scrollAt = 0L

    /** The feed's rows' tops in [stream] (device px, where the view will draw them), when the scroll is fast. */
    private fun nearRows(stream: IntBuffer) {
        nearY.clear()
        if (!nearOn || !async || Math.abs(scrollV) * Structure.NEAR_S < height * 0.1f) return
        val range = structure.groupRange(stream, feed) ?: return
        var residual = 0f
        for ((_, d) in sent) residual += d
        structure.forEachDirectRow(stream, range) { i ->
            nearY[stream.get(i + 1)] = f(stream, i + 3) - residual
        }
    }

    /** Whether row [id], [h] px tall, is in view or comes into it within [Structure.NEAR_S] of the scroll. */
    private fun near(id: Int, h: Float): Boolean {
        val y = nearY[id] ?: return false
        val reach = Math.abs(scrollV) * Structure.NEAR_S
        val top = if (scrollV < 0) -reach else 0f
        val bottom = if (scrollV > 0) height + reach else height.toFloat()
        return y + h > top && y < bottom
    }

    /** The feed travelled [dy] px: its speed, which decides where rows are recorded and which are made first. */
    private fun travelled(dy: Float) {
        val now = System.nanoTime()
        val dt = (now - scrollAt) / 1e9f
        scrollAt = now
        scrollV = if (dt > 0.1f || dt <= 0f) 0f else scrollV * 0.6f + dy / dt * 0.4f
    }

    /** A driver's scroll of the feed by [dy] px ([ExactActivity.drive]): to exact2, on its thread or here. With an
     * owner, the feed's drawn rows move now. A finger's scroll is [Scrolling]'s. */
    fun scrollBy(dy: Float) {
        travelled(dy)
        scrolling.released()
        val o = owner
        if (o == null) { Native.scroll(dy); step(); return }
        val s = ++mainSeq
        sent.addLast(s to dy)
        o.scroll(dy, s)
        if (groups[feed] != null) { placeFeed(); fields?.place(); Formas.placed(); ticker?.invalidate() }
    }

    /** How far the feed's drawn rows reach from the view, down ([reachDown]) and up ([reachUp]), in the group's own
     * coordinates (device px); false when that is unknown. */
    private var reachDown = 0f
    private var reachUp = 0f
    private fun reach(): Boolean {
        val b = ops ?: return false
        val range = structure.groupRange(b, feed) ?: return false
        val y = feedY()
        val top = -y; val bottom = -y + height
        // The drawn rows, by top: a row still recording on the worker (nothing drawn in its place) ends the reach.
        spans.clear()
        structure.forEachDirectRow(b, range) { i ->
            val id = b.get(i + 1)
            val node = rows[id] ?: pending[id]?.let { rows[it] }
            val ry = f(b, i + 3)
            spans.add(floatArrayOf(ry, ry + (node?.height ?: 1).toFloat(), if (node != null) 1f else 0f,
                if (pending.containsKey(id)) 1f else 0f, id.toFloat()))
        }
        spans.sortBy { it[0] }
        var down = top
        for (r in spans) {
            if (r[1] <= down) continue
            if (r[0] > down + Structure.REACH_GAP || r[2] == 0f) break
            down = r[1]
        }
        var up = bottom
        for (r in spans.asReversed()) {
            if (r[0] >= up) continue
            if (r[1] < up - Structure.REACH_GAP || r[2] == 0f) break
            up = r[0]
        }
        reachDown = down; reachUp = up
        return true
    }
    private val spans = ArrayList<FloatArray>()

    /** tag=1: the feed's rows near the view as this frame draws them: `y=<feed y> h=<view h> | id:top:bottom:how ...`
     * (px from the view's top; how: D recorded, E a node with no drawing, P a row on the worker drawing its previous
     * node (p: that one has no drawing), M nothing to draw), and the stream's age. */
    fun tagState(): String {
        val b = ops ?: return "none"
        val range = structure.groupRange(b, feed) ?: return "nofeed"
        val y = feedY()
        val sb = StringBuilder()
        sb.append("y=").append(y.toInt()).append(" h=").append(height).append(" age=").append((System.nanoTime() - tookAt) / 1000).append(" |")
        structure.forEachDirectRow(b, range) { i ->
            val id = b.get(i + 1)
            val own = rows[id]
            val prev = pending[id]?.let { rows[it] }
            val node = own ?: prev
            val top = f(b, i + 3) + y
            val bottom = top + (node?.height ?: 0)
            if (bottom > -400 && top < height + 400) {
                val how = when {
                    own != null -> if (own.hasDisplayList()) "D" else "E"
                    prev != null -> if (prev.hasDisplayList()) "P" else "p"
                    else -> "M"
                }
                sb.append(' ').append(id).append(':').append(top.toInt()).append(':').append(bottom.toInt()).append(':').append(how)
            }
        }
        return sb.toString()
    }
    private var tookAt = 0L

    /** A deferred placement can now draw its fallback or completed row. */
    private var rowsReady = false
    private var rowPainted = false
    private var regrouping = false
    private val regroup = (context as Activity).intent.getStringExtra("regroup") != "0"
    /** Record each group that draws a completed row. A placement outside a group belongs to the view. */
    private val regroupFrame = android.view.Choreographer.FrameCallback {
        regrouping = false
        if (worker.isShutdown) return@FrameCallback
        if (!rowsReady) return@FrameCallback
        rowsReady = false
        val painted = rowPainted
        rowPainted = false
        val stream = ops ?: return@FrameCallback
        var pageChanged = structure.updateRows(::rowToken)
        if (!pageChanged) {
            recordedGroups.clear()
            for (g in structure.groups) {
                val id = g[0]
                if (id !in recordedGroups && id in structure.changedGroups && !recordGroup(stream, g, "exact group rows done")) pageChanged = true
            }
        }
        if (pageChanged) invalidate() else if (painted || structure.changedGroups.isNotEmpty()) tick()
    }

    private enum class Change { NONE, MOVE, GROUP, ROOT }
    private var pendingStream: Pair<IntBuffer, Long>? = null
    private fun take(vsync: Boolean = false): Change {
        if (!running) return Change.NONE
        var picture = pendingStream?.second ?: 0L
        val stream = pendingStream?.first ?: run {
            val fresh = traceSection("exact native frame") {
                Native.frame(vsync).also { if (it != null) picture = Native.presentToken() }
            }
            fresh?.let(IntBuffer::wrap)
        }
        if (stream != null && natives?.prepare(stream, structure) { post { pump() } } == false) {
            pendingStream = stream to picture
            return Change.NONE
        }
        pendingStream = null
        // The fields first: the stream that came with them draws their nodes; a statement may come with none.
        Native.fields()?.let { fields?.told(it) }
        Native.bars()?.let { bars?.told(it) }
        if (accessible) Native.access(accessAgain).also { accessAgain = false }?.let { access?.invoke(it) }
        // exact2 runs on this thread (owner=0): its bindings are checked here, as the owner checks them after a turn.
        Formas.turned()
        Native.chrome()?.let(chrome)
        stream ?: return Change.NONE
        presents.ingested(picture)
        val told = Native.scrollers()
        val move = stream.limit() > 0 && stream.get(0) == 22
        val change = if (move) {
            applyMove(stream); applyMoveTracks(stream); Change.MOVE
        } else {
            applyStream(stream)
            if (retained(stream)) Change.GROUP else Change.ROOT
        }
        told?.let { scrolling.told(it) }
        scrolling.place(); nearNatives()
        fields?.place()
        Formas.placed()
        textSelection.refresh()
        if (change == Change.GROUP) { nativeOrigins.publishing = false; natives?.placeFrames(); fields?.place(); retireGroups() }
        return change
    }

    /** The last stream, its scrollers' rows moved: nothing new to make. */
    private fun applyMove(stream: IntBuffer) {
        for (k in 0 until stream.get(1)) {
            val at = 2 + 3 * k
            groups[stream.get(at)]?.let { nativeOrigins.translate(it, f(stream, at + 1), f(stream, at + 2)) }
        }
    }

    /** What may follow a move's offsets: the clock and the tracks of layers whose plays changed since the last stream
     * (EXACT_MOVE_TRACKS: a row that came into view starts its animations). Every move's, in order. */
    private fun applyMoveTracks(stream: IntBuffer) {
        val from = 2 + 3 * stream.get(1)
        if (from >= stream.limit()) return
        traceSection("exact move tracks") {
            ingest(stream, from, stream.limit())
            // Sampled at the next frame, with every other layer (sampling them all here, per move, was 0.4 ms of the main
            // thread a move).
            playLayers()
        }
    }

    /** A new paint: what it announces made, then replayed by [onDraw]. */
    private fun applyStream(stream: IntBuffer) {
        nativeOrigins.publishing = true
        shared.begin(stream); streamFrame = true
        for (g in groups.values) nativeOrigins.translate(g, 0f, 0f)
        ops = stream
        tookAt = System.nanoTime()
        traceSection("exact ingest") {
            val freed = retirement.takeQueued()
            freed.removeAll { !free(it) }
            layers.flush { slots.gone(Slots.layer(it)); natives?.layerFreed(it) }
            unrowedSeen.clear()
            nativeLayerRows.clear()
            rowTop.clear(); rowGroup.clear(); ingestGroups.clear(); ingestGroup = 0; liveGroups.clear()
            nearRows(stream)
            // A row's platform view waits for [feedRows] to say where the row is (it gives every one its view when it cannot).
            natives?.lazy = lazyOn
            ingest(stream, 0, stream.limit())
            // A reference can precede its replacement drawing: bind the row to the final contents of the layer.
            for ((layer, row) in nativeLayerRows) layers.natives(layer) { owner, id -> natives?.retained(owner, id, row) }
            nativeLayerRows.clear()
            shared.finish()
            shared.releaseImages { id -> ingest(IntBuffer.wrap(intArrayOf(12, id)), 0, 2) }
            if (layers.playing() && layers.sample(System.nanoTime())) playLayers()
            // After the stream: a row drawn again under a new id names its elements before the old row lets them go.
            natives?.let { n -> for (id in freed) n.rowFreed(id); n.unrowed(unrowedSeen) }
            feedRows()
            placeLater()
            // The shared copies live for one stream: kept longer, they hold pictures exact2 has let go of from the GC.
            picturesCopy = null; playingCopy = null; heldCopy = null
        }
    }

    private fun free(id: Int): Boolean {
        // Still waiting to be made: it never is, but its slots' sets are recorded ([keepSlots]).
        laterRows.remove(id)?.let {
            val previous = pending.remove(id)
            if (!it.made) { it.made = true; keepSlots(it) }
            retirement.releasePrevious(previous)
        }
        rowTall.delete(id); rowWide.delete(id)
        if (retirement.keepIfDrawn(id)) return false
        if (pending.containsKey(id)) cancelled.add(id)
        else { rows.remove(id)?.discardDisplayList(); tokens.remove(id) }
        slots.gone(id)
        return true
    }

    /** A scroll step draws retained changes through the ticker and a changed root through this view. The rows it
     * brings near mount after this frame is handed off (prefetch=0: inside the scroll, as exact2 does by default). */
    fun step() {
        drawTaken(take())
        schedule()
        // Every third step: the window leads the view by a quarter second of travel, so this keeps it filled, and
        // rows mount (and retire) in fewer, larger passes, each one paint. (Mounting a row or two between every
        // frame, as RecyclerView's GapWorker does, painted every frame and cost more: xheavy 12k 83 vs 91 fps.)
        if (prefetch && ++steps % 3 == 0) { removeCallbacks(refiner); post(refiner) }
    }
    private fun drawTaken(change: Change) {
        when (change) {
            Change.NONE -> Unit
            Change.GROUP, Change.MOVE -> tick()
            Change.ROOT -> { taken = true; invalidate() }
        }
    }
    private var steps = 0
    private val prefetch = (context as Activity).intent.getStringExtra("prefetch") != "0"
    private val refiner = Runnable {
        traceSection("exact prefetch") { if (Native.refine(-1, 0f) and 1 != 0) pump() }
    }
    /** A wake (a reply, a picture, a timer): draw only when the stream changed. */
    internal fun pump(vsync: Boolean = false) {
        if (owner != null) return // the owner publishes what a key or a reply changed
        if (!running) { if (wakes != null) schedule(); return }
        val change = take(vsync)
        drawTaken(change)
        if (change == Change.NONE || change == Change.GROUP) schedule()
    }
    /** exact2 wants another turn: at the next vsync, ask it, and draw only if the stream changed. */
    private val turn = android.view.Choreographer.FrameCallback { t -> HostFacts.turned(t, System.nanoTime()); turnPosted = false; pump(vsync = true) }
    private var turnPosted = false
    /** While a layer plays: each vsync, sample them and draw a frame (the ticker: nothing is recorded again). */
    private val sampler = android.view.Choreographer.FrameCallback { t ->
        samplerPosted = false
        // A transition exact2 began after this frame's vsync (the main thread waited across it for the answer that
        // began it, and runs the frame late): sampled now, not at the vsync before it began, where it shows nothing
        // yet (a fade's first frame at opacity 0 drew nothing, and its first visible frame came a vsync later).
        val at = if (lateSample && layers.startsAfter(t)) maxOf(t, System.nanoTime()) else t
        val moving = layers.sample(at)
        ticker?.invalidate()
        if (moving) playLayers()
        timerReport()
    }
    private var samplerPosted = false
    /** latesample=0: layers sampled at the frame's vsync always, to compare. */
    private val lateSample = (context as Activity).intent.getStringExtra("latesample") != "0"
    private fun playLayers() {
        if (running && !samplerPosted && layers.playing()) { samplerPosted = true; android.view.Choreographer.getInstance().postFrameCallback(sampler) }
    }
    private fun schedule() {
        // What this turn asked of the platform (a press's haptic, the keyboard for a field it focused).
        asking()
        wakes?.sync()
        val backgroundDue = if (!running) Native.background(false) else null
        BackgroundAudio.reconcileOnMain()
        if (backgroundDue != null) {
            asking()
            removeCallbacks(timer)
            if (backgroundDue >= 0) postDelayed(timer, kotlin.math.ceil(backgroundDue).toLong())
            return
        }
        if (!timerIdlePosted && Native.timerHeld() and 16 != 0) {
            timerIdlePosted = true
            android.os.Looper.myQueue().addIdleHandler {
                timerIdlePosted = false
                if (Native.timerObservation(touchDown || scrolling.timerActive, samplerPosted, false, true)) pump()
                false
            }
        }
        if (Native.animating() && !turnPosted) { turnPosted = true; android.view.Choreographer.getInstance().postFrameCallback(turn) }
        var due = Native.nextDue()
        // A moved paint is owed a paint once scrolling pauses: each step pushes this back.
        if (Native.owed() && (due < 0 || due > 16)) due = 16.0
        removeCallbacks(timer)
        if (due >= 0) postDelayed(timer, kotlin.math.ceil(due).toLong())
    }
    private fun f(b: IntBuffer, i: Int) = java.lang.Float.intBitsToFloat(b.get(i))
    /** Faces, pictures and rows announced in a new stream, made once. */
    private fun ingest(b: IntBuffer, from: Int, n: Int) {
        var i = from
        while (i < n) {
            when (b.get(i)) {
                10, 41 -> { fonts[b.get(i + 1)] = fontAt(b, i); i = fontEnd(b, i) }
                11 -> {
                    val id = b.get(i + 1)
                    // hwbuf=1: the picture straight into a GPU buffer, wrapped as a hardware bitmap (as an image
                    // loader's decode-to-hardware bitmap is): no heap copy, no upload on the RenderThread.
                    val bmp = picture(id, b.get(i + 2), b.get(i + 3))
                    images[id] = bmp
                    picturesCopy = null
                    if (hardware) harden(id, bmp)
                    i += 4
                }
                12 -> {
                    if (shared.holdImage(b.get(i + 1))) { i += 2; continue }
                    owner?.made?.remove(b.get(i + 1))?.recycle()
                    // Slots still drawing it draw nothing from now on (their rows are gone or about to change).
                    slots.pictureFreed(b.get(i + 1))
                    animated.remove(b.get(i + 1))?.let { it.stop(); playingCopy = null }
                    images.remove(b.get(i + 1))?.let { bmp ->
                        picturesCopy = null
                        main.forget(bmp)
                        // Recycle after queued recordings. After shutdown, drop only our reference: an active
                        // recording may still use the bitmap, so leave its pixels to the last owner.
                        if (!worker.isShutdown) {
                            if (async) worker.execute { background.forget(bmp); completions.post { bmp.recycle() } } else bmp.recycle()
                        }
                    }
                    i += 2
                }
                28 -> {
                    val id = b.get(i + 1); val kind = b.get(i + 2) and 255; val len = b.get(i + 15)
                    val bytes = ByteArray(len)
                    for (k in 0 until len) bytes[k] = (b.get(i + 16 + k / 4) ushr (8 * (k % 4))).toByte()
                    val scale = Device.scale(context)
                    val w = Math.round(f(b, i + 5) * scale); val h = Math.round(f(b, i + 6) * scale)
                    if (ingestRow == 0) unrowedSeen.add(id)
                    // A hosted text field (kind 4) is not the stream's to make: exact2 says its fields apart ([Fields]),
                    // and the stream says only that it draws one.
                    if (kind == 4) fields?.drawn(id) else natives?.ensure(id, kind, w, h, String(bytes), ingestRow,
                        b.get(i + 2) and 256 != 0, if (slotOwner < 0) -1 - slotOwner else null, b.get(i + 2) and 512 != 0)
                    i += 16 + (len + 3) / 4
                }
                26 -> {
                    val id = b.get(i + 1); val len = b.get(i + 2)
                    val bytes = ByteArray(len)
                    for (k in 0 until len) bytes[k] = (b.get(i + 3 + k / 4) ushr (8 * (k % 4))).toByte()
                    try {
                        val d = android.graphics.ImageDecoder.decodeDrawable(AssetRoot.imageSource(context, String(bytes)))
                        if (d is android.graphics.drawable.AnimatedImageDrawable) {
                            d.repeatCount = android.graphics.drawable.AnimatedImageDrawable.REPEAT_INFINITE
                            d.start()
                            animated.put(id, d)?.stop()
                            playingCopy = null
                        }
                    } catch (e: Exception) { android.util.Log.w("exact", "animated $id: $e") }
                    i += 3 + (len + 3) / 4
                }
                15 -> {
                    val id = b.get(i + 1); val len = b.get(i + 5)
                    val shown = b.get(i + 2) < 0 || near(id, f(b, i + 4))
                    val body = i + 6; val end = body + len - 1
                    rowW = Math.ceil(f(b, i + 3).toDouble()).toInt(); rowH = Math.ceil(f(b, i + 4).toDouble()).toInt()
                    val outerRow = ingestRow
                    if (outerRow == 0) { rowTall.put(id, rowH); rowWide.put(id, rowW) }
                    val outerOwner = slotOwner
                    ingestRow = id; slotOwner = id
                    ingest(b, body, end)
                    ingestRow = outerRow; slotOwner = outerOwner
                    rowW = 0
                    var j = body + len
                    // (With an owner: its streams are copies that outlive the next one.)
                    if (laterNs > 0 && owner != null && async && !shown && outerRow == 0 && !skipDefs) {
                        // Out of view and not about to come into it: what it and its slots and layers define (faces,
                        // pictures, platform views, nodes) is known now, as the rows after it may draw with them; its
                        // drawing is made in the frames after ([makeLater]), a few rows a frame.
                        val wait = Structure.Later(b, i, body + len)
                        sets@ while (j < n) {
                            when (b.get(j)) {
                                // A row still waiting with an older set of that slot is made first, as below (op 24).
                                24 -> { val l = b.get(j + 2); laterSlots.put(b.get(j + 1), wait)?.takeIf { it !== wait }?.let { makeOne(it) }
                                    ingest(b, j + 3, j + 3 + l); j += 3 + l }
                                30 -> { val l = b.get(j + 2); laterLayers.put(b.get(j + 1), wait)?.takeIf { it !== wait }?.let { makeOne(it) }; layerDefs(b, j, l); j += 3 + l }
                                31 -> { laterLayers.put(b.get(j + 1), wait)?.takeIf { it !== wait }?.let { makeOne(it) }; j += 3 + b.get(j + 2) }
                                33 -> j += 3
                                34 -> { laterLayers.put(b.get(j + 1), wait)?.takeIf { it !== wait }?.let { makeOne(it) }; j += 10 }
                                else -> break@sets
                            }
                        }
                        wait.end = j
                        // Where the stream draws it (op 17, right after its sets), if it does.
                        if (j < n && b.get(j) == 17 && b.get(j + 1) == id) wait.top = f(b, j + 3)
                        laterRows[id] = wait
                        val previous = b.get(i + 2) and 0x3fffffff
                        pending[id] = retirement.predecessor(previous)
                        later.add(wait)
                        if (!laterPosted) { laterPosted = true; android.view.Choreographer.getInstance().postFrameCallback(laterFrame) }
                    } else makeRow(b, i, shown)
                    i = j
                }
                17 -> {
                    shared.placeRow(b.get(i + 1), f(b, i + 2), f(b, i + 3))
                    if (ingestRow == 0) { rowTop.put(b.get(i + 1), b.get(i + 3)); rowGroup.put(b.get(i + 1), ingestGroup) }
                    i += 4
                }
                18 -> { retirement.queue(b.get(i + 1)); i += 2 }
                20 -> { if (ingestRow == 0) { val gid = b.get(i + 1); liveGroups.add(gid); ingestGroups.add(ingestGroup); ingestGroup = gid }; i += 2 }
                21 -> { if (ingestRow == 0) ingestGroup = if (ingestGroups.isEmpty()) 0 else ingestGroups.removeAt(ingestGroups.lastIndex); i += 1 }
                23 -> {
                    // Its row's bounds, clipped: a slot is drawn in its row's coordinates.
                    val s = slots.node(b.get(i + 1))
                    if (slotOwner != 0) slots.own(slotOwner, b.get(i + 1))
                    if (rowW > 0) { s.setPosition(0, 0, rowW, rowH); s.setClipToBounds(true) }
                    i += 2
                }
                29 -> {
                    val id = b.get(i + 1)
                    layers.node(id)
                    layers.inRow(id, ingestRow)
                    if (ingestRow != 0 && natives != null) nativeLayerRows.add(id to ingestRow)
                    i += 2
                }
                30 -> {
                    val id = b.get(i + 1); val len = b.get(i + 2)
                    if (!skipDefs) laterLayers[id]?.let { makeOne(it) }
                    val body = i + 3 + Layers.HEADER_WORDS
                    layers.set(id, b, i + 3, len)
                    if (!skipDefs) layerDefs(b, i, len)
                    val node = layers.node(id)
                    // Its node only as big as its drawing (clipped to that): what HWUI damages as it moves and fades.
                    if (layerBounds && bounds.measure(b, body, i + 3 + len, measured)) {
                        measured.roundOut(placed); layers.place(id, placed)
                    } else layers.place(id, null)
                    // One shape has no text to rasterize again at each scale: it is scaled as it is drawn (a chart's
                    // pulse ring, in every row in view; flatalpha=0 to compare). The node's overlapping-rendering flag
                    // is left alone: a RenderNode's is off natively, and turning it on gave every fading layer an
                    // offscreen surface its own size (xheavy: 10 GB of graphics memory in bursts).
                    layers.flat(id, flatAlpha && main.singleShape(b, body, i + 3 + len))
                    slots.refill(Slots.layer(id))
                    val c = node.beginRecording()
                    main.replayAt(c, b, body, i + 3 + len, layers.originX(id), layers.originY(id), node, fallback = layerFallback(layers.row(id), node, main.window))
                    node.endRecording()
                    i += 3 + len
                }
                31, 34 -> {
                    val len = if (b.get(i) == 34) 10 else 3 + b.get(i + 2)
                    val wait = if (skipDefs) null else laterLayers[b.get(i + 1)]?.takeIf { !it.made }
                    if (wait != null) wait.after.add(b.copyRange(i, len))
                    else if (b.get(i) == 34) layers.base(b.get(i + 1), b, i + 2) else layers.tracks(b.get(i + 1), b, i + 3, b.get(i + 2))
                    i += len
                }
                32 -> { laterLayers[b.get(i + 1)]?.let { makeOne(it) }; layers.free(b.get(i + 1)); i += 2 }
                33 -> { layers.clock(b.get(i + 1), b.get(i + 2)); i += 3 }
                24 -> {
                    val id = b.get(i + 1); val len = b.get(i + 2)
                    if (!skipDefs) { laterSlots[id]?.let { makeOne(it) }; ingest(b, i + 3, i + 3 + len) }
                    slots.set(id, b, i + 3, i + 3 + len, main)
                    i += 3 + len
                }
                51 -> { shared.define(b, i) { from, end -> ingest(b, from, end) }; i += 2 + b.get(i + 1) }
                52 -> { shared.node(SharedElements.key(b, i + 1)); i += 3 }
                else -> i = structure.end(b, i)
            }
        }
    }

    /** Row [id]'s node (op 15 at [i], its body already walked by [ingest]): recorded here when it is in view this
     * frame, else on the worker. */
    private fun makeRow(b: IntBuffer, i: Int, shown: Boolean) {
        val id = b.get(i + 1); val previous = b.get(i + 2) and 0x3fffffff; val len = b.get(i + 5)
        val deferred = laterRows.remove(id) != null
        val predecessor = if (deferred) pending.remove(id) else retirement.predecessor(previous)
        val body = i + 6; val end = body + len - 1
        val w = Math.ceil(f(b, i + 3).toDouble()).toInt()
        val h = Math.ceil(f(b, i + 4).toDouble()).toInt()
        // Clipped to its bounds (exact2 pads them): HWUI then skips a row out of view. Not when a filter in it
        // reaches past them to the left or above (bit 30).
        val clip = b.get(i + 2) and (1 shl 30) == 0
        // In view this frame: made now, never a blank row for a frame. Otherwise on the worker.
        if (async && !shown) {
            val node = android.graphics.RenderNode("exact row")
            node.setPosition(0, 0, w, h)
            node.setClipToBounds(clip)
            record(id, predecessor ?: 0, node, b, body, end)
        } else {
            // Again into the node of the row it replaces (owned, shown, and nothing else drawing that node):
            // what references it stands, and HWUI damages this row only.
            val again = if (!deferred && retain && owner != null && previous != 0 && !pending.containsKey(previous) &&
                !pending.containsValue(previous)) rows.remove(previous) else null
            val into = again ?: android.graphics.RenderNode("exact row").also {
                it.setPosition(0, 0, w, h); it.setClipToBounds(clip)
            }
            if (again != null) {
                val resized = into.setPosition(0, 0, w, h)
                if (into.setClipToBounds(clip) || resized) nativeOrigins.moved(into)
                tokens[id] = tokens.remove(previous) ?: nextToken++
            } else tokens[id] = nextToken++
            rowDrawings.record(into, b, body, end, main)
            rows.put(id, into)?.let { if (it !== into) it.discardDisplayList() }
        }
        if (deferred) retirement.releasePrevious(predecessor)
    }

    private val later = java.util.ArrayDeque<Structure.Later>()
    private var laterPosted = false
    /** The waiting rows by id, and by the layers and slots their sets name: a later stream that frees a row drops it;
     * one that sets or frees one of its layers or slots makes that row first ([makeOne]); and the tracks and clocks
     * that come for its layers meanwhile (every move sends them) are kept for when it is made. */
    private val laterRows = HashMap<Int, Structure.Later>()
    private val laterLayers = HashMap<Int, Structure.Later>()
    private val laterSlots = HashMap<Int, Structure.Later>()
    /** While a waiting row's sets are replayed: what they define was made when the stream came. */
    private var skipDefs = false
    /** later=N: the main thread's ms a frame for rows that wait (2 by default; 0: every row is made as its stream
     * arrives, as before). A pass that waited for its window's lead mounts some twenty crypto rows in one stream,
     * and making their layers (three a row, 0.07 ms each), tracks and worker copies as it arrived took 7 to 10 ms
     * of one frame: one presented late every eight seconds at 12,000 and 24,000 dp/s. */
    private val laterNs = ((context as Activity).intent.getStringExtra("later")?.toLongOrNull() ?: 2L) * 1_000_000
    /** A stream came since the last frame: that frame draws it, and the waiting rows are made from the frame after. */
    private var streamFrame = false
    private val laterFrame: android.view.Choreographer.FrameCallback = android.view.Choreographer.FrameCallback {
        laterPosted = false
        if (!running || worker.isShutdown) return@FrameCallback
        makeSoon()
        if (streamFrame) {
            streamFrame = false
            if (later.isNotEmpty()) { laterPosted = true; android.view.Choreographer.getInstance().postFrameCallback(laterFrame) }
        } else makeLater(laterNs)
        if (rowsReady) regroupFrame.doFrame(0L) // the groups of rows made here ([makeOne]), for this frame
    }

    /** The waiting rows the scroll is about to bring into view (within a quarter of the view, or three frames of
     * travel): made now, here, whatever the frame's budget. (Without this an xheavy row, which takes more than a
     * frame's budget to make, came into view still waiting: 5 to 7% of the view blank at 12,000 and 24,000 dp/s.) */
    private fun makeSoon() {
        if (laterRows.isEmpty()) return
        val y = feedY()
        val margin = Math.max(height * 0.25f, Math.abs(scrollV) * 0.025f)
        var soon: ArrayList<Structure.Later>? = null
        for (l in laterRows.values) {
            if (l.top.isNaN()) continue
            val top = l.top + y
            if (top + f(l.b, l.at + 4) > -margin && top < height + margin) (soon ?: ArrayList<Structure.Later>().also { soon = it }).add(l)
        }
        val now = soon ?: return
        traceSection("exact rows soon") {
            for (l in now) makeOne(l, true)
            picturesCopy = null; playingCopy = null; heldCopy = null
        }
    }

    /** Where the stream just applied draws the waiting rows. */
    private fun placeLater() {
        if (laterRows.isEmpty()) return
        val b = ops ?: return
        val range = structure.groupRange(b, feedNext) ?: return
        structure.forEachDirectRow(b, range) { i ->
            laterRows[b.get(i + 1)]?.let { it.top = f(b, i + 3) }
        }
    }

    /** A waiting row freed before it was made: its slots' and layers' sets, the latest of each (a later one makes this
     * row first), are recorded, as exact2 does not send a slot's or layer's drawing again. */
    internal fun keepSlots(l: Structure.Later) {
        val outer = skipDefs; skipDefs = true; var j = l.sets
        while (j < l.end) {
            val op = l.b.get(j)
            val len = when (op) { 33 -> 3; 34 -> 10; else -> 3 + l.b.get(j + 2) }
            if (op == 24 || op == 30 || op == 31 || op == 33 || op == 34) ingest(l.b, j, j + len)
            j += len
        }
        for (a in l.after) ingest(IntBuffer.wrap(a), 0, a.size)
        skipDefs = outer
    }

    /** Make one waiting row: its node (here when [now], else on the worker unless it is in view), then its slots'
     * and layers' drawings and tracks. */
    private fun makeOne(l: Structure.Later, now: Boolean = false) {
        if (l.made) return
        l.made = true
        val id = l.b.get(l.at + 1)
        makeRow(l.b, l.at, now || l.b.get(l.at + 2) < 0 || near(id, f(l.b, l.at + 4)))
        // Its groups were recorded without it: they are recorded again once it is made, not with the next stream.
        if (!pending.containsKey(id)) rowPainted = true
        if (rowPainted || pending[id] in rows) rowsReady = true
        val outer = skipDefs
        skipDefs = true
        ingest(l.b, l.sets, l.end)
        for (a in l.after) ingest(IntBuffer.wrap(a), 0, a.size)
        skipDefs = outer
    }

    /** Make the rows that wait, nearest the way the view travels first, until [budget] ns are spent. */
    private fun makeLater(budget: Long) {
        if (later.isEmpty()) return
        traceSection("exact rows later") {
            val t = System.nanoTime()
            while (true) {
                val l = (if (scrollV < 0f) later.pollLast() else later.pollFirst()) ?: break
                if (l.made) continue
                makeOne(l)
                if (System.nanoTime() - t >= budget) break
            }
            picturesCopy = null; playingCopy = null; heldCopy = null
            if (later.isEmpty()) { laterLayers.clear(); laterSlots.clear() }
            if (layers.playing()) playLayers()
            if (later.isNotEmpty() && !laterPosted) { laterPosted = true; android.view.Choreographer.getInstance().postFrameCallback(laterFrame) }
        }
    }
    /** A row recorded on the worker: its ops copied, the pictures it draws resolved now. Until it is made, the row it
     * replaces draws in its place. */
    private fun record(id: Int, previous: Int, node: android.graphics.RenderNode, b: IntBuffer, body: Int, end: Int) {
        if (worker.isShutdown) return
        val copy = rowDrawings.save(node, b, body, end)
        val pictures = picturesCopy ?: HashMap(images).also { picturesCopy = it }
        val playing = playingCopy ?: HashMap(animated).also { playingCopy = it }
        val elements = natives?.snapshot() ?: emptyMap()
        val hosted = fields?.snapshot() ?: emptyMap()
        val held = heldCopy ?: HashMap(slots.nodes).also { heldCopy = it }
        val animating = layers.nodes()
        val named = shared.nodes()
        pending[id] = previous.takeUnless { it == 0 }
        if (coverTrace) definedAt[id] = System.nanoTime()
        val replacing = previous != 0
        worker.execute {
            if (worker.isShutdown) return@execute
            traceSection(if (replacing) "exact row again" else "exact row new") {
                background.image = { pictures[it] }
                background.animated = { playing[it] }
                background.native = { elements[it] ?: hosted[it] }
                background.slot = { held[it] }
                background.layer = { animating[it] }
                background.shared = { named[it] }
                val c = node.beginRecording()
                background.replay(c, IntBuffer.wrap(copy), 0, copy.size, into = node)
                node.endRecording()
            }
            completions.post {
                if (worker.isShutdown) { node.discardDisplayList(); return@post }
                pending.remove(id)
                if (cancelled.remove(id)) node.discardDisplayList() else {
                    rows.put(id, node)?.discardDisplayList()
                    // A placement changes from its fallback to this node. Only its containing drawing changes.
                    tokens[id] = nextToken++
                    if (regroup) {
                        rowsReady = true
                        if (!regrouping) { regrouping = true; android.view.Choreographer.getInstance().postFrameCallback(regroupFrame) }
                    }
                }
                retirement.releasePrevious(previous)
            }
        }
    }

    /** hw=1: each picture moves to GPU memory (a hardware bitmap, as Coil's are), made on the worker; the slots drawing it
     * are recorded again with it. Without, a picture is a heap bitmap plus the texture HWUI uploads from it.
     */
    private val hardware = (context as Activity).intent.getStringExtra("hw") == "1"
    private fun harden(id: Int, bmp: Bitmap) {
        if (worker.isShutdown) return
        worker.execute {
            if (worker.isShutdown) return@execute
            val hw = bmp.copy(Bitmap.Config.HARDWARE, false) ?: return@execute
            completions.post {
                if (worker.isShutdown || images[id] !== bmp) { hw.recycle(); return@post } // freed (or replaced) meanwhile
                images[id] = hw
                picturesCopy = null
                rootSig = null
                main.forget(bmp)
                slots.redraw(id)
                bmp.recycle()
            }
        }
    }

    private val hwbuf = (context as Activity).intent.getStringExtra("hwbuf") != "0"

    internal fun picture(id: Int, w: Int, h: Int): Bitmap = owner?.made?.remove(id) ?: makePicture(id, w, h, hwbuf)

    private var rowW = 0; private var rowH = 0
    /** The row or layer ([Slots.layer]) whose drawing [ingest] walks, innermost: the owner of the slots it draws. */
    private var slotOwner = 0
    /** Fallback bounds for an unbounded animated layer: page-owned uses [win], row-owned uses its kept row's bounds (#2963). */
    private fun layerFallback(row: Int, node: android.graphics.RenderNode, win: RectF): RectF? =
        if (node.clipToBounds) null else if (row == 0) win else RectF(0f, 0f, rowWide.get(row, width).toFloat(), rowTall.get(row, height).toFloat())
    /** A layer's drawing, op 30 at [at] and [len] long, walked for what it defines. */
    private fun layerDefs(b: IntBuffer, at: Int, len: Int) {
        val id = b.get(at + 1); val outer = slotOwner; val outerRow = ingestRow; val outerW = rowW; val outerH = rowH
        slotOwner = Slots.layer(id); ingestRow = layers.row(id)
        if (ingestRow != 0) { rowW = rowWide.get(ingestRow, 0); rowH = rowTall.get(ingestRow, 0) }
        val walk = { slots.again(slotOwner) { ingest(b, at + 3 + Layers.HEADER_WORDS, at + 3 + len) } }
        natives?.layerAgain(id, walk) ?: walk()
        slotOwner = outer; ingestRow = outerRow; rowW = outerW; rowH = outerH
    }
}
