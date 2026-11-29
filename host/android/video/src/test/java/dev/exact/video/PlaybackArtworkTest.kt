package dev.exact.video

import android.graphics.Bitmap
import android.content.Context
import android.net.Uri
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assert.assertThrows
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.File
import java.util.concurrent.ExecutionException
import java.net.InetAddress
import java.net.ServerSocket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit.SECONDS

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [31], manifest = Config.NONE)
class PlaybackArtworkTest {
    @Test fun enforcesTheLimitWithUnknownLengthIncludingTheExactBoundary() {
        val bytes = ByteArray(24) { it.toByte() }
        assertArrayEquals(bytes, readArtwork(bytes.inputStream(), 24))
        val input = ByteArrayInputStream(bytes)
        assertThrows(IOException::class.java) { readArtwork(input, 12) }
        assertEquals(11, input.available())
    }

    @Test fun returningToAnUnreadableUriStartsANewLoad() {
        val context = RuntimeEnvironment.getApplication() as Context
        val cover = File.createTempFile("cover", ".png", context.cacheDir)
        assertTrue(cover.delete())
        val uri = Uri.fromFile(cover)
        val images = PlaybackArtwork(context)
        try {
            assertThrows(ExecutionException::class.java) { images.loadBitmap(uri).get(4, SECONDS) }
            assertEquals(null, images.loadBitmapFromMetadata(androidx.media3.common.MediaMetadata.EMPTY))
            cover.outputStream().use { output ->
                Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888).compress(Bitmap.CompressFormat.PNG, 100, output)
            }
            assertTrue(images.loadBitmap(uri).get(4, SECONDS).width > 0)
        } finally { cover.delete() }
    }

    @Test fun cancellationClosesTheHttpReadBeforeItsTimeout() {
        val server = ServerSocket(0, 1, InetAddress.getLoopbackAddress())
        val started = CountDownLatch(1)
        val worker = Executors.newSingleThreadExecutor()
        try {
            val closed = worker.submit<Boolean> {
                server.accept().use { socket ->
                    socket.soTimeout = 4000
                    val input = socket.getInputStream().bufferedReader()
                    while (!input.readLine().isNullOrEmpty()) {}
                    socket.getOutputStream().apply {
                        write("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\na".toByteArray())
                        flush()
                    }
                    started.countDown()
                    input.read() == -1
                }
            }
            val context = RuntimeEnvironment.getApplication() as Context
            val future = PlaybackArtwork(context).loadBitmap(Uri.parse("http://127.0.0.1:${server.localPort}/image"))
            assertTrue(started.await(4, SECONDS))
            assertTrue(future.cancel(true))
            assertTrue(closed.get(4, SECONDS))
        } finally {
            server.close()
            worker.shutdownNow()
        }
    }
}
