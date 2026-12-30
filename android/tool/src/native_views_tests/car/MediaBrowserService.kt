package android.service.media

import android.app.Service
import android.content.Intent
import android.media.browse.MediaBrowser.MediaItem
import android.os.Bundle

abstract class MediaBrowserService : Service() {
    val packageName = "com.example.charge"
    val mainLooper = Unit
    var tokens = 0
    fun setSessionToken(token: Unit) { tokens++ }
    open fun onBind(intent: Intent) = Unit
    open fun onDestroy() {}
    abstract fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: Bundle?): BrowserRoot?
    abstract fun onLoadChildren(parentId: String, result: Result<MutableList<MediaItem>>)
    class BrowserRoot(val id: String, extras: Bundle?)
    class Result<T> {
        var value: T? = null
        fun sendResult(items: T) { value = items }
    }
}
