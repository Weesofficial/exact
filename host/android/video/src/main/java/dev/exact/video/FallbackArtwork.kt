package dev.exact.video

import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import androidx.annotation.OptIn
import androidx.media3.common.ForwardingSimpleBasePlayer
import androidx.media3.common.Player
import androidx.media3.common.MediaMetadata
import androidx.media3.common.util.BitmapLoader
import androidx.media3.common.util.UnstableApi
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.MoreExecutors
import java.util.concurrent.CancellationException

/** Apply the bundled cover after ExoPlayer merges the item's and the stream's metadata. */
@OptIn(UnstableApi::class)
class FallbackArtwork(private val player: CoverPlayer, private val images: BitmapLoader, private val bundled: BitmapLoader) : BitmapLoader by images {
    override fun loadBitmapFromMetadata(metadata: MediaMetadata): ListenableFuture<Bitmap> {
        val fallback = player.cover
        // The per-player loader keeps the authored URI warm. A bundled read must not evict it.
        if (metadata.artworkData == null && metadata.artworkUri == fallback) return bundled.loadBitmap(fallback)
        val primary = images.loadBitmapFromMetadata(metadata) ?: return bundled.loadBitmap(fallback)
        return Futures.catchingAsync(primary, Exception::class.java, { error ->
            if (error is CancellationException) Futures.immediateCancelledFuture()
            else {
                player.failedArtwork(metadata)
                bundled.loadBitmap(fallback)
            }
        }, MoreExecutors.directExecutor())
    }
}

/** Expose the effective cover to controllers while leaving stream metadata free to arrive later. */
@OptIn(UnstableApi::class)
class CoverPlayer(player: Player, cover: Uri) : ForwardingSimpleBasePlayer(player) {
    private val main = Handler(player.applicationLooper)
    private var failed: MediaMetadata? = null

    fun failedArtwork(metadata: MediaMetadata) {
        main.post {
            if (sameArtwork(player.mediaMetadata, metadata)) {
                failed = metadata
                invalidateState()
            }
        }
    }

    private fun sameArtwork(a: MediaMetadata, b: MediaMetadata) =
        a.artworkUri == b.artworkUri && a.artworkData.contentEquals(b.artworkData)

    var cover = cover
        set(value) {
            if (value == field) return
            field = value
            invalidateState()
        }

    override fun getState(): State {
        val state = super.getState()
        val metadata = state.currentMetadata
        if (state.timeline.isEmpty) return state
        if (failed?.let { sameArtwork(metadata, it) } != true) {
            failed = null
            if (metadata.artworkData != null || metadata.artworkUri != null) return state
        }
        // CacheBitmapLoader keys on either the URI or the bytes. Drop failed bytes when publishing the fallback.
        val effective = metadata.buildUpon().setArtworkData(null, null).setArtworkUri(cover).build()
        return state.buildUpon().setPlaylist(state.timeline, state.currentTracks, effective).build()
    }
}
