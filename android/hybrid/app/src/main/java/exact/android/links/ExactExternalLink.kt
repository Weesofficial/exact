package exact.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri

internal object HrefNative {
    @JvmStatic
    external fun pressOrExternalHref(
        handle: Long,
        revision: Long,
        node: Int,
        generation: Int,
        nowMs: Long,
        mouse: String,
    ): String?
}

/**
 * Stateless opt-in external URL launcher compiled into Android APKs declaring external `href`
 * bindings (`--has-hrefs == 1`, `P9`, `P12`).
 *
 * Keeps zero host shadow map of `Table::Href` rows: every press atomically syncs auth-fence and
 * validates live session state on the Rust owner via [HrefNative.pressOrExternalHref], re-checks
 * `ExactApp.auth_epoch` on the UI thread before launching, normalizes the URI scheme for Android
 * `IntentFilter` matching, and logs only a sanitized ASCII scheme (never path, query, or PII).
 */
internal class ExactExternalLink {
    fun dispatchPress(
        activity: ExactActivity,
        appHandle: Long,
        handle: Long,
        rev: Long,
        nodeId: Int,
        gen: Int,
        nowMs: Long,
        mouse: String = "",
    ) {
        val epochBefore = readAuthEpoch(appHandle)
        val extUrl = HrefNative.pressOrExternalHref(handle, rev, nodeId, gen, nowMs, mouse)
        if (extUrl != null) {
            activity.postOwnerResult {
                if (activity.isDestroyed || activity.isFinishing) return@postOwnerResult
                if (epochBefore >= 0L && readAuthEpoch(appHandle) != epochBefore) return@postOwnerResult
                openExternalUrl(activity, extUrl)
            }
        }
    }

    fun openExternalUrl(activity: Activity, url: String): Boolean {
        val uri = try {
            Uri.parse(url)
        } catch (_: Throwable) {
            reportRefusal("href is not a URL; include its scheme")
            return false
        }
        val rawScheme = uri.scheme?.lowercase()
        if (rawScheme == null) {
            reportRefusal("href is not a URL; include its scheme")
            return false
        }
        val safeScheme = sanitizeSchemeForLog(rawScheme)
        if (rawScheme !in ALLOWED_EXTERNAL_SCHEMES) {
            reportRefusal("external href refused (unsupported scheme=$safeScheme); use an https, http, mailto, tel, or sms URL")
            return false
        }
        if (rawScheme == "http" || rawScheme == "https") {
            if (uri.isOpaque || uri.host.isNullOrBlank()) {
                reportRefusal("external href refused (malformed hierarchical scheme=$safeScheme); include a valid host")
                return false
            }
        } else if (uri.schemeSpecificPart.isNullOrBlank()) {
            reportRefusal("external href refused (empty destination for scheme=$safeScheme); include a valid target")
            return false
        }
        return try {
            val intent = Intent(Intent.ACTION_VIEW, uri.normalizeScheme()).apply {
                addCategory(Intent.CATEGORY_BROWSABLE)
            }
            activity.startActivity(intent)
            true
        } catch (_: ActivityNotFoundException) {
            reportRefusal("external href was refused (no handler for scheme=$safeScheme); use a URL the system can open")
            false
        } catch (_: Throwable) {
            reportRefusal("external href was refused (scheme=$safeScheme); use a URL the system can open")
            false
        }
    }

    private fun readAuthEpoch(appHandle: Long): Long {
        if (appHandle == 0L) return -1L
        return try {
            Native.appAuthEpoch(appHandle)
        } catch (_: UnsatisfiedLinkError) {
            -1L
        }
    }

    private fun sanitizeSchemeForLog(raw: String): String {
        val clean = raw.filter {
            (it in 'a'..'z') || (it in '0'..'9') || it == '+' || it == '-' || it == '.'
        }.take(16)
        return clean.ifEmpty { "invalid" }
    }

    private fun reportRefusal(message: String) {
        android.util.Log.e("Exact", "refusal: $message")
    }

    private companion object {
        val ALLOWED_EXTERNAL_SCHEMES = setOf("http", "https", "mailto", "tel", "sms")
    }
}
