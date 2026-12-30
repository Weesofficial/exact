package android.media.session

class MediaSession {
    val sessionToken = Unit
    var released = false
    fun release() { released = true }
}
