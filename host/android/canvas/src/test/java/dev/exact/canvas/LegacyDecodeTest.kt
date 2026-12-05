package dev.exact.canvas

import android.graphics.Bitmap
import android.graphics.ColorSpace
import android.os.ParcelFileDescriptor
import java.io.File
import java.nio.ByteBuffer
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements
import org.robolectric.shadows.ShadowParcelFileDescriptor

@Implements(ParcelFileDescriptor::class)
class ShadowFromFd : ShadowParcelFileDescriptor() {
    companion object {
        var backedBy: Map<Int, File> = emptyMap()
        var dupCount = 0
        var lastDup: ParcelFileDescriptor? = null

        @JvmStatic @Implementation
        fun fromFd(fd: Int): ParcelFileDescriptor {
            val file = backedBy[fd] ?: throw java.io.IOException("bad fd $fd")
            dupCount += 1
            return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).also {
                lastDup = it
            }
        }
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29], manifest = Config.NONE, shadows = [ShadowFromFd::class])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LegacyDecodeTest {
    private val colorFixtures = File("../../../host/apple/tests/ExactKitTests/ColorFixtures")
    private val motionAssets = File("../../../apps/motion-gallery/assets")

    // Display P3, EXIF orientation 6 (stored 256×64, upright 64×256): 8 horizontal bands
    // top-to-bottom after 90° CW rotation (red, green, blue, warm gray, white, mid gray, P3 cyan, black).
    private val p3Orient6Jpeg: ByteArray by lazy {
        File(colorFixtures, "p3-orient6.jpg").readBytes()
    }
    // 16-bit Display P3 PNG (1024×16): ImageDecoder produces RGBA_F16 unless converted to ARGB_8888.
    private val p3DeepPng: ByteArray by lazy {
        File(colorFixtures, "p3-16bit-ramp.png").readBytes()
    }
    private val spinGif: ByteArray by lazy {
        File(motionAssets, "spin.gif").readBytes()
    }

    private fun directBuffer(bytes: ByteArray): ByteBuffer =
        ByteBuffer.allocateDirect(bytes.size).apply {
            put(bytes)
            flip()
        }

    // Components in the bitmap's own color space (no sRGB conversion).
    private fun ownRgb(bitmap: Bitmap, x: Int, y: Int): Triple<Int, Int, Int> {
        val c = bitmap.getColor(x, y)
        return Triple(
            kotlin.math.round(c.red() * 255f).toInt(),
            kotlin.math.round(c.green() * 255f).toInt(),
            kotlin.math.round(c.blue() * 255f).toInt(),
        )
    }

    private fun assertRgbNear(rgb: Triple<Int, Int, Int>, r: Int, g: Int, b: Int, tol: Int = 10, label: String) {
        val (ar, ag, ab) = rgb
        assertTrue(
            "$label: expected ~($r,$g,$b) ±$tol, got ($ar,$ag,$ab)",
            kotlin.math.abs(ar - r) <= tol &&
                kotlin.math.abs(ag - g) <= tol &&
                kotlin.math.abs(ab - b) <= tol,
        )
    }

    @Test fun headerProbeReadsOrientedSizeAndAnimationAndThrowsOnInvalidInputs() {
        val oriented = IntArray(3)
        assertNull(Legacy.decode(directBuffer(p3Orient6Jpeg), -1, 0, 0, 0, 0, 0, 0, false, oriented))
        assertArrayEquals(intArrayOf(64, 256, 0), oriented)

        val animated = IntArray(3)
        assertNull(Legacy.decode(directBuffer(spinGif), -1, 0, 0, 0, 0, 0, 0, false, animated))
        assertTrue(animated[0] > 0 && animated[1] > 0)
        assertEquals(1, animated[2])

        val emptyOut = IntArray(3)
        assertThrows(Exception::class.java) {
            Legacy.decode(directBuffer(ByteArray(0)), -1, 0, 0, 0, 0, 0, 0, false, emptyOut)
        }
        val truncatedHeic = byteArrayOf(
            0, 0, 0, 16,
            'f'.code.toByte(), 't'.code.toByte(), 'y'.code.toByte(), 'p'.code.toByte(),
            'h'.code.toByte(), 'e'.code.toByte(), 'i'.code.toByte(), 'c'.code.toByte(),
            0, 0, 0, 0,
        )
        assertThrows(Exception::class.java) {
            Legacy.decode(directBuffer(truncatedHeic), -1, 0, 0, 0, 0, 0, 0, false, IntArray(3))
        }
        assertNull(Legacy.decode(null, -1, 0, 0, 0, 0, 0, 0, false, IntArray(3)))
    }

    @Test fun headerProbeReadsFileDescriptorWithoutClosingCallerFd() {
        val jpegFile = File(colorFixtures, "p3-orient6.jpg")
        ShadowFromFd.dupCount = 0
        ShadowFromFd.lastDup = null
        ShadowFromFd.backedBy = mapOf(42 to jpegFile)
        try {
            val oriented = IntArray(3)
            assertNull(Legacy.decode(null, 42, 0, 0, 0, 0, 0, 0, false, oriented))
            assertArrayEquals(intArrayOf(64, 256, 0), oriented)
            assertEquals(1, ShadowFromFd.dupCount)
            // The duplicated descriptor owned by AssetFileDescriptor must be closed after header probe.
            assertFalse("duplicated fd must be closed after header probe", ShadowFromFd.lastDup!!.fileDescriptor.valid())
        } finally {
            ShadowFromFd.backedBy = emptyMap()
        }
    }

    @Test fun decodeConvertsToSrgbWhenRequestedAndPreservesOrientationCropAndArgb8888() {
        // When `srgb = true` (HEIF/AVIF path), Display P3 converts into sRGB before JNI copies
        // raw bytes into the reader's sRGB bitmap: P3 cyan (51, 153, 204) maps to sRGB ~(0, 156, 209).
        val srgbFull = Legacy.decode(directBuffer(p3Orient6Jpeg), -1, 64, 256, 0, 0, 64, 256, true, null)!!
        try {
            assertEquals(64, srgbFull.width)
            assertEquals(256, srgbFull.height)
            assertEquals(Bitmap.Config.ARGB_8888, srgbFull.config)
            assertEquals(ColorSpace.get(ColorSpace.Named.SRGB), srgbFull.colorSpace)
            assertRgbNear(ownRgb(srgbFull, 32, 16), 255, 0, 0, label = "sRGB top red")
            val cyan = ownRgb(srgbFull, 32, 208)
            assertTrue("P3 cyan must convert to sRGB (R near 0, not relabeled ~51): $cyan", cyan.first <= 10)
            assertRgbNear(cyan, 0, 156, 209, label = "P3 cyan converted to sRGB")
            assertRgbNear(ownRgb(srgbFull, 32, 240), 0, 0, 0, label = "sRGB bottom black")
        } finally {
            srgbFull.recycle()
        }

        val srgbCrop = Legacy.decode(directBuffer(p3Orient6Jpeg), -1, 32, 128, 0, 96, 32, 32, true, null)!!
        try {
            assertEquals(32, srgbCrop.width)
            assertEquals(32, srgbCrop.height)
            assertEquals(Bitmap.Config.ARGB_8888, srgbCrop.config)
            assertEquals(ColorSpace.get(ColorSpace.Named.SRGB), srgbCrop.colorSpace)
            assertRgbNear(ownRgb(srgbCrop, 16, 8), 0, 156, 209, label = "cropped sRGB cyan")
            assertRgbNear(ownRgb(srgbCrop, 16, 24), 0, 0, 0, label = "cropped sRGB black")
        } finally {
            srgbCrop.recycle()
        }

        // When `srgb = false` (existing JPEG/GIF/WebP path), behavior matches `origin/main`.
        val rawP3 = Legacy.decode(directBuffer(p3Orient6Jpeg), -1, 64, 256, 0, 0, 64, 256, false, null)!!
        try {
            assertEquals(64, rawP3.width)
            assertEquals(256, rawP3.height)
            assertEquals(Bitmap.Config.ARGB_8888, rawP3.config)
            assertEquals(ColorSpace.get(ColorSpace.Named.DISPLAY_P3), rawP3.colorSpace)
            assertRgbNear(ownRgb(rawP3, 32, 208), 51, 153, 204, label = "unconverted P3 cyan")
        } finally {
            rawP3.recycle()
        }

        val deep = Legacy.decode(directBuffer(p3DeepPng), -1, 256, 16, 0, 0, 256, 16, true, null)!!
        try {
            assertEquals(256, deep.width)
            assertEquals(16, deep.height)
            assertEquals(Bitmap.Config.ARGB_8888, deep.config)
            assertEquals(ColorSpace.get(ColorSpace.Named.SRGB), deep.colorSpace)
        } finally {
            deep.recycle()
        }
    }

    @Test fun jniSignatureMatchesLegacyRs() {
        val decode = Legacy::class.java.getDeclaredMethod(
            "decode",
            ByteBuffer::class.java,
            Int::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
            Int::class.javaPrimitiveType,
            Boolean::class.javaPrimitiveType,
            IntArray::class.java,
        )
        assertEquals(Bitmap::class.java, decode.returnType)
    }
}
