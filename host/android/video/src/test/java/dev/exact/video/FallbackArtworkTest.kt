package dev.exact.video

import android.graphics.Bitmap
import android.net.Uri
import androidx.media3.common.MediaItem
import androidx.media3.common.Player
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.common.MediaMetadata
import androidx.media3.common.util.BitmapLoader
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RuntimeEnvironment
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.IOException

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE)
class FallbackArtworkTest {
    @Test fun replacingTheGenerationUpdatesTheSessionsCoverForAnUnchangedStream() {
        val player = ExoPlayer.Builder(RuntimeEnvironment.getApplication()).build()
        try {
            player.setMediaItem(MediaItem.fromUri("https://example.com/station"))
            val first = Uri.parse("file:///first/cover.png")
            val next = Uri.parse("file:///next/cover.png")
            val sessionPlayer = CoverPlayer(player, first)
            assertEquals(first, sessionPlayer.mediaMetadata.artworkUri)
            var published: Uri? = null
            sessionPlayer.addListener(object : Player.Listener {
                override fun onMediaMetadataChanged(metadata: MediaMetadata) { published = metadata.artworkUri }
            })
            sessionPlayer.cover = next
            assertEquals(next, published)
            assertEquals(null, player.currentMediaItem!!.mediaMetadata.artworkUri)
        } finally { player.release() }
    }

    @Test fun corruptEmbeddedArtPublishesTheNewGenerationEvenWithTheSameBytes() {
        val player = ExoPlayer.Builder(RuntimeEnvironment.getApplication()).build()
        try {
            val metadata = MediaMetadata.Builder().setArtworkData(byteArrayOf(0), MediaMetadata.PICTURE_TYPE_FRONT_COVER).build()
            player.setMediaItem(MediaItem.Builder().setUri("https://example.com/live").setMediaMetadata(metadata).build())
            val owner = CoverPlayer(player, Uri.parse("file:///one/cover.png"))
            val images = object : BitmapLoader {
                override fun supportsMimeType(mimeType: String) = true
                override fun decodeBitmap(data: ByteArray) = Futures.immediateFailedFuture<Bitmap>(IOException())
                override fun loadBitmap(uri: Uri) = Futures.immediateFuture(Bitmap.createBitmap(
                    if (uri.path!!.startsWith("/one/")) 2 else 4, 1, Bitmap.Config.ARGB_8888))
            }
            val loader = androidx.media3.session.CacheBitmapLoader(FallbackArtwork(owner, images, images))
            assertEquals(2, loader.loadBitmapFromMetadata(owner.mediaMetadata)!!.get().width)
            org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper()).idle()
            owner.cover = Uri.parse("file:///two/cover.png")
            assertEquals(null, owner.mediaMetadata.artworkData)
            assertEquals(4, loader.loadBitmapFromMetadata(owner.mediaMetadata)!!.get().width)
        } finally { player.release() }
    }

    @Test fun embeddedCoverWinsAndMissingOrBrokenArtUsesTheActiveGeneration() {
        val photo = Bitmap.createBitmap(2, 1, Bitmap.Config.ARGB_8888)
        val bundled = Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888)
        val trackReads = mutableListOf<Uri>()
        val bundledReads = mutableListOf<Uri>()
        val images = object : BitmapLoader {
            override fun supportsMimeType(mimeType: String) = true
            override fun decodeBitmap(data: ByteArray) = Futures.immediateFuture(photo)
            override fun loadBitmap(uri: Uri): ListenableFuture<Bitmap> {
                trackReads += uri
                return Futures.immediateFailedFuture(IOException())
            }
        }
        val covers = object : BitmapLoader by images {
            override fun loadBitmap(uri: Uri): ListenableFuture<Bitmap> {
                bundledReads += uri
                return Futures.immediateFuture(bundled)
            }
        }
        val player = ExoPlayer.Builder(RuntimeEnvironment.getApplication()).build()
        try {
            val owner = CoverPlayer(player, Uri.parse("file:///one/cover.png"))
            val loader = FallbackArtwork(owner, images, covers)
            val embedded = MediaMetadata.Builder().setArtworkData(byteArrayOf(1), MediaMetadata.PICTURE_TYPE_FRONT_COVER).build()
            assertSame(photo, loader.loadBitmapFromMetadata(embedded).get())
            assertEquals(emptyList<Uri>(), bundledReads)
            assertSame(bundled, loader.loadBitmapFromMetadata(MediaMetadata.EMPTY).get())
            val publishedFallback = MediaMetadata.Builder().setArtworkUri(owner.cover).build()
            assertSame(bundled, loader.loadBitmapFromMetadata(publishedFallback).get())
            owner.cover = Uri.parse("file:///two/cover.png")
            val broken = MediaMetadata.Builder().setArtworkUri(Uri.parse("file:///broken")).build()
            assertSame(bundled, loader.loadBitmapFromMetadata(broken).get())
            assertEquals(listOf("/broken"), trackReads.map { it.path })
            assertEquals(listOf("/one/cover.png", "/one/cover.png", "/two/cover.png"), bundledReads.map { it.path })
        } finally { player.release() }
    }
}
