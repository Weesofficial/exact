package dev.exact.media

import android.content.Intent
import android.content.pm.PackageManager
import android.media.browse.MediaBrowser.MediaItem
import android.media.session.MediaSession
import android.os.Bundle
import android.os.Handler
import android.os.Process
import android.service.media.MediaBrowserService
import dev.exact.car.signedCarHost

abstract class CatalogService : MediaBrowserService() {
    companion object {
        const val ROOT = "root"
    }

    protected abstract fun createSession(): MediaSession
    protected abstract fun children(parentId: String): List<MediaItem>

    private var session: MediaSession? = null

    final override fun onCreate() = super.onCreate()
    final override fun onBind(intent: Intent) = super.onBind(intent)
    final override fun onUnbind(intent: Intent) = super.onUnbind(intent)

    final override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        stopSelf(startId)
        return START_NOT_STICKY
    }

    final override fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: Bundle?): BrowserRoot? {
        val pm = packageManager
        if (clientPackageName !in pm.getPackagesForUid(clientUid).orEmpty()) return null
        val trusted = when (clientUid) {
            Process.myUid() -> clientPackageName == packageName
            Process.SYSTEM_UID -> pm.checkSignatures("android", clientPackageName) == PackageManager.SIGNATURE_MATCH
            else -> pm.signedCarHost(clientPackageName)
        }
        if (!trusted) return null
        // Publishing inside onGetRoot makes Android signal the first connection twice.
        if (session == null) {
            session = createSession()
            Handler(mainLooper).post { session?.let { setSessionToken(it.sessionToken) } }
        }
        return BrowserRoot(ROOT, null)
    }

    final override fun onLoadChildren(parentId: String, result: Result<MutableList<MediaItem>>) {
        result.sendResult(children(parentId).toMutableList())
    }

    final override fun onDestroy() {
        session?.release()
        session = null
        super.onDestroy()
    }
}
