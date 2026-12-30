package exact.android

import android.content.Intent
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.os.Looper
import android.os.SystemClock
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import exact.android.images.*
import exact.android.orientation.*
import exact.android.power.*
import java.io.FileDescriptor
import java.io.PrintWriter
import java.nio.ByteBuffer
import java.nio.ByteOrder

// Load libraries, decode the plan and run layout and network work off the UI thread (LLP 1207 Q2).
open class ExactActivity : SourcePictureActivity() {
    // One FIFO for every owner result. A pending traversal can still draw a ready scene.
    private val presentations = presentationHandler(Looper.getMainLooper())

    private val splashExit = SplashExit(presentations::postDelayed, presentations::removeCallbacks) {
        if (!activityDestroyed) {
            window.setBackgroundDrawable(null)
            canvasView.becomeGround()
        }
        releaseShown()
    }

    private val results = OwnerResults(
        undrawn = { activityResumed && deadlineWake.framed && ::canvasView.isInitialized && canvasView.isDirty },
        afterFrame = { canvasView.postOnAnimation { presentations.post(it) } },
    ) { presentations.post(it) }
    private var framePending = false
    private val presentInput = Runnable {
        framePending = false
        if (!activityDestroyed) results.beforeDraw()
    }

    internal fun checkInputFrame() {
        if (framePending || activityDestroyed || !::canvasView.isInitialized) return
        framePending = true
        canvasView.postOnAnimation(presentInput)
    }

    internal fun postOwnerResult(action: Runnable) {
        results.post(action)
    }

    internal val owner = PressOwner("ExactOwner")
    private val restOwner = Runnable { owner.rest() }
    private val deadlineWake = DeadlineWake(
        this, owner, { sessionHandle }, { nowMs() }, { window.fastestRefreshRate() },
        { runOnUiThread { updateRefreshRate() } },
    ) { drainOwner() }
    internal val fieldResults = FieldResults { activityDestroyed }
    internal var ownerSettleWaiters: ArrayList<OwnerSettleWaiter>? = null
    internal var lastIssuedFlightSeq: Long = 0L
    private var consecutiveDecodeFailures: Int = 0
    @Volatile internal var activityDestroyed: Boolean = false
    private lateinit var httpTransport: HttpTransport
    internal lateinit var httpCoordinator: OwnerHttpCoordinator
    internal lateinit var keptStore: ExactKeptStore
    internal lateinit var preloadCache: ExactPreloadCache
    internal val quietScratch = FloatArray(2)
    private val readyImageUrls = ArrayList<String>(32)

    internal lateinit var rootLayout: FrameLayout
    internal lateinit var canvasView: ExactCanvasView
    private lateinit var fieldHost: ExactFieldHost
    private lateinit var videoHost: ExactVideoHost
    internal val localCalls: LocalCallSlot? = if (EXACT_LOCAL_CALLS) localCallHost(this) else null
    private var nativeViewHost: NativeViewHostSlot? = null
    internal lateinit var dialogHost: ExactDialogHost
    private lateinit var measurer: TextMeasurer
    private lateinit var fonts: ExactFontRegistry
    private lateinit var images: ImageStore
    internal val scene = SceneState()
    internal val externalLink = ExactExternalLink()

    @Volatile internal var sessionHandle: Long = 0L
    @Volatile internal var appHandle: Long = 0L
    @Volatile internal var scrollWakeCount: Int = 0
    private var windowSessionId: Long = 0L
    private var isPrimaryWindow: Boolean = true
    private var isRootedWindow: Boolean = false
    @Volatile private var foldBridge: ExactFoldBridge? = null
    private val worldHost = ExactWorldHost()
    private val worldPostQueue = ExactWorldPostQueue()
    private var backCallback: OnBackInvokedCallback? = null
    private var backCallbackRegistered: Boolean = false
    private var backCallbackGen: Int = 0
    private var activityPaused: Boolean = false
    private var bootStartMs: Long = 0L
    private var reportedFullyDrawn: Boolean = false
    internal lateinit var windowInsets: ExactWindowInsets
    internal var darkMode = false
    @Volatile internal var activityResumed = false
        private set
    private var touching = false
    private val clipboard = if (ExactClipboardWriter.selected) {
        ExactClipboardWriter(this, owner, { sessionHandle }, { appHandle })
    } else null
    private val wallClock: WallClockSlot? =
        if (EXACT_WALL_CLOCK) wallClockHost(this, owner, { sessionHandle }, { nowMs() }) { drainOwner() } else null
    private val widgets: WidgetSlot? = if (WIDGET_VALUES) widgetHost(this, ::readPlaced) else null
    private val liveUpdates: LiveUpdateSlot? =
        if (LIVE_UPDATES) liveUpdateHost(this, owner, { sessionHandle }, { nowMs() }) { drainOwner() } else null

    private val keptPage: PageSlot? = if (APP_CODE_DEV) keptPage(this) else null

    private var streams: StreamSlot? = null

    internal val themeState = ExactThemeState()

    private val flushImagesRunnable = Runnable {
        if (scene.takeReadyImages(images, readyImageUrls)) {
            canvasView.invalidate()
            if (::dialogHost.isInitialized) dialogHost.invalidateCanvases(readyImageUrls)
            if (NATIVE_SLOTS) scene.eachSlot {
                it.canvas.invalidate()
                if (INLINE_ATOMS) it.fields.redrawPills(readyImageUrls)
            }
            if (INLINE_ATOMS && ::fieldHost.isInitialized) fieldHost.redrawPills(readyImageUrls)
            // How much room these take is known only now.
            syncSceneImages()
        }
    }

    private fun postBoot(step: () -> Boolean) {
        val accepted = owner.post {
            var succeeded = false
            try {
                succeeded = !owner.isClosed() && step()
            } finally {
                if (!succeeded) {
                    presentations.post { splashExit.finish() }
                    preloadCache.finishLaunch()
                }
            }
        }
        if (!accepted) splashExit.finish()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (UNIFORM) scene.uniform.prepare(codeCacheDir)
        val appHost = application as? ExactAppHost
        if (OWNS_APP && appHost == null) {
            check(!ROOT_SETTINGS) { "Persisted state requires a shared Android app session" }
        }
        if (EXACT_LOCAL_CALLS) localCalls?.restoreRequests(savedInstanceState)
        if (EXACT_WALL_CLOCK) wallClock?.register()
        if (LIVE_UPDATES) liveUpdates?.listen()
        if (WIDGET_VALUES) widgets?.listenForOffers()
        if (ORIENTATION_LOCK) bindOrientation { owner.scheduleDrain { drainOwner() } }
        if (WINDOW_REQUESTS) bindWindowRequests {
            ExactPredictiveBack.ENABLED && canvasView.predictiveBack?.isActive == true ||
                EXIT_MOTION && scene.exits.running
        }
        if (EXACT_REDUCED_MOTION) bindMotion(owner, { sessionHandle }, ::nowMs) { drainOwner() }
        if (POINTERS) watchPointers(owner, { sessionHandle }, ::nowMs) { drainOwner() }
        bootStartMs = SystemClock.elapsedRealtime()

        // Only a UI launch can start these workers. Neither needs window geometry.
        httpTransport = if (appHost != null) {
            HttpTransport({ appHost.sharedHttpBackend() ?: HttpTransport.createBackend(this) }, ownsBackend = false)
        } else {
            HttpTransport({ HttpTransport.createBackend(this) }, ownsBackend = true)
        }
        keptStore = ExactKeptStore { cacheDir }
        preloadCache = ExactPreloadCache(assets::open)
        if (EVENT_STREAMS) streams = eventStreams(this, preloadCache::rewriteOrigin)
        val reserved = preloadCache.startExlsPreload(httpTransport, keptStore::execute)
        postBoot {
            Native.ensureLoaded()
            true
        }

        darkMode = isNightMode(resources.configuration)
        val bootPalette = themeState.initFrom(this)
        scene.tier2.seedConfig(
            resources.configuration.fontScale,
            resources.configuration.locales.toLanguageTags(),
        )
        window.applyEdgeToEdge(themeState.surfaceArgb(darkMode))

        val density = resources.displayMetrics.density
        fonts = ExactFontRegistry(assets)
        scene.tier2.attachFonts(fonts)
        measurer = PlanTextMeasurer(density, fonts, scene.tier2.createShaper(density))

        // Boot from a sample taken before the first inset callback.
        windowInsets = measureWindow(this, density, ::resizeWindow)
        val initialWindow = windowInsets.current
        val bootDark = darkMode
        themeState.startScheme(bootDark)
        val launchSpec = resolveLaunchIntent(intent, savedInstanceState, appHost)
        isPrimaryWindow = launchSpec.isPrimary
        isRootedWindow = launchSpec.isRooted
        val initialUrl = launchSpec.initialUrl
        val savedNav = savedInstanceState?.getByteArray("exact_nav")
            ?: if (APP_CODE_DEV && intent.hasExtra(EXTRA_KEEP_PAGE)) keptPage?.read() else null
        if (appHost != null) {
            windowSessionId = appHost.nextSessionId()
            appHost.registerActivity(windowSessionId, this)
        } else if (OWNS_APP) {
            windowSessionId = 1L
        }
        val primaryArg = isPrimaryWindow
        val rootedArg = isRootedWindow
        val sidArg = windowSessionId
        val waker = object : AuthFenceWaker {
            override fun onAuthFenceWake() {
                owner.execute {
                    val h = sessionHandle
                    if (h != 0L) {
                        val changed = wakeSession(h)
                        if (changed || APP_SCHEME) drainOwner()
                    }
                }
            }
        }

        httpCoordinator = OwnerHttpCoordinator(
            transport = httpTransport,
            logWarn = { msg -> android.util.Log.w("Exact", msg) },
            onComplete = { id, reply ->
                val h = sessionHandle
                val body = reply.body
                if (h == 0L || body == null) {
                    false
                } else {
                    Native.completeHttp(h, id, reply.status, HttpTransport.encodeHeadersFrame(reply.headers), body, nowMs())
                }
            },
            onFail = { id, kind, msg ->
                val h = sessionHandle
                if (h != 0L) {
                    Native.failHttp(h, id, kind, msg, nowMs())
                }
            },
        )

        postBoot {
            val h = openRelease { plan, start ->
                if (owner.isClosed()) return@postBoot false
                val sharedApp = when {
                    EXACT_OPEN_URL -> urlApp(plan, appHost?.sharedAppHandle(plan))
                    appHost != null -> appHost.sharedAppHandle(plan)
                    OWNS_APP -> Native.appCreate(plan)
                    else -> 0L
                }
                appHandle = sharedApp
                if (EVENT_STREAMS) declareStreams(sharedApp, assets)
                if (COLLECTION) bindCollection(sharedApp)
                val keptBytes = if (primaryArg && !rootedArg) keptStore.read() else null
                ExactIbexBoot.createSessionHandle(
                    this@ExactActivity, sharedApp, sidArg, primaryArg, rootedArg, start ?: initialUrl, savedNav,
                    plan, keptBytes, initialWindow, bootDark, measurer, waker,
                )
            }
            if (COLLECTION && h == 0L) return@postBoot false
            if (EXACT_OPEN_URL) check(h != 0L) { "Could not open the URL app session" }
            if (h != 0L) {
                if (owner.isClosed()) {
                    Native.destroy(h)
                    return@postBoot false
                }
                if (LIST_PLACEMENT) PlacementNative.scale(h, windowInsets.density)
                if (UNIFORM) scene.uniform.join(h, codeCacheDir)
                if (VIDEO_PICTURE) offerPicture(h)
                if (FRAME_COUNTS) countFrames(h)
                // `run` keeps the captures in the order of their first use, which R8 packs best.
                run { sized = initialWindow }
                // Before the first revision is taken: a plan without cover is laid out in the safe area.
                syncViewportFit(h)
                if (DISPLAY_CORNER) windowInsets.sendCorner(h, nowMs())
                if (POINTERS) sendPointers(h, nowMs())
                themeState.bootSession(h, bootPalette)
                val initialWorld = worldHost.latestRecord()
                if (initialWorld != null) {
                    try {
                        Native.setSurfaceRecord(h, "world", initialWorld)
                    } catch (_: UnsatisfiedLinkError) {
                    }
                }
                foldBridge?.latestGeometry?.takeIf { it.dualScreen }?.send(h)
                sessionHandle = h
                if (APP_HTTP) installAppHttp(h, applicationContext, waker)
                if (LIBRARY_HTTP) installLibraryHttp(h, applicationContext)
                if (APP_CODE && !owner.isClosed()) installAppCode(h, this@ExactActivity, waker, nowMs())
                if (LIVE_UPDATES) liveUpdates?.open(h)
                run { reserved.join() }
                drainOwner()
                preloadCache.finishLaunch()
            }
            h != 0L
        }

        images = ImageStore(this, assets, httpTransport, preloadCache::rewriteOrigin) {
            canvasView.postOnAnimation(flushImagesRunnable)
        }
        if (SOURCE_PICTURES) showSourcePictures(images)
        if (IMAGE_SIZES) images.bindImageSizes(scene, owner, { sessionHandle }, ::drainOwnerAndNotifyUi)
        if (IMAGE_EVENTS) images.bindImageEvents(scene, owner, { sessionHandle }, ::nowMs, ::drainOwnerAndNotifyUi)
        val vectors = ExactVectorRenderer(releaseFiles()).also { it.attach(scene) }

        rootLayout = if (EXACT_VIDEO_CONTROLS_ENABLED) {
            object : FieldScrollLayout(this) {
                // TalkBack must reach the bar inside the scrollable canvas.
                // Each video already exposes its controls as children.
                override fun addChildrenForAccessibility(outChildren: ArrayList<View>) {
                    val start = outChildren.size
                    super.addChildrenForAccessibility(outChildren)
                    for (i in outChildren.lastIndex downTo start) {
                        if (outChildren[i] is VideoControlsOverlay) outChildren.removeAt(i)
                    }
                }
            }
        } else FieldScrollLayout(this)
        canvasView = ExactCanvasView(
            context = this,
            scene = scene,
            measurer = measurer,
            images = images, vectors = vectors, themeState = themeState,
            onPress = this::dispatchPressOnOwner,
            onScrollReport = { nodeId, offset -> dispatchScrollReportOnOwner(canvasView, nodeId, offset) },
            onGestureCommit = { rev, node, gen, wireKind, payload ->
                dispatchGestureCommitOnOwner(canvasView, rev, node, gen, wireKind, payload)
            },
            onLocalScroll = { syncOverlays(scrolled = true) },
        )
        if (TRACK_OVERFLOW) scene.trackScrollMotion { node ->
            val canvas = canvasOf(node)
            canvas.personScrolls(node.id) != null || canvas.movingScroll == node.id
        }
        if (LIST_PLACEMENT) scene.placements.attach({ report ->
            owner.post {
                val h = sessionHandle
                if (h == 0L) return@post
                if (report.sequence == null) scrollWakeCount += 1
                report.send(h, nowMs())
                if (report.resting) {
                    drainOwnerAndNotifyUi { scene.placements.delivered(scene, report) }
                } else {
                    val outcome = drainOwner()
                    if (report.live) {
                        val quiet = report.quiet(h, outcome)
                        postOwnerResult { scene.placements.delivered(scene, report, quiet) }
                    }
                }
            }
        }) { node ->
            with(scene.ownCanvasOf(node, openSheets()) ?: canvasView) {
                scrolledLocally(node)
                invalidate()
            }
        }
        if (SHARED_ELEMENTS) scene.shared.view = canvasView
        if (EXIT_MOTION || MOTION_RESULTS) {
            val sheet = { node: SceneNode -> scene.ownCanvasOf(node, openSheets()) }
            if (EXIT_MOTION) {
                scene.exits.view = canvasView
                scene.exits.sheet = sheet
            }
            if (MOTION_RESULTS) scene.motionResults = MotionResults(scene, canvasView, sheet)
        }
        scene.layoutMotion.onFrame {
            canvasView.layoutFrame()
            if (::dialogHost.isInitialized) {
                dialogHost.layoutFrame()
                if (POPOVER_ANCHORS) dialogHost.placePopovers(windowInsets)
            }
        }
        scene.keyboardMotion.attach(rootLayout) {
            if (activityDestroyed) return@attach
            canvasView.layoutFrame()
            syncOverlays()
        }
        canvasView.isDarkMode = darkMode
        canvasView.onMotion = { updateRefreshRate() }
        canvasView.isAnnouncementSurfaceActive = {
            activityResumed && (!::dialogHost.isInitialized || dialogHost.isExposed(0))
        }
        fieldHost = createFieldHost(rootLayout, canvasView, ::isPageActive)
        if (ExactPredictiveBack.ENABLED) {
            canvasView.onPredictiveBackTransformChanged = { frame, outId, outX, outY ->
                fieldHost.applyPredictiveBackTransform(frame, outId, outX, outY)
                if (EXACT_VIDEO_CONTROLS_ENABLED && ::videoHost.isInitialized) videoHost.syncBars()
            }
        }
        worldHost.attach(
            this,
            rootLayout,
            canvasView,
            onRecord = { target, json ->
                owner.execute {
                    val h = sessionHandle
                    if (h != 0L) {
                        var changed = false
                        try {
                            changed = Native.setSurfaceRecord(h, target, json)
                        } catch (_: UnsatisfiedLinkError) {
                        }
                        if (changed || worldPostQueue.isNotEmpty()) {
                            drainOwner()
                        }
                    }
                }
            },
            onWake = {
                owner.execute {
                    if (sessionHandle != 0L && worldPostQueue.isNotEmpty()) {
                        drainOwner()
                    }
                }
            },
        )
        if (UNIFORM) scene.uniform.beneath(canvasView, rootLayout)
        rootLayout.addView(
            canvasView,
            FrameLayout.LayoutParams(
                FrameLayout.LayoutParams.MATCH_PARENT,
                FrameLayout.LayoutParams.MATCH_PARENT,
            ),
        )
        videoHost = ExactVideoHost(this, rootLayout, scene, canvasView, preloadCache::rewriteOrigin)
        val stories = if (PLAYER_REPORTS) {
            playerReports(videoHost.stories, scene, owner, { sessionHandle }, ::nowMs) { drainOwner() }
        } else videoHost.stories
        if (EXACT_AUDIO) bindAudio(stories, preloadCache::rewriteOrigin)
        scene.videoTailHook = { buf ->
            videoHost.applyTail(buf)
            if (EXACT_AUDIO) applyAudio(buf)
            if (MEDIA_SEEK) buf.readSeeks { node, ms ->
                videoHost.seek(node, ms)
                if (EXACT_AUDIO) seekAudio(node, ms)
            }
            if (VIDEO_PICTURE) readPicture(buf)
        }
        scene.videoClearHook = { hardReset ->
            if (hardReset) videoHost.resetAll() else videoHost.clear()
            if (EXACT_AUDIO && hardReset) clearAudio()
            if (WEB_FRAMES) scene.frames?.clear(hardReset)
        }
        if (EXACT_NATIVE_VIEWS_ENABLED) {
            nativeViewHost = createNativeViewHostSlot(
                context = this,
                packageName = packageName,
                rootLayout = rootLayout,
                scene = scene,
                canvasView = canvasView,
                onNativeEvent = { rev, node, gen, wireKind, payload ->
                    dispatchGestureCommitOnOwner(canvasView, rev, node, gen, wireKind, payload)
                },
                onHardResetSheets = { if (::dialogHost.isInitialized) dialogHost.resetNativeViews() },
                session = if (EXACT_LOCAL_CALLS) localCalls?.moduleContext else null,
            )
            nativeViewHost?.observeNativeUpdates(
                retry = { targets -> owner.post { localCalls?.refreshTargets(targets) } },
                measure = { report -> owner.post { if (report(sessionHandle)) drainOwner() } },
            )
        }
        if (NATIVE_SLOTS) openSlots(canvasView, measurer, images, vectors, ::createFieldHost) { syncSceneImages() }
        dialogHost = ExactDialogHost(
            activity = this,
            scene = scene,
            measurer = measurer,
            images = images,
            vectors = vectors,
            themeState = themeState,
            owner = owner,
            handleProvider = { sessionHandle },
            nowMsProvider = ::nowMs,
            onDrainOwner = { drainOwner() },
            onPress = this::dispatchPressOnOwner,
            onScrollReport = this::dispatchScrollReportOnOwner,
            onGestureCommit = this::dispatchGestureCommitOnOwner,
            onCreateSheetFieldHost = ::createFieldHost,
            onCreateSheetNativeViewHost = if (EXACT_NATIVE_VIEWS_ENABLED) {
                nativeViewHost?.let { host ->
                    { card, cv -> host.createSheetNativeViewHostSlot(card, cv) }
                }
            } else {
                null
            },
            onSheetLocalScroll = {
                syncSceneImages()
                if (POPOVER_ANCHORS) dialogHost.placePopovers(windowInsets)
            },
            onCaptureHostFieldFocus = { if (::fieldHost.isInitialized) fieldHost.focusedField() else null },
            hostCanvas = { canvasView },
            onRestoreHostFocus = { savedField, savedAx ->
                if (!activityDestroyed) {
                    if (::fieldHost.isInitialized) {
                        fieldHost.restoreDeferredFocus()
                        if (savedField != null) fieldHost.restoreFocusIfLive(savedField)
                    }
                    if (savedAx != 0L) canvasView.restoreAccessibilityTarget(savedAx)
                }
            },
            onDrainOwnerAndSettle = if (ExactPredictiveBack.ENABLED || ExactDialogHost.ENABLED) {
                ::drainOwnerAndNotifyUi
            } else {
                null
            },
            onSurfaceActivityChanged = {
                if (::canvasView.isInitialized) {
                    canvasView.onSurfaceActivityChanged(isPageActive())
                }
            },
        )
        scene.dialogTailHook = { buf -> dialogHost.applyTail(buf) }
        scene.dialogClearHook = { dialogHost.clear() }
        if (EXACT_VIDEO_ENABLED) {
            canvasView.videoAncestorCheck = { id -> videoHost.isVideoAncestor(id) }
            canvasView.videoPreLayerPunch = videoHost::punchVideoDescendants
            canvasView.videoVisibleCheck = videoHost::isVideoVisible
            if (EXACT_NATIVE_VIEWS_ENABLED) {
                canvasView.videoLiveSpecCheck = videoHost::hasLiveVideoSpec
                canvasView.videoSpecAncestorCheck = videoHost::isAnyVideoSpecAncestor
            }
        }
        if (CANVAS_CAPTURE) captureCanvases()
        if (SHOW_PICKER) readShowPicker()
        if (WEB_FRAMES) scene.videoTailHook = ExactFrameHost(rootLayout, scene, canvasView) { rev, id, gen, kind, value ->
            dispatchGestureCommitOnOwner(canvasView, rev, id, gen, kind, value)
        }
        if (EXACT_VIDEO_ENABLED || WEB_FRAMES) canvasView.setVideoTransformListener { syncMedia() }
        if (Build.VERSION.SDK_INT >= 31) {
            hideLateSplash(window) { splashExit.hasPage }
            splashScreen.setOnExitAnimationListener { view ->
                val separateWindow = Build.VERSION.SDK_INT < 35 && view.iconView is android.view.SurfaceView
                splashExit.handoff(separateWindow) {
                    view.remove()
                    // Android 12 restores the appearance saved at attachment, before any theme change.
                    if (Build.VERSION.SDK_INT <= 32) {
                        window.applySystemBarAppearance(darkMode)
                        if (STATUS_BAR_STYLE) canvasView.invalidate()
                    }
                }
                if (view.parent == null) return@setOnExitAnimationListener
                view.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
                view.descendantFocusability = ViewGroup.FOCUS_BLOCK_DESCENDANTS
                view.isFocusable = false
                view.isClickable = false
            }
        }
        if (NATIVE_CONTROLS) scene.controls = mountControls(rootLayout, scene, canvasView, this::dispatchPressOnOwner)
        val page = if (NATIVE_CONTROLS) scene.controls ?: rootLayout else rootLayout
        setContentView(page)
        if (VIDEO_PICTURE) bindPicture(videoHost, scene, page, ::isPageActive, { windowInsets.hold(rootLayout, it) }) { node, gen, event, value ->
            dispatchGestureCommitOnOwner(canvasView, scene.revision, node, gen, event, value)
        }
        canvasView.requestFocus()
        if (HAPTIC_COMMANDS) bindHaptics(owner)
        foldBridge = ExactFoldBridge(this) { geom ->
            owner.execute {
                val h = sessionHandle
                if (h != 0L && geom.send(h)) drainOwner()
            }
        }.also { it.start() }
        if (EXACT_PAGE) bindPage(owner, { sessionHandle }, { nowMs() }) { drainOwner() }
        if (FRAME_COUNTS) bindFrameCounts(owner, { sessionHandle }, ::nowMs) { drainOwner() }
        windowInsets.attach(rootLayout)
        window.applySystemBarAppearance(darkMode)
    }

    private fun isPageActive(): Boolean =
        activityResumed && (!::dialogHost.isInitialized || !dialogHost.hasOpenDialog())

    private fun createFieldHost(
        container: FrameLayout,
        targetCanvas: ExactCanvasView?,
        isSurfaceActive: () -> Boolean,
    ): ExactFieldHost {
        val pairs = focusPairs(container, scene, targetCanvas)
        if (KEY_SURFACES) targetCanvas?.pairKeys(isSurfaceActive) { id, gen, focused, send -> pairs.pair(id, gen, focused, send) }
        val host = ExactFieldHost(
            context = this,
            packageName = packageName,
            rootLayout = container,
            scene = scene,
            canvasView = targetCanvas,
            isSurfaceActive = isSurfaceActive,
            fonts = fonts,
            onDispatchText = { nodeId, rev, gen, value, secure, onSettled ->
                if (NATIVE_CONTROLS) scene.controls?.interrupt()
                checkInputFrame()
                owner.post {
                    val h = sessionHandle
                    val accepted = h != 0L && Native.text(h, rev, nodeId, gen, value, secure, nowMs())
                    settleField(h, rev, nodeId, gen, accepted, onSettled)
                }
            },
            onDispatchEnd = { nodeId, rev, gen, end, secure, onSettled ->
                checkInputFrame()
                owner.post {
                    val h = sessionHandle
                    val ready = h != 0L &&
                        (!end.edit || Native.text(h, rev, nodeId, gen, end.value, secure, nowMs())) &&
                        (!end.change || Native.nativeEvent(h, rev, nodeId, gen, changeEvent(secure), end.value, nowMs()))
                    val accepted = ready && (!end.submit || try {
                        Native.submit(h, rev, nodeId, gen, nowMs())
                    } catch (_: UnsatisfiedLinkError) {
                        false
                    })
                    settleField(h, rev, nodeId, gen, accepted, onSettled)
                }
            },
            onDispatchFocus = { nodeId, rev, gen, hasFocus ->
                val wireKind = if (hasFocus) NATIVE_EVENT_FOCUS else NATIVE_EVENT_BLUR
                pairs.pair(nodeId, gen, hasFocus) { other ->
                    owner.execute {
                        val h = sessionHandle
                        if (h != 0L) {
                            Native.nativeEvent(h, rev, nodeId, gen, wireKind, other, nowMs())
                            drainOwner()
                        }
                    }
                }
            },
            suppressFocusRestore = {
                targetCanvas == canvasView && ::dialogHost.isInitialized && dialogHost.hasDesiredOpenDialog()
            },
        )
        if (FIELD_SCHEME) host.fieldTheme = themeState
        if (FIELD_COMPOSITION) host.bindCompletions({ task ->
            checkInputFrame()
            owner.post(task)
        }, { sessionHandle }, ::nowMs, ::settleField)
        return host
    }

    override fun onStart() {
        super.onStart()
        if (EXACT_LOCAL_CALLS) localCalls?.stopCalls(false)
        worldHost.onStart()
        if (EVENT_STREAMS) owner.execute { streams?.wake() }
        syncAuthFenceAsync()
    }

    override fun onStop() {
        worldHost.onStop()
        if (EXACT_LOCAL_CALLS) localCalls?.stopCalls(true)
        super.onStop()
    }

    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (EXACT_LOCAL_CALLS && localCalls?.activityResult(requestCode, resultCode, data) == true) return
        super.onActivityResult(requestCode, resultCode, data)
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        if (EXACT_LOCAL_CALLS && localCalls?.permissionResult(requestCode, permissions, grantResults) == true) return
        if (LIVE_UPDATES && liveUpdates?.permissionResult(requestCode) == true) return
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
    }

    override fun onPause() {
        if (NATIVE_CONTROLS) scene.controls?.interrupt()
        activityPaused = true
        activityResumed = false
        touching = false
        window.preferFastestRefresh(false)
        if (ExactClipboardWriter.selected) clipboard?.setResumed(false)
        if (::canvasView.isInitialized) canvasView.onSurfaceActivityChanged(false)
        if (::dialogHost.isInitialized) dialogHost.onActivityActiveChanged(false)
        deadlineWake.onPause()
        if (EXACT_WALL_CLOCK) wallClock?.onPause()
        syncBackCallback()
        if (::canvasView.isInitialized) canvasView.cancelPredictiveBackImmediate(clearGestureFence = true)
        if (::fieldHost.isInitialized) fieldHost.clearPredictiveBackTransform()
        if (::dialogHost.isInitialized) dialogHost.onPausePredictiveBack()
        if (WEB_FRAMES) scene.frames?.pause(true)
        if (::videoHost.isInitialized) videoHost.onPause()
        if (EXACT_LOCAL_CALLS) localCalls?.pauseCalls()
        if (WIDGET_VALUES) owner.execute { saveWidgetValues(this, sessionHandle) }
        if (EXACT_NATIVE_VIEWS_ENABLED) nativeViewHost?.onPauseNativeViewHost()
        worldHost.onPause()
        super.onPause()
    }

    override fun onResume() {
        super.onResume()
        activityPaused = false
        syncBackCallback()
        if (::dialogHost.isInitialized) dialogHost.onResumePredictiveBack()
        activityResumed = true
        if (ExactClipboardWriter.selected) clipboard?.setResumed(true)
        if (::dialogHost.isInitialized) dialogHost.onActivityActiveChanged(true)
        if (::canvasView.isInitialized) {
            canvasView.onSurfaceActivityChanged(isPageActive())
            updateRefreshRate()
        }
        if (WEB_FRAMES) scene.frames?.pause(false)
        if (::videoHost.isInitialized) videoHost.onResume()
        if (EXACT_LOCAL_CALLS) localCalls?.resumeCalls()
        if (EXACT_NATIVE_VIEWS_ENABLED) nativeViewHost?.onResumeNativeViewHost()
        worldHost.onResume()
        deadlineWake.onResume()
        if (EXACT_WALL_CLOCK) wallClock?.onResume()
        if (LIVE_UPDATES) liveUpdates?.refresh()
        if (WIDGET_VALUES) widgets?.refreshWidgets()
        if (DATE_PICKERS) namePickers()
        // The system can change the mode of a paused activity without onConfigurationChanged.
        requestTheme(isNightMode(resources.configuration), themeState.sampleFrom(this))
        syncAuthFenceAsync()
    }

    private fun readPlaced() = owner.execute { if (readPlacedWidgets(this, sessionHandle, nowMs())) drainOwner() }

    override fun onWindowAttributesChanged(params: WindowManager.LayoutParams) {
        window.keepBarIcons { super.onWindowAttributesChanged(params) }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        worldHost.onWindowFocusChanged(hasFocus)
    }

    override fun onTrimMemory(level: Int) {
        super.onTrimMemory(level)
        if (::images.isInitialized) {
            images.onTrimMemory(level)
        }
        worldHost.onTrimMemory(level)
    }

    override fun dump(prefix: String, fd: FileDescriptor?, writer: PrintWriter, args: Array<String>?) {
        super.dump(prefix, fd, writer, args)
        writer.print(prefix)
        writer.println("ExactSession: scrollWakes=$scrollWakeCount revision=${scene.revision}")
        dumpScreen(writer, args)
    }

    private fun updateRefreshRate(displayChanged: Boolean = false) {
        window.preferFastestRefresh(activityResumed && (touching || canvasView.inMotion || deadlineWake.framed), displayChanged)
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        // A new touch can stop a fling inside dispatch. Keep the preference across that handoff.
        if (event.actionMasked == MotionEvent.ACTION_DOWN) touching = true
        val handled = super.dispatchTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> touching = handled
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> touching = false
            else -> return handled
        }
        updateRefreshRate()
        return handled
    }

    override fun onUserInteraction() {
        super.onUserInteraction()
        owner.wake()
        presentations.removeCallbacks(restOwner)
        presentations.postDelayed(restOwner, AWAKE_MS)
    }

    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean {
        if (KEY_SURFACES) scene.releaseKey(event)
        // A shortcut presses its button before a game hears the key, as on every host.
        if (SHORTCUTS && scene.pressShortcut(window, event, dialogHost, this::dispatchPressOnOwner)) {
            onUserInteraction()
            return true
        }
        return worldHost.dispatchKeyEvent(event) || super.dispatchKeyEvent(event)
    }

    override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean {
        return worldHost.dispatchGenericMotionEvent(event) || super.dispatchGenericMotionEvent(event)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        val appHost = application as? ExactAppHost
        val url = resolveNewIntentUrl(intent, appHost) ?: return
        deliverReuseUrl(url)
    }

    override fun onSaveInstanceState(outState: Bundle) {
        super.onSaveInstanceState(outState)
        if (EXACT_LOCAL_CALLS) localCalls?.saveRequests(outState)
        outState.putBoolean("exact_primary", isPrimaryWindow)
        outState.putBoolean("exact_rooted", isRootedWindow)
        val h = sessionHandle
        if (h != 0L) {
            try {
                val bytes = owner.submitSync<ByteArray?> {
                    val cur = sessionHandle
                    if (cur == 0L) return@submitSync null
                    try {
                        Native.exportNav(cur)
                    } catch (_: UnsatisfiedLinkError) {
                        null
                    }
                }
                if (bytes != null && bytes.isNotEmpty()) {
                    outState.putByteArray("exact_nav", bytes)
                }
            } catch (_: Throwable) {
            }
        }
    }

    fun deliverReuseUrl(url: String) {
        owner.execute {
            val h = sessionHandle
            if (h != 0L) {
                try {
                    Native.open(h, url, nowMs())
                    drainOwner()
                } catch (_: UnsatisfiedLinkError) {
                }
            }
        }
    }

    private fun createBackCallback(gen: Int): OnBackInvokedCallback {
        if (ExactPredictiveBack.ENABLED && Build.VERSION.SDK_INT >= 34) {
            return Api34PredictiveBack.create(
                onStarted = { edge, touchY ->
                    if (gen != backCallbackGen || !backCallbackRegistered) return@create
                    if (NATIVE_CONTROLS) scene.controls?.interrupt()
                    canvasView.onPredictiveBackStarted(
                        edge,
                        touchY,
                        ::dialogHost.isInitialized && dialogHost.hasOpenDialog(),
                    )
                    if (WINDOW_REQUESTS) revealCapture()
                },
                onProgressed = { progress, edge, touchY ->
                    if (gen != backCallbackGen || !backCallbackRegistered) return@create
                    canvasView.onPredictiveBackProgressed(progress, edge, touchY)
                },
                onCancelled = {
                    if (gen != backCallbackGen || !backCallbackRegistered) return@create
                    canvasView.onPredictiveBackCancelled()
                },
                onInvoked = {
                    if (gen != backCallbackGen || !backCallbackRegistered) return@create
                    dispatchInvokedBack()
                },
            )
        }
        return OnBackInvokedCallback {
            if (gen != backCallbackGen || !backCallbackRegistered) return@OnBackInvokedCallback
            dispatchInvokedBack()
        }
    }

    private fun dispatchInvokedBack() {
        if (NATIVE_CONTROLS) scene.controls?.interrupt()
        if (::dialogHost.isInitialized && dialogHost.hasOpenDialog()) {
            canvasView.cancelPredictiveBackImmediate(clearGestureFence = true)
            return
        }
        val token = canvasView.onPredictiveBackInvoked()
        if (token == 0L) return
        val expectedVisit = canvasView.lastPredictiveBackExpectedVisit()
        checkInputFrame()
        owner.execute {
            val h = sessionHandle
            if (h != 0L) {
                Native.back(h, nowMs(), expectedVisit)
            }
            drainOwnerAndNotifyUi {
                canvasView.onPredictiveBackCommitSettled(
                    token,
                    ::dialogHost.isInitialized && dialogHost.hasOpenDialog(),
                )
            }
        }
    }

    private fun syncBackCallback() {
        if (Build.VERSION.SDK_INT < 33) return
        val shouldIntercept = !activityPaused && scene.predictiveBackEnabled()
        if (shouldIntercept && !backCallbackRegistered) {
            val gen = ++backCallbackGen
            val cb = createBackCallback(gen)
            backCallback = cb
            onBackInvokedDispatcher.registerOnBackInvokedCallback(
                OnBackInvokedDispatcher.PRIORITY_DEFAULT,
                cb,
            )
            backCallbackRegistered = true
        } else if (!shouldIntercept && backCallbackRegistered) {
            // Bump generation BEFORE unregistering so any late async callback posted by
            // WindowOnBackInvokedDispatcher from the retired registration is ignored.
            backCallbackGen++
            if (ExactPredictiveBack.ENABLED && ::canvasView.isInitialized) {
                canvasView.onPredictiveBackCallbackUnregistered()
            }
            backCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            backCallback = null
            backCallbackRegistered = false
        }
    }

    // The scene has its colours resolved, so a new scheme or palette waits for the scene drawn with it.
    private fun requestTheme(nextDark: Boolean, palette: IntArray?) {
        themeState.sampleScheme(nextDark, palette != null) { dark ->
            owner.execute {
                val h = sessionHandle
                if (h == 0L) return@execute
                val paletteChanged = palette != null && themeState.applyToSession(h, palette)
                val schemeChanged = if (VIEWPORT_SCHEME) themeState.requestScheme(dark)
                    else Native.setDark(h, dark) && themeState.requestScheme(dark)
                if (schemeChanged || paletteChanged) drainOwner()
            }
        }
    }

    private fun showTheme(scheme: Boolean?, palette: IntArray?, syncingDialogs: Boolean) {
        val nextDark = scheme ?: darkMode
        if (palette != null) themeState.present(palette)
        val darkChanged = nextDark != darkMode
        darkMode = nextDark
        if (::canvasView.isInitialized) {
            if (darkChanged) canvasView.isDarkMode = nextDark
            canvasView.invalidate()
        }
        if (!splashExit.backgroundCleared) {
            window.decorView.setBackgroundColor(themeState.surfaceArgb(nextDark))
        }
        if (::dialogHost.isInitialized) {
            dialogHost.onThemeChanged(nextDark, syncingDialogs)
        }
        if (NATIVE_SLOTS) scene.eachSlot { it.canvas.invalidate() }
        if (darkChanged) window.applySystemBarAppearance(nextDark)
        windowInsets.padded?.let(::padSafeArea)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // Its button moves.
        if (SELECT_MENUS) scene.dismissMenu()
        deadlineWake.onDisplayChanged()
        updateRefreshRate(displayChanged = true)
        windowInsets.resample()
        requestTheme(isNightMode(newConfig), themeState.sampleFrom(this))
        if (EXACT_WALL_CLOCK) wallClock?.onConfigurationChanged()
        if (DATE_PICKERS) namePickers()
        if (DATE_PICKERS) scene.turnPicker(this)
        scene.tier2.onConfigChanged(
            newConfig.fontScale,
            newConfig.locales.toLanguageTags(),
            owner,
            { sessionHandle },
        ) { _ ->
            drainOwner()
        }
    }

    @Deprecated("Back fallback for API < 33")
    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        // Pre-API 33 devices rely on onBackPressed(); only intercept when the active stack can
        // actually pop or dismiss a modal, otherwise delegate to super so users exit cleanly.
        if (::dialogHost.isInitialized && dialogHost.hasOpenDialog()) return
        if (TEXT_SELECTION && scene.endSelection(canvasView)) return
        if (!shouldInterceptBack(scene.predictiveBackEnabled())) {
            super.onBackPressed()
            return
        }
        dispatchInvokedBack()
    }

    // Without viewport-fit="cover", root padding positions the canvas and fields
    // inside the system bars. The session sees that safe size with zero insets.
    // The canvas extends behind the moving keyboard. Only the owner reads the
    // session, rechecks viewport-fit after each delta and posts padding with each resize.
    internal var inSafeArea = false
    internal lateinit var sized: WindowSample

    private fun resizeWindow(sample: WindowSample) {
        if (POPOVER_ANCHORS && ::dialogHost.isInitialized) dialogHost.placePopovers(windowInsets)
        owner.execute {
            sized = sample
            val h = sessionHandle
            if (h != 0L) {
                resizeSession(h)
                drainOwner()
            }
        }
    }

    internal fun drainOwner(settledFlightSeq: Long = 0L, retry: Boolean = true): DrainOutcome {
        val h = sessionHandle
        if (h == 0L) return DrainOutcome.IDLE
        if (EVENT_STREAMS) streams?.drain(h, nowMs())
        val delta = themeState.drainScheme({ themeState.setDark(h, it, nowMs()) }) {
            if (SCREEN_WAKE) takeWakeDelta(h) else Native.takeDelta(h)
        }
        if (ORIENTATION_LOCK) exchangeOrientation(h)
        val capture = if (WINDOW_REQUESTS) takeWindowRequests(h, delta != null, ::postOwnerResult) else 0
        val flightSeq = if (delta != null) Native.inFlightSeq(h) else 0L
        if (flightSeq > lastIssuedFlightSeq) lastIssuedFlightSeq = flightSeq
        val err = Native.lastError(h)
        if (err.isNotEmpty()) {
            android.util.Log.w("Exact", "session error: $err")
            owner.noteRefusal(err)
        }
        val aborted = try {
            Native.takeAbortedHttp(h)
        } catch (_: UnsatisfiedLinkError) {
            null
        }
        if (aborted != null) {
            val abuf = ByteBuffer.wrap(aborted).order(ByteOrder.LITTLE_ENDIAN)
            if (abuf.remaining() >= 4) {
                val n = abuf.int
                repeat(n.coerceAtMost(abuf.remaining() / 8)) {
                    val id = abuf.long
                    httpCoordinator.abortOnOwner(id)
                    if (SOURCE_PICTURES) releasePicture(id)
                }
            }
        }
        if (EXACT_LOCAL_CALLS) localCalls?.drainCalls(h, owner, { sessionHandle }, ::nowMs, Native.inFlightSeq(h) != 0L) { drainOwner() }
        val reqs = Native.takeHttpRequests(h)
        if (reqs != null) {
            httpCoordinator.tracker.noteInitialHttp()
            for (r in HttpTransport.decodeRequestsFrame(reqs)) dispatchHttp(r)
        }
        val intents = try {
            Native.takeWindowIntents(h)
        } catch (_: UnsatisfiedLinkError) {
            null
        }
        val kept = try {
            Native.takeKept(h)
        } catch (_: UnsatisfiedLinkError) {
            null
        }
        // No bytes mean that a `reset` ended every kept answer, so any window writes them.
        if (kept != null && (kept.isEmpty() || isPrimaryWindow && !isRootedWindow)) {
            keptStore.writeAsync(windowSessionId, kept)
        }
        if (intents != null) {
            dispatchWindowIntents(this, intents, appHandle, isPrimaryWindow)
        }
        if (ExactClipboardWriter.selected) clipboard?.drain()
        if (LIVE_UPDATES) liveUpdates?.drain(h)
        if (ACTION_COMMANDS) drainActions(h, appHandle) {
            activityResumed && !activityDestroyed && sessionHandle == h
        }
        worldPostQueue.drainOnOwner(h, worldHost) {
            postOwnerResult {
                if (activityDestroyed || !::canvasView.isInitialized) {
                    owner.execute { worldPostQueue.clearRetryScheduled() }
                } else {
                    canvasView.postOnAnimation {
                        owner.execute {
                            worldPostQueue.clearRetryScheduled()
                            if (sessionHandle != 0L && worldPostQueue.isNotEmpty()) drainOwner()
                        }
                    }
                }
            }
        }
        if (delta != null && syncViewportFit(h)) owner.scheduleDrain { drainOwner() }
        if (APP_CODE_DEV && delta != null && isPrimaryWindow) keptPage?.write(h)
        deadlineWake.syncOnOwner(h)
        if (WIDGET_VALUES && !activityResumed) saveWidgetValues(this, h)
        val settled = httpCoordinator.tracker.isSettled(hasNewRequests = reqs != null)
        if (delta != null) {
            val headerBuf = ByteBuffer.wrap(delta).order(ByteOrder.LITTLE_ENDIAN)
            val rev = if (delta.size >= 13) headerBuf.long else 0L
            val gen = if (delta.size >= 13) headerBuf.int else 0
            val frameKind = if (delta.size >= 13) headerBuf.get().toInt() and 0xFF else 1
            val whole = frameKind == 1
            val isPosOnly = frameKind == 2
            val scheme = if (APP_SCHEME) takeScheme(h) else themeState.takeScheme(whole)
            val palette = themeState.takePalette(whole)
            val layoutWindow = sized
            postOwnerResult {
                if (activityDestroyed) return@postOwnerResult
                scene.keyboardMotion.hold(layoutWindow)
                canvasView.syncAccessibilityTrackingBeforeDelta()
                if (::dialogHost.isInitialized) dialogHost.syncAccessibilityTrackingBeforeDelta()
                val nvHost = if (EXACT_NATIVE_VIEWS_ENABLED) nativeViewHost else null
                var applied = true
                val commands = decodeScene(scheme, palette, { scene.applyDelta(delta) }, ::showTheme) { e ->
                    android.util.Log.e("Exact", "scene applyDelta failed seq=$flightSeq rev=$rev gen=$gen whole=$whole", e)
                    if (e is PositionsRefused) {
                        // Nothing changed, so local scroll offsets stay while whole recovery runs.
                        if (consecutiveDecodeFailures >= 1) {
                            throw e
                        }
                        consecutiveDecodeFailures++
                        applied = false
                        null
                    } else {
                        if (NATIVE_CONTROLS) scene.controls?.clear()
                        if (::canvasView.isInitialized) canvasView.cancelPredictiveBackImmediate()
                        if (::dialogHost.isInitialized) dialogHost.cancelPredictiveBackImmediate()
                        if (EXACT_NATIVE_VIEWS_ENABLED && nvHost != null) {
                            nvHost.runNativeViewDecodeFailureReset { scene.resetOnDecodeFailure() }
                        } else {
                            scene.resetOnDecodeFailure()
                        }
                        syncBackCallback()
                        if (whole || consecutiveDecodeFailures >= 1) {
                            throw e
                        }
                        consecutiveDecodeFailures++
                        applied = false
                        null
                    }
                }
                // Fields, videos and native views ask what covers them, so the controls go first.
                if (NATIVE_CONTROLS && applied) scene.controls?.sync()
                if (applied && nvHost != null) {
                    val err = nvHost.publishNativeViewScene(
                        rev = rev,
                        whole = whole,
                        onCanvasUpdated = { canvasView.syncGesturesFromScene() },
                        onSyncDialogs = { if (::dialogHost.isInitialized) dialogHost.sync(darkMode, if (FIELD_COMMANDS) commands else null) },
                    )
                    if (err != null) {
                        if (NATIVE_CONTROLS) scene.controls?.clear()
                        if (::canvasView.isInitialized) canvasView.cancelPredictiveBackImmediate()
                        if (::dialogHost.isInitialized) dialogHost.cancelPredictiveBackImmediate()
                        syncBackCallback()
                        if (whole || consecutiveDecodeFailures >= 1) throw err
                        consecutiveDecodeFailures++
                        applied = false
                    }
                }
                if (applied) {
                    consecutiveDecodeFailures = 0
                    publishAppliedScene(
                        isPosOnly = isPosOnly,
                        hasNativeViews = nvHost != null,
                        hasFields = scene.editableChanged || scene.editableIds.isNotEmpty(),
                        hasCommands = (LIST_REVEALS || FIELD_COMMANDS) && commands != null,
                        commitPlacement = { if (LIST_PLACEMENT) scene.placements.commit(scene) },
                        applyAuthoredScroll = { canvasView.applyAuthoredScroll() },
                        syncImages = { syncSceneImages() },
                        syncVideo = { syncMedia() },
                        syncGestures = { canvasView.syncGesturesFromScene() },
                        syncDialogs = { if (::dialogHost.isInitialized) dialogHost.sync(darkMode, if (FIELD_COMMANDS) commands else null) },
                        syncFields = {
                            if (scene.editableChanged || scene.editableIds.isNotEmpty()) {
                                syncNativeFields()
                            }
                        },
                        applyCommands = {
                            if ((LIST_REVEALS || FIELD_COMMANDS) && commands != null) {
                                val sheet = ::dialogHost.isInitialized && dialogHost.hasOpenDialog()
                                val sheetCanvas = if (sheet) dialogHost.topCanvas() else null
                                val inFront = if (REVEAL_RESULTS && ::dialogHost.isInitialized) dialogHost::isExposed else null
                                if (FIELD_COMMANDS) {
                                    val front = if (sheet) dialogHost.topFields() else fieldHost
                                    fun fields(id: Int) = (if (NATIVE_SLOTS) scene.slotOf(id)?.fields else null) ?: front
                                    commands.applyFieldCommands({ run, last ->
                                        run.revealOn(canvasView, sheetCanvas) { it.revealRows(run, last, inFront) }
                                        if (NATIVE_SLOTS) run.revealInSlots(scene, last, inFront)
                                    }, { id, anchor, edge ->
                                        val fields = fields(id)
                                        fields.inOrder(id) { fields?.selectRange(id, anchor, edge) }
                                    }, { id, blur ->
                                        val own = if (NATIVE_SLOTS) scene.slotOf(id)?.canvas else null
                                        fields(id).moveFocus(own ?: if (sheet) sheetCanvas else canvasView, id, blur)
                                        // Without an id it takes the focus from any element.
                                        if (NATIVE_SLOTS && id == 0) scene.eachSlot { it.fields.moveFocus(it.canvas, id, blur) }
                                    }) { id, words ->
                                        val fields = fields(id)
                                        fields.inOrder(id) { fields?.formatField(id, words) }
                                    }
                                } else {
                                    commands.revealOn(canvasView, sheetCanvas) { it.revealRows(commands, true, inFront) }
                                    if (NATIVE_SLOTS) commands.revealInSlots(scene, true, inFront)
                                }
                            }
                        },
                        registerSplashExit = {
                            splashExit.afterApply(scene)?.let { frame ->
                                rootLayout.viewTreeObserver.registerFrameCommitCallback(frame)
                                if (ExactDialogHost.ENABLED && ::dialogHost.isInitialized) {
                                    dialogHost.topWindow()?.decorView?.viewTreeObserver?.registerFrameCommitCallback(frame)
                                }
                            }
                        },
                        updateCanvas = {
                            canvasView.onSceneUpdated()
                            if (::dialogHost.isInitialized) {
                                dialogHost.onSceneUpdated()
                                if (POPOVER_ANCHORS) dialogHost.placePopovers(windowInsets)
                            }
                        },
                        finishAndAcknowledge = {
                            if (MOTION_RESULTS) scene.motionResults?.settle()
                            if (CANVAS_CAPTURE) finishCaptures(true)
                            if (WINDOW_REQUESTS) applyCapture(capture)
                            if (!isPosOnly && ExactPredictiveBack.ENABLED) {
                                canvasView.onPredictiveBackSceneUpdated(
                                    ::dialogHost.isInitialized && dialogHost.hasOpenDialog(),
                                )
                            }
                            if (!isPosOnly && scene.entriesChanged) {
                                scene.entriesChanged = false
                                syncBackCallback()
                            }
                            fieldResults.flushThrough(flightSeq)
                            if (!reportedFullyDrawn && settled && scene.roots.isNotEmpty()) {
                                reportedFullyDrawn = true
                                canvasView.postOnAnimation {
                                    if (activityDestroyed) return@postOnAnimation
                                    try {
                                        reportFullyDrawn()
                                    } catch (_: Throwable) {
                                    }
                                }
                            }
                            val targets = if (EXACT_LOCAL_CALLS && EXACT_NATIVE_VIEWS_ENABLED) {
                                nativeViewHost?.captureCommandTargets()
                            } else null
                            owner.post {
                                val cur = sessionHandle
                                if (cur != 0L) {
                                    val ok = Native.acknowledgeDelta(cur, flightSeq, rev, gen)
                                    check(ok) { "failed to acknowledge live flight $flightSeq rev=$rev gen=$gen" }
                                    if (EXACT_LOCAL_CALLS) localCalls?.publishTargets(targets)
                                    if (EXACT_NATIVE_VIEWS_ENABLED) nativeViewHost?.sendWaitingSizes(cur, rev)
                                    drainOwner(settledFlightSeq = flightSeq)
                                }
                            }
                            // Recovered input can finish once the owner acknowledges this snapshot.
                            if (LAYOUT_PANS && whole) scene.finishInterruptedPan()
                            if (EXACT_NATIVE_VIEWS_ENABLED) nativeViewHost?.flushPendingNativeViewEvents()
                        },
                    )
                } else {
                    if (CANVAS_CAPTURE) finishCaptures(false)
                    if (IMAGE_EVENTS && scene.revision == 0L) images.suspendImageEvents()
                    owner.post {
                        val cur = sessionHandle
                        if (cur != 0L) {
                            val ok = Native.refuseDelta(cur, flightSeq, rev, gen)
                            check(ok) { "failed to refuse live flight $flightSeq rev=$rev gen=$gen" }
                            if (EXACT_LOCAL_CALLS) localCalls?.publishTargets(null)
                            drainOwner(settledFlightSeq = flightSeq)
                        }
                    }
                }
                scene.keyboardMotion.release()
            }
            if (SOURCE_PICTURES) forgetPictures()
            ownerSettleWaiters?.takeReadyOnDelta(settledFlightSeq, flightSeq)?.let(::dispatchSettledWaiters)
            return DrainOutcome.DELTA
        }
        val withheld = Native.hasPendingRevision(h)
        // The scene that no longer shows a released picture can still wait here.
        if (SOURCE_PICTURES && !withheld) forgetPictures()
        val scheme = if (APP_SCHEME) null else themeState.takeScheme(!withheld)
        val palette = themeState.takePalette(!withheld)
        if (scheme != null || palette != null) {
            postOwnerResult { if (!activityDestroyed) showTheme(scheme, palette, syncingDialogs = false) }
        }
        if (!withheld && settledFlightSeq > 0L) {
            val releaseSeq = settledFlightSeq + 1L
            postOwnerResult {
                if (!activityDestroyed) {
                    fieldResults.flushThrough(releaseSeq)
                }
            }
        }
        val inFlight = withheld && Native.inFlightSeq(h) != 0L
        // A failed measurement has no acknowledgement to wake us. Retry once
        // behind queued inputs, then let the next edit or measurement resume it.
        if (withheld && !inFlight && retry) owner.scheduleDrain { drainOwner(settledFlightSeq, retry = false) }
        ownerSettleWaiters?.takeReadyOnNoDelta(settledFlightSeq, withheld, inFlight)?.let(::dispatchSettledWaiters)
        if (!withheld && settled && !reportedFullyDrawn) {
            // Kept commit-0 hydrated scene may match the live refresh identically (no scene delta
            // on refresh); still reportFullyDrawn() once initial HTTP finishes (`LLP 1240.002` D4).
            postOwnerResult {
                if (!activityDestroyed && !reportedFullyDrawn && scene.roots.isNotEmpty()) {
                    reportedFullyDrawn = true
                    canvasView.postOnAnimation {
                        if (activityDestroyed) return@postOnAnimation
                        try {
                            reportFullyDrawn()
                        } catch (_: Throwable) {
                        }
                    }
                }
            }
        }
        return if (withheld) DrainOutcome.WITHHELD else DrainOutcome.IDLE
    }

    private fun openSheets() = if (::dialogHost.isInitialized) dialogHost else null

    private fun syncSceneImages() =
        syncSceneImages(images, windowInsets.current, openSheets())

    private fun syncOverlays(scrolled: Boolean = false) {
        syncNativeFields(scrolled)
        syncSceneImages()
        syncMedia()
        if (EXACT_NATIVE_VIEWS_ENABLED) nativeViewHost?.syncNativeViewHost()
        if (POPOVER_ANCHORS && ::dialogHost.isInitialized) dialogHost.placePopovers(windowInsets)
    }

    private fun syncMedia() {
        if (EXACT_VIDEO_ENABLED && ::videoHost.isInitialized) videoHost.sync()
        if (WEB_FRAMES) scene.frames?.sync()
    }

    internal fun endComposition() {
        if (::dialogHost.isInitialized) dialogHost.topFields()?.endComposition()
        if (::fieldHost.isInitialized) fieldHost.endComposition()
        if (NATIVE_SLOTS) scene.eachSlot { it.fields.endComposition() }
    }

    /** Synchronize only live editable nodes, in `O(#editable * depth)` (`LLP 1246.000` D4). */
    private fun syncNativeFields(scrolled: Boolean = false) {
        if (::fieldHost.isInitialized && !(UNIFORM && scrolled && fieldHost.staysBehind())) {
            fieldHost.sync(darkMode)
        }
        if (NATIVE_SLOTS) scene.eachSlot { it.fields.sync(it.canvas.isDarkMode) }
    }

    internal fun nowMs(): Long = (SystemClock.elapsedRealtime() - bootStartMs).coerceAtLeast(0L)

    override fun onDestroy() {
        splashExit.finish()
        if (NATIVE_CONTROLS) {
            scene.controls?.clear()
            scene.controls = null
        }
        presentations.removeCallbacks(restOwner)
        if (DATE_PICKERS) scene.dismissPicker()
        if (SELECT_MENUS) scene.dismissMenu()
        scene.layoutMotion.clear()
        if (SHARED_ELEMENTS) {
            scene.shared.clear()
            scene.shared.view = null
        }
        if (EXIT_MOTION) {
            scene.exits.clear()
            scene.exits.view = null
        }
        deadlineWake.onDestroy()
        if (EXACT_WALL_CLOCK) wallClock?.onDestroy()
        if (LIVE_UPDATES) liveUpdates?.retire()
        if (WIDGET_VALUES) widgets?.retireWidgets()
        if (::dialogHost.isInitialized) dialogHost.onDestroy()
        // A view can still use a shared service as it goes. closeCalls closes the services.
        if (EXACT_NATIVE_VIEWS_ENABLED) nativeViewHost?.onDestroyNativeViewHost()
        if (EXACT_LOCAL_CALLS) localCalls?.closeCalls()
        if (::videoHost.isInitialized) {
            if (EXACT_VIDEO_ENABLED || WEB_FRAMES) canvasView.setVideoTransformListener(null)
            if (WEB_FRAMES) scene.frames?.clear(true)
            videoHost.onDestroy()
        }
        worldHost.onDestroy()
        foldBridge?.stop()
        foldBridge = null
        if (Build.VERSION.SDK_INT >= 33 && backCallbackRegistered) {
            backCallbackGen++
            backCallback?.let { onBackInvokedDispatcher.unregisterOnBackInvokedCallback(it) }
            backCallback = null
            backCallbackRegistered = false
        }
        if (windowSessionId != 0L) {
            (application as? ExactAppHost)?.unregisterActivity(windowSessionId)
        }
        activityDestroyed = true
        if (framePending) canvasView.removeCallbacks(presentInput)
        if (::keptStore.isInitialized) keptStore.shutdown()
        if (::canvasView.isInitialized) {
            canvasView.cancelPredictiveBackImmediate(clearGestureFence = true)
            canvasView.destroyGestures()
        }
        if (::fieldHost.isInitialized) fieldHost.clearPredictiveBackTransform()
        owner.close {
            ownerSettleWaiters?.clear()
            if (EVENT_STREAMS) streams?.close()
            if (::preloadCache.isInitialized) preloadCache.finishLaunch()
            if (::httpCoordinator.isInitialized) httpCoordinator.tracker.clear()
            val h = sessionHandle
            sessionHandle = 0L
            if (h != 0L) Native.destroy(h)
            if (UNIFORM) scene.uniform.close()
            if (OWNS_APP && application !is ExactAppHost) {
                val app = appHandle
                appHandle = 0L
                if (app != 0L) Native.appDestroy(app)
            }
        }
        if (::httpTransport.isInitialized) httpTransport.shutdown()
        if (::images.isInitialized) images.shutdown()
        super.onDestroy()
    }

    internal companion object {
        /** An activity whose application is no [ExactAppHost] makes an app of its own for these features. */
        private const val OWNS_APP = EXACT_OPEN_URL || EVENT_STREAMS || COLLECTION
        const val EXTRA_EXACT_URL = "exact_url"
        /** `exact dev` starts the app again at the page that it showed. */
        const val EXTRA_KEEP_PAGE = "exact_keep_page"
        const val EXTRA_EXACT_ROOTED = "exact_rooted"
        const val EXTRA_INTERNAL_TOKEN = "exact_launch_token"
        const val NATIVE_EVENT_FOCUS = 4
        const val NATIVE_EVENT_BLUR = 5
        const val NATIVE_EVENT_CHANGE = 20
        fun shouldInterceptBack(predictiveBackEnabled: Boolean): Boolean = predictiveBackEnabled

        fun shouldSyncFieldText(
            hasFocus: Boolean,
            composing: Boolean,
            currentText: String,
            nodeText: String,
        ): Boolean = !hasFocus && !composing && currentText != nodeText
    }
}
