// Native Android session adapter for `@exact/clipboard`
// (LLP 1172.008 E2/E3/E7/E12, LLP 1172.008.000 §3.7, LLP 1209.003 D1).
// Implements the generated `ExactClipboardCoreSlice`. HTML and PNG/APNG go through the one
// shared Rust sanitizer over its JNI entry points (`src/ffi.rs`); this file sanitizes nothing
// itself. One lock guards the session's destroyed flag and its spill files, so a file is
// never tracked after `destroy()` has drained them. Nothing is process-wide (P12).
package exact.modules.exact_clipboard

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import exact.runtime.CallContext
import java.io.File
import java.io.FileOutputStream
import java.util.UUID

/** `src/ffi.rs`'s `Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_*` symbols. */
object ExactClipboardSanitizer {
    /** UTF-8 HTML in and out; throws `IllegalArgumentException` with the wire code. */
    @JvmStatic
    external fun sanitizeHtml(input: ByteArray): ByteArray

    /** The plain-text alternative of the UTF-8 bytes returned by [sanitizeHtml]. */
    @JvmStatic
    external fun plainText(clean: ByteArray): ByteArray

    /** PNG/APNG in, the kept chunks out; throws `IllegalArgumentException` with the wire code. */
    @JvmStatic
    external fun sanitizePng(input: ByteArray): ByteArray
}

/**
 * Session-scoped Android adapter for `@exact/clipboard`.
 *
 * An image reaches other apps only through a content URI, so [publishSpill] maps a spill file
 * to the URI the app's file provider serves it at; without one, `writePng` refuses before it
 * writes anything.
 */
class ExactClipboardSession(
    private val context: Context,
    private val publishSpill: ((File) -> Uri)? = null,
    private val spillTtlMs: Long = 60_000L,
    private val sessionId: Long? = null,
) : ExactClipboardCoreSlice, AutoCloseable {
    companion object {
        const val PACKAGE_ID: String = "@exact/clipboard"
        const val SLICE_NAME: String = "core"
        const val MAX_CLIPBOARD_BYTES: Long = 64L * 1024 * 1024

        /** UTF-8 length of [text], counted without encoding it. */
        fun utf8Length(text: CharSequence): Long {
            var bytes = 0L
            var i = 0
            while (i < text.length) {
                val c = text[i]
                bytes += when {
                    c.code < 0x80 -> 1
                    c.code < 0x800 -> 2
                    Character.isHighSurrogate(c) && i + 1 < text.length &&
                        Character.isLowSurrogate(text[i + 1]) -> {
                        i += 1
                        4
                    }
                    else -> 3
                }
                i += 1
            }
            return bytes
        }
    }

    private val lock = Any()

    /** Read and written only under [lock]. */
    private var destroyed = false
    private val tempFiles = HashMap<File, Long>()

    /** This session's own spill directory; no other session writes in it. */
    private val spillDir = File(context.cacheDir, "exact-clipboard-${UUID.randomUUID()}")

    private val clipboardManager =
        context.applicationContext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    override suspend fun readText(
        context: CallContext,
        args: ExactClipboard_ReadTextArgs,
    ): ClipboardText {
        admit("readText", context, needsActivation = true)
        val manager = requireManager()
        val clip = manager.primaryClip
        val value = if (clip != null && clip.itemCount > 0) {
            clip.getItemAt(0)?.coerceToText(this.context.applicationContext)
        } else {
            null
        }
        if (value != null && utf8Length(value) > MAX_CLIPBOARD_BYTES) {
            throw tooLarge("clipboard text")
        }
        return ClipboardText(text = value?.toString())
    }

    override suspend fun writeText(context: CallContext, args: ExactClipboard_WriteTextArgs) {
        admit("writeText", context, needsActivation = false)
        if (utf8Length(args.text) > MAX_CLIPBOARD_BYTES) throw tooLarge("clipboard text")
        writeClipboardText(requireManager(), args.text)
    }

    override suspend fun writeHtml(context: CallContext, args: ExactClipboard_WriteHtmlArgs): String {
        admit("writeHtml", context, needsActivation = false)
        val raw = args.html.toByteArray(Charsets.UTF_8)
        if (raw.size > MAX_CLIPBOARD_BYTES) throw tooLarge("clipboard HTML")
        val clean: String
        val plain: String
        try {
            val bytes = ExactClipboardSanitizer.sanitizeHtml(raw)
            clean = String(bytes, Charsets.UTF_8)
            plain = String(ExactClipboardSanitizer.plainText(bytes), Charsets.UTF_8)
        } catch (refusal: IllegalArgumentException) {
            if (refusal.message == "PAYLOAD_TOO_LARGE") throw tooLarge("clipboard HTML")
            throw IllegalArgumentException("SANITIZE_FAILED: ${refusal.message}")
        }
        requireManager().setPrimaryClip(ClipData.newHtmlText("exact-clipboard-html", plain, clean))
        return clean
    }

    override suspend fun writePng(context: CallContext, args: ExactClipboard_WritePngArgs) {
        admit("writePng", context, needsActivation = false)
        if (args.png.size > MAX_CLIPBOARD_BYTES) throw tooLarge("clipboard PNG")
        val publish = publishSpill ?: throw IllegalStateException(
            "UNAVAILABLE: writePng needs publishSpill, the app's file provider for spill files",
        )
        val clean = try {
            ExactClipboardSanitizer.sanitizePng(args.png)
        } catch (refusal: IllegalArgumentException) {
            if (refusal.message == "PAYLOAD_TOO_LARGE") throw tooLarge("clipboard PNG")
            throw IllegalArgumentException("INVALID_PNG: ${refusal.message}")
        }
        val manager = requireManager()
        val file = writeSpill(clean, System.currentTimeMillis() + spillTtlMs)
        try {
            val uri = publish(file)
            synchronized(lock) {
                ensureAlive()
                val clip = ClipData.newUri(this.context.contentResolver, "exact-clipboard-png", uri)
                manager.setPrimaryClip(clip)
            }
        } catch (e: RuntimeException) {
            // The image never reached the clipboard, so its spill is not kept.
            discardSpill(file)
            throw e
        }
    }

    private fun discardSpill(file: File) {
        synchronized(lock) { tempFiles.remove(file) }
        file.delete()
    }

    /** Writes a new spill file only this session names, tracked until its TTL or `destroy()`. */
    private fun writeSpill(bytes: ByteArray, expiresAtMs: Long): File {
        synchronized(lock) {
            ensureAlive()
            spillDir.mkdirs()
            val file = File(spillDir, "${UUID.randomUUID()}.png")
            check(file.createNewFile()) { "SPILL_FAILED: spill file ${file.name} already exists" }
            try {
                FileOutputStream(file).use { out ->
                    out.write(bytes)
                    out.fd.sync()
                }
            } catch (e: java.io.IOException) {
                file.delete()
                throw IllegalStateException("SPILL_FAILED: ${e.message}", e)
            }
            tempFiles[file] = expiresAtMs
            return file
        }
    }

    /** Tracks a session-scoped temporary file for TTL and `destroy()` cleanup. */
    fun trackTempFile(file: File, expiresAtMs: Long) {
        synchronized(lock) {
            ensureAlive()
            tempFiles[file] = expiresAtMs
        }
    }

    fun sweepExpiredTempFiles(nowMs: Long): Int {
        val expired = synchronized(lock) {
            val due = tempFiles.filterValues { it <= nowMs }.keys.toList()
            due.forEach { tempFiles.remove(it) }
            due
        }
        expired.forEach { it.delete() }
        return expired.size
    }

    /** Unlinks every session spill file; later calls refuse. */
    override fun destroy(sessionId: Long) {
        if (this.sessionId != null && sessionId != this.sessionId) {
            return
        }
        val files = synchronized(lock) {
            if (destroyed) return
            destroyed = true
            val all = tempFiles.keys.toList()
            tempFiles.clear()
            all
        }
        files.forEach { it.delete() }
        spillDir.delete()
    }

    override fun close() = destroy(this.sessionId ?: 0L)

    /** The door's order: a destroyed session, user activation, then foreground. */
    private fun admit(operation: String, context: CallContext, needsActivation: Boolean) {
        synchronized(lock) { ensureAlive() }
        require(!needsActivation || context.userActivation) {
            "USER_ACTIVATION_REQUIRED: $operation requires an active user gesture"
        }
        require(context.foreground) {
            "FOREGROUND_REQUIRED: $operation requires foreground session state"
        }
    }

    /** Call only under [lock]. */
    private fun ensureAlive() {
        check(!destroyed) { "SESSION_DESTROYED: $PACKAGE_ID session is destroyed" }
    }

    private fun requireManager(): ClipboardManager =
        clipboardManager ?: throw IllegalStateException("UNAVAILABLE: no ClipboardManager service")

    private fun tooLarge(what: String) =
        IllegalArgumentException("PAYLOAD_TOO_LARGE: $what exceeds the 64 MiB cap")
}
