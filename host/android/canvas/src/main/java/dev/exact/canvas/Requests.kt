package dev.exact.canvas

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.ClipData
import android.content.ClipDescription
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.util.Log
import android.view.Choreographer
import android.view.HapticFeedbackConstants
import androidx.core.content.ContextCompat

/**
 * What exact2 asks of the platform, acted on (LLP 1115.001 D5): the one channel out. exact2 queues a request and
 * wakes the reader; whoever holds the host takes the queue ([Native.requests], on exact2's thread) and hands it to
 * the main thread, where [perform] reads it. A request with an answer (the share sheet) is answered later by its id
 * ([Exact.answer]). `host/android/README.md` has the kinds and their words; `host/painted/src/presenter/requests.rs`
 * writes them.
 *
 * Everything here is the platform's own: an `Intent` for a link, `performHapticFeedback` for a haptic, the system's
 * clipboard and its Sharesheet. Nothing is imitated, and the reader has no dependency for any of it.
 */
internal class Requests(private val activity: ExactActivity) {
    private val appTitle = activity.title

    /** The view a haptic is played through and whose keyboard is shown: the activity's reader, as it is made. */
    var view: ExactView? = null
    /** Called with whether system Back has somewhere to go in the app (LLP 1115.001 D6). */
    var back: (Boolean) -> Unit = {}
    /** Whether the presenter's canvas routing currently takes pad input (LLP 1133.022 D4). */
    var padInput = false
        private set
    /** The top layer's windows (LLP 1115.001 D10): what exact2 says of its open surface goes to them. */
    var surfaces: Surfaces? = null
    /** The GPU surfaces' haptics (LLP 1009 D10), made at the first, and whether the activity is paused, which they are
     * made with: the first may come after a pause. */
    private var haptics: SurfaceHaptics? = null
    private var paused = false

    /** `x_log_requests=1` (exact2's EXACT_LOG_REQUESTS): each request as it is acted on, to the log. A haptic or a
     * clipboard write shows nowhere else. */
    private val log = android.system.Os.getenv("EXACT_LOG_REQUESTS") == "1"

    /** The share sheets that are up, by their requests' ids: none has answered yet. */
    private val sharing = HashSet<Int>()
    private val shared = activity.packageName + ".exact.SHARED"
    /** The Sharesheet tells what was chosen (a target, or from Android 15 one of its own actions) to the sender it
     * was given: a choice is a share. Registered at the first share, not at launch, which it would only slow. */
    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            val id = intent.getIntExtra(ID, 0)
            if (sharing.remove(id)) Exact.answer(id, "shared")
        }
    }
    private var listening = false
    private var sound: SoundOutput? = null
    private var foreground = true

    fun soundState() = sound?.state()

    fun foreground(on: Boolean) { foreground = on; sound?.foreground(on) }

    private fun sounds(text: String) {
        val body = org.json.JSONObject(text)
        val ops = body.getJSONArray("ops")
        if (sound == null && (0 until ops.length()).any { ops.getJSONObject(it).getInt("kind") == 1 }) {
            val info = activity.packageManager.getApplicationInfo(activity.packageName, android.content.pm.PackageManager.GET_META_DATA)
            val policy = SoundPolicy.of(info.metaData?.getString("dev.exact.audioSession") ?: "ambient")
            sound = SoundOutput(activity, { AssetRoot.of(activity) }, policy).also { if (!foreground) it.foreground(false) }
        }
        sound?.apply(body)
    }

    /** Hears the chooser's result broadcast, which the chooser sends as this app, the maker of its `PendingIntent`: from
     * Android 13 the receiver is not exported, and before it, where a receiver registered at run time is, AndroidX's
     * requires `<package>.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION`, a signature permission, so that only an app signed
     * with this app's certificate and holding it may send it (`ContextCompat.RECEIVER_NOT_EXPORTED`). AndroidX's library
     * manifest declares and requests it, merged into an app's own by default; an app whose manifest drops either cannot
     * share before Android 13. */
    private fun listen() {
        if (listening) return
        ContextCompat.registerReceiver(activity, receiver, IntentFilter(shared), ContextCompat.RECEIVER_NOT_EXPORTED)
        listening = true
    }

    /** The requests in [words]: for each its kind, its id, the count of words that follow, and those words. A kind
     * this reader does not know is skipped by its count. */
    fun perform(words: IntArray, module: ModuleSession? = ModuleSession.current) {
        var i = 0
        while (i + 3 <= words.size) {
            val kind = words[i]; val id = words[i + 1]; val body = i + 3
            i = body + words[i + 2]
            if (i > words.size) return
            if (log) Log.i(TAG, "request $id kind $kind")
            try {
                when (kind) {
                    OPEN -> {
                        open(string(words, body).first)
                        Exact.answer(id, "opened")
                    }
                    AUTH -> {
                        val (url, next) = string(words, body)
                        val (callback, after) = string(words, next)
                        val (state, end) = string(words, after)
                        Auth.open(activity, id, url, callback, state, end < i && words[end] != 0)
                    }
                    AUTH_END -> Auth.end(words[body])
                    HAPTIC -> haptic(words[body])
                    COPY -> copy(string(words, body).first)
                    SHARE -> share(id, words, body, i)
                    SHOW_FILE -> showFile(id, words, body)
                    BACK -> back(words[body] != 0)
                    PAD_INPUT -> padInput = words[body] != 0
                    // The second word, from D8 on: the hosted field the keyboard is for (0: one exact2 paints).
                    KEYBOARD -> view?.keyboard(words[body], if (i - body > 1) words[body + 1] else 0)
                    SURFACE -> surfaces?.told(words, body)
                    // `wakelock="screen"` (LLP 1125 D11): the platform's own view attribute.
                    KEEP_SCREEN_ON -> view?.keepScreenOn = words[body] != 0
                    PICK -> pick(id, words, body)
                    HATCH -> activity.hatches()?.told(words, body, i)
                    MODULE -> Extensions.call(id, string(words, body).first, module)
                    PRESENCE -> Presence.check(string(words, body).first)
                    VIDEO_PICTURE -> activity.picture.request(if (i == body) null else pictureTarget(words, body))
                    ACTIVITY -> Activities.request(string(words, body).first)
                    ORIENTATION -> orientation.told(words, body)
                    // The surface, then its message's JSON.
                    SURFACE_HAPTIC -> (haptics ?: SurfaceHaptics(activity, paused).also { haptics = it }).told(words[body], string(words, body + 1).first)
                    SOUND -> sounds(string(words, body).first)
                    FILES -> files(id, words, body)
                    ASSETS -> { sound?.reroot(); activity.assetsMoved() }
                    WINDOW_TITLE -> activity.title = if (body == i) appTitle else string(words, body).first
                    DRAG -> drag(words, body)
                }
            } catch (e: RuntimeException) {
                // The platform refused (no activity to start from, a full clipboard transaction): the app goes on.
                if (kind == OPEN) {
                    // ActivityNotFoundException can include the full URL in its message.
                    Log.w(TAG, "openURL: ${e.javaClass.simpleName}")
                    Exact.answer(id, "failed")
                    continue
                }
                Log.w(TAG, "request $id kind $kind: $e")
                // A share or showFile answers whether or not its sheet was up: one refused before it opened is waited for too.
                if (kind == FILES || kind == SHARE || kind == SHOW_FILE) { sharing.remove(id); Exact.answer(id, e.message ?: e.javaClass.simpleName) }
            }
        }
    }

    /** The session's orientation lock (LLP 1133.029 D6), on this activity. */
    private val orientation = Orientation(activity) { w, at -> string(w, at) }

    /** The pickers that are up, by their requests' ids, and what closes each: none has answered yet. */
    private val picking = HashMap<Int, () -> Unit>()

    /**
     * A date or time control's picker (LLP 1115.001.000 D1): the control's hatch may set what it offers or take it
     * over ([ExactHatches.picker]); else the activity's [ExactActivity.pickers] shows it. Its answer is the value
     * chosen, in HTML's form, or null when it was dismissed. `x_log_requests=1` logs when it first drew, from the
     * request and from the touch that asked for it.
     */
    private fun pick(id: Int, w: IntArray, at: Int) {
        val node = w[at]
        val (kind, a) = string(w, at + 1)
        val (value, b) = string(w, a)
        val (min, c) = string(w, b)
        val (max, d) = string(w, c)
        val (step, e) = string(w, d)
        val picker = ExactPicker(kind, value, min, max, step, w[e].takeIf { it != 0 }, if (w[e + 1] == 0) null else w[e + 1] == 2)
        activity.hatches()?.picker(node, picker)
        picking[id] = {}
        val answer = { chosen: String? -> if (picking.remove(id) != null) Exact.answer(id, chosen) }
        val asked = SystemClock.uptimeMillis()
        val touched = Exact.touched
        val drawn = {
            if (log) Choreographer.getInstance().postFrameCallback {
                val now = SystemClock.uptimeMillis()
                Log.i(TAG, "picker $kind: its first frame ${now - asked} ms after the request, ${now - touched} after the touch")
            }
        }
        val own = picker.show
        try {
            val close = if (own != null) { own(answer); {} } else activity.pickers.show(activity, picker, drawn, answer)
            if (id in picking) picking[id] = close
        } catch (e: Exception) {
            // A hatch's picker or the platform's that failed to show: the control is left as it was.
            Log.e(TAG, "picker $kind: $e")
            answer(null)
        }
    }

    private fun files(id: Int, words: IntArray, body: Int) {
        var at = body + 3
        val accept = List(words[body + 2]) {
            val (type, next) = string(words, at)
            at = next
            type
        }
        FilePicker.show(activity, accept, words[body + 1] != 0) { Exact.answer(id, it) }
    }

    /** Web links open in a browser or the app that claims them. Mail and messages open a composer,
     * telephone numbers open the dialer, and other declared schemes go to their registered activity. */
    private fun open(url: String) {
        val uri = Uri.parse(url).normalizeScheme()
        val intent = when (uri.scheme?.lowercase()) {
            "mailto", "sms" -> Intent(Intent.ACTION_SENDTO, uri)
            "tel" -> Intent(Intent.ACTION_DIAL, uri)
            // The app's page in Settings (LLP 1133.002 D11), where its permissions are.
            "app-settings" -> Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", activity.packageName, null))
            "http", "https" -> Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)
            else -> Intent(Intent.ACTION_VIEW, uri)
        }
        activity.startActivity(intent)
    }

    /**
     * A haptic, by exact2's number for it (`presenter::Haptic`), as the constant of Android's that fits. Android
     * names occasions, not strengths; under them are a texture tick, a tick, a click, a heavy click and a double
     * click, which is what these choose by:
     *
     * - `selection` (1): a segment's tick (Android 14), else the clock's;
     * - `impact-light` (2) a tick, `impact-medium` (3) a click, `impact-heavy` (4) a heavy click, `impact-soft` (5)
     *   the texture tick. `impact-rigid` (6) has none of its own (no click is sharper than another) and is the click;
     * - `success` (7) is confirm and `error` (9) reject. `warning` (8) has none of its own and is reject too.
     *
     * The system plays it or not by the person's touch feedback setting.
     */
    private fun haptic(kind: Int) {
        val c = when (kind) {
            1 -> if (Build.VERSION.SDK_INT >= 34) HapticFeedbackConstants.SEGMENT_TICK else HapticFeedbackConstants.CLOCK_TICK
            2 -> HapticFeedbackConstants.CONTEXT_CLICK
            3, 6 -> HapticFeedbackConstants.VIRTUAL_KEY
            4 -> HapticFeedbackConstants.LONG_PRESS
            5 -> HapticFeedbackConstants.TEXT_HANDLE_MOVE
            7 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.CONFIRM else Legacy.haptic(kind)
            8, 9 -> if (Build.VERSION.SDK_INT >= 30) HapticFeedbackConstants.REJECT else Legacy.haptic(kind)
            else -> return
        }
        val played = view?.performHapticFeedback(c)
        if (log) Log.i(TAG, "haptic $kind: performHapticFeedback($c) = $played")
    }

    /** The clipboard. From Android 13 the system shows what was copied itself. */
    private fun copy(text: String) {
        AgentClipboard.copy(activity, appTitle, text)
        if (log) Log.i(TAG, "copied ${text.length} characters")
    }

    /**
     * The Sharesheet, with the Web Share API's three members as Chrome on Android hands them over: the text and the
     * URL are the text shared, the title its subject and the sheet's own title. Its answer is `shared` when the
     * sheet says something was chosen ([receiver]) and `dismissed` when the person is back here and it said nothing
     * ([resumed]): the platform tells no more, and never that the share was finished in the app chosen.
     */
    private fun share(id: Int, w: IntArray, at: Int, end: Int) {
        val given = w[at]
        val (title, afterTitle) = string(w, at + 1)
        val (text, afterText) = string(w, afterTitle)
        var (url, i) = string(w, afterText)
        // The files, each an `app:/` path the runner admitted, as content URIs of the app's provider (LLP 1094.000 D7).
        val files = ArrayList<Pair<Uri, String>>()
        while (i < end) {
            val (src, next) = string(w, i)
            i = next
            val uri = Files.uri(activity, src)
                ?: return Exact.answer(id, "$src could not be read: the app has no such file; write it before sharing it")
            files += uri to Files.type(src)
        }
        val words = listOfNotNull(text.takeIf { given and 2 != 0 }, url.takeIf { given and 4 != 0 }).joinToString(" ")
        val send = sendIntent(title.takeIf { given and 1 != 0 }, words, files)
        // The sheet fills in what was chosen, so the intent is mutable; it names this package, so only this app gets it.
        val chosen = PendingIntent.getBroadcast(
            activity, id, Intent(shared).setPackage(activity.packageName).putExtra(ID, id),
            PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_ONE_SHOT or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        listen()
        sharing.add(id)
        activity.startActivity(Intent.createChooser(send, null, chosen.intentSender))
    }

    /** `showFile(path, title=)` (LLP 1069.012): open an `app:/` file in Android's viewer via the unexported
     * `Files` content provider with `FLAG_GRANT_READ_URI_PERMISSION`. */
    private fun showFile(id: Int, w: IntArray, at: Int) {
        val (path, next) = string(w, at)
        val (title, _) = string(w, next)
        val uri = Files.uri(activity, path, title)
            ?: return Exact.answer(id, "$path could not be read: the app has no such file")
        val view = Intent(Intent.ACTION_VIEW)
            .setDataAndType(uri, Files.type(path))
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        try {
            activity.startActivity(view)
            Exact.answer(id, "opened")
        } catch (_: android.content.ActivityNotFoundException) {
            Exact.answer(id, "no app can open this file type")
        }
    }

    /** A node's drag out of the app ([DragOut]): the node, its box and the finger in the view's pixels, 1 when an
     * assistive service started it, its text and URL, its files' count and each file as the node names it and the
     * name it is offered under, then its formatted text and its pictures (LLP 1094.000 D19). */
    private fun drag(w: IntArray, at: Int) {
        val ask = DragOut.read(w, at)
        val lift = DragOut.Lift(ask.lift, activity)
        val view = view ?: return DragOut.refused(lift, "drag: not begun: the window has no view to drag from")
        val clip = DragOut.clip(activity, ask.text, ask.url, ask.files, ask.html, ask.pictures)
            ?: return DragOut.refused(lift, "drag: nothing to drag: the node carries no text, no URL and no file the app has")
        if (!ask.service) return DragOut.start(activity, view, ask.box, ask.finger, clip, lift) { activity.windowDragging }
        if (activity.windowDragging) return DragOut.refused(lift, DragOut.UNHEARD)
        if (!activity.access.drag(ask.node, clip, DragOut.flags(true, Build.VERSION.SDK_INT), lift)) {
            DragOut.refused(lift, "drag: the platform began no drag for the service: another drag is under way, or the node is gone")
        }
    }

    /** The activity is in front again. A share sheet that was up and has said nothing was dismissed: answered so a
     * moment later, since the sheet's word of a choice is a broadcast and may land just after. */
    fun resumed() {
        paused = false
        haptics?.suspended = false
        if (sharing.isEmpty()) return
        val waiting = sharing.toIntArray()
        activity.window.decorView.postDelayed({ for (id in waiting) if (sharing.remove(id)) Exact.answer(id, "dismissed") }, DISMISSED_MS)
    }

    /** Paused: no surface's haptics play until [resumed]. */
    fun paused() { paused = true; haptics?.suspended = true }

    /** The activity goes: no sheet of its answers any more, and each still up is cancelled. */
    fun destroy() {
        haptics?.destroy()
        sound?.destroy()
        if (listening) activity.unregisterReceiver(receiver)
        for (id in sharing) Exact.answer(id, null)
        sharing.clear()
        // Each picker closes with its activity, and answers null as it does; a hatch's own is answered here.
        for ((id, close) in picking.toList()) {
            try { close() } catch (e: Exception) { Log.w(TAG, "picker: $e") }
            if (picking.remove(id) != null) Exact.answer(id, null)
        }
    }

    companion object {
        /** No activity can open UI, but process-owned waits still receive their cleanup, and the extensions, which
         * outlive the activity, still answer their calls: one that needs an activity says so in its answer. */
        fun detached(words: IntArray, module: ModuleSession? = ModuleSession.current) {
            var i = 0
            while (i + 3 <= words.size) {
                val kind = words[i]; val id = words[i + 1]; val body = i + 3
                i = body + words[i + 2]
                if (i > words.size) return
                when (kind) {
                    OPEN -> Exact.answer(id, "failed")
                    FILES -> Exact.answer(id, "file picker: activity unavailable")
                    AUTH -> Exact.answer(id, "cancelled")
                    AUTH_END -> Auth.end(words[body])
                    MODULE -> Extensions.call(id, string(words, body).first, module)
                    PRESENCE -> Presence.check(string(words, body).first)
                    VIDEO_PICTURE -> if (i != body) pictureTarget(words, body).tell("pictureinpictureerror", "activity unavailable", "")
                    ACTIVITY -> Activities.request(string(words, body).first)
                }
            }
        }

        /**
         * The Sharesheet's intent: the text and the URL as its text, the title as its subject, and [files] (content URIs
         * and their types) as its streams, typed by the one type they share, else by their one family with any subtype,
         * else as any type (`image/png`; `image/png` and `image/jpeg` as `image/*`; with `application/pdf` as `*/*`), with a
         * read grant the chooser passes on to the app chosen (`Intent.createChooser`). The text is one `EXTRA_TEXT`, left
         * out where files go without it, whether one file or several: the Sharesheet's preview and AndroidX's
         * `ShareCompat.IntentReader` read it so, though `ACTION_SEND_MULTIPLE`'s documentation allows a list. With files
         * the text is in no other place, the clip holding the streams alone, since the Sharesheet takes out only
         * `EXTRA_TEXT` where the person turns off a link it offers to include; a receiver that reads text only from the
         * clip, or only as a list, gets none.
         */
        fun sendIntent(title: String?, words: String, files: List<Pair<Uri, String>>): Intent {
            val many = files.size > 1
            val send = Intent(if (many) Intent.ACTION_SEND_MULTIPLE else Intent.ACTION_SEND).setType("text/plain")
            if (words.isNotEmpty() || files.isEmpty()) send.putExtra(Intent.EXTRA_TEXT, words)
            if (title != null) { send.putExtra(Intent.EXTRA_SUBJECT, title); send.putExtra(Intent.EXTRA_TITLE, title) }
            if (files.isEmpty()) return send
            val types = files.map { it.second }.distinct()
            val families = types.map { it.substringBefore('/') }.toSet()
            send.type = types.singleOrNull() ?: families.singleOrNull()?.let { "$it/*" } ?: "*/*"
            val uris = ArrayList(files.map { it.first })
            if (many) send.putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris) else send.putExtra(Intent.EXTRA_STREAM, uris[0])
            // The clip, which carries the read grants, holds the streams alone and says what they are, as a receiver may ask
            // it before opening one.
            send.clipData = ClipData(ClipDescription(null, types.toTypedArray()), ClipData.Item(uris[0])).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
            send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            return send
        }

        /** The string at [at]: its bytes' count, then UTF-8 padded to whole words. And the index after it. */
        internal fun string(w: IntArray, at: Int): Pair<String, Int> {
            val n = w[at]
            val bytes = ByteArray(n) { k -> (w[at + 1 + k / 4] ushr (8 * (k % 4))).toByte() }
            return String(bytes, Charsets.UTF_8) to at + 1 + (n + 3) / 4
        }

        private const val TAG = "exact"
        private const val ID = "id"
        /** The kinds (`presenter::Request`). */
        const val OPEN = 1
        const val HAPTIC = 2
        const val COPY = 3
        const val SHARE = 4
        const val BACK = 5
        const val KEYBOARD = 6
        const val SURFACE = 7
        const val KEEP_SCREEN_ON = 8
        const val PICK = 9
        const val HATCH = 10
        const val MODULE = 11
        const val PRESENCE = 12
        const val ORIENTATION = 13
        const val PAD_INPUT = 14
        const val SURFACE_HAPTIC = 15
        const val SOUND = 16
        const val AUTH = 17
        const val AUTH_END = 19
        const val FILES = 18
        const val ASSETS = 20
        const val WINDOW_TITLE = 22
        const val DRAG = 23
        const val ACTIVITY = 24
        const val VIDEO_PICTURE = 25
        const val SHOW_FILE = 26
        private fun pictureTarget(words: IntArray, at: Int) = MediaAllocation(words[at], words[at + 1], words[at + 2],
            (words[at + 3].toLong() and 0xffffffffL) or (words[at + 4].toLong() shl 32))
        /** How long after the activity is in front again a share sheet's choice is still waited for. */
        private const val DISMISSED_MS = 500L
    }
}
