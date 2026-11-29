package dev.exact.video

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import androidx.annotation.OptIn
import androidx.media3.common.MediaMetadata
import androidx.media3.common.util.BitmapLoader
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSourceBitmapLoader
import androidx.media3.datasource.DataSourceInputStream
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import com.google.common.util.concurrent.Futures
import com.google.common.util.concurrent.ListenableFuture
import com.google.common.util.concurrent.MoreExecutors
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.InterruptedIOException
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.Executors

private const val MAX_ARTWORK_BYTES = 4 * 1024 * 1024
private val reads = MoreExecutors.listeningDecorator(Executors.newFixedThreadPool(2))
private val disconnects = Executors.newCachedThreadPool()

internal fun readArtwork(stream: InputStream, limit: Int = MAX_ARTWORK_BYTES): ByteArray {
    val bytes = ByteArrayOutputStream()
    val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
    while (true) {
        if (Thread.currentThread().isInterrupted) throw InterruptedIOException()
        val count = stream.read(buffer, 0, minOf(buffer.size, limit - bytes.size() + 1))
        if (count < 0) return bytes.toByteArray()
        if (bytes.size() + count > limit) throw IOException("Artwork exceeds $limit bytes")
        bytes.write(buffer, 0, count)
    }
}

@OptIn(UnstableApi::class)
class PlaybackArtwork(private val context: Context) : BitmapLoader {
    private val decoder = DataSourceBitmapLoader.Builder(context).setMaximumOutputDimension(512).build()
    private var authored: Pair<Uri, ListenableFuture<Bitmap>>? = null

    override fun supportsMimeType(mimeType: String) = decoder.supportsMimeType(mimeType)
    override fun decodeBitmap(data: ByteArray) = decoder.decodeBitmap(data)

    override fun loadBitmap(uri: Uri): ListenableFuture<Bitmap> {
        val bytes = when (uri.scheme?.lowercase()) {
            "http", "https" -> {
                val connection = try {
                    URL(uri.toString()).openConnection() as HttpURLConnection
                } catch (error: IOException) {
                    return Futures.immediateFailedFuture(error)
                }
                connection.connectTimeout = 8000
                connection.readTimeout = 8000
                val task = reads.submit<ByteArray> {
                    try {
                        connection.inputStream.use { readArtwork(it) }
                    } finally {
                        connection.disconnect()
                    }
                }
                task.addListener({ if (task.isCancelled) connection.disconnect() }, disconnects)
                task
            }
            else -> reads.submit<ByteArray> {
                DataSourceInputStream(DefaultDataSource.Factory(context).createDataSource(), DataSpec(uri)).use { readArtwork(it) }
            }
        }
        return Futures.transformAsync(bytes, { decoder.decodeBitmap(it!!) }, MoreExecutors.directExecutor())
            .also { authored = uri to it }
    }

    override fun loadBitmapFromMetadata(metadata: MediaMetadata): ListenableFuture<Bitmap>? {
        metadata.artworkData?.let { return decodeBitmap(it) }
        val uri = metadata.artworkUri ?: return null
        return authored?.takeIf { it.first == uri }?.second ?: loadBitmap(uri)
    }
}
