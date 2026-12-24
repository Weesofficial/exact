package exact.android

import android.app.Application
import android.content.BroadcastReceiver
import android.content.Intent
import android.content.IntentFilter
import java.util.Locale
import java.util.SimpleTimeZone
import java.util.TimeZone

/**
 * JVM test suite for `ExactWallClock` time zone offset conversion, broadcast extra resolution,
 * and BCP 47 locale normalization (`LLP 1027.000.000`).
 */
object WallClockTest {
    // 2026-01-15T12:00:00Z (northern winter / standard time)
    private const val WINTER_EPOCH_MS = 1_768_478_400_000L
    // 2026-07-15T12:00:00Z (northern summer / daylight saving time)
    private const val SUMMER_EPOCH_MS = 1_784_116_800_000L

    @JvmStatic
    fun main(args: Array<String>) {
        check(EXACT_WALL_CLOCK) { "full build must compile with EXACT_WALL_CLOCK=true" }
        testTimeZoneOffsets()
        testOffsetWake()
        testResolveTimeZoneExtra()
        testLocaleNormalization()
        testFullSampleSnapshot()
        testMissingClockBridge()
        println("WallClockTest passed")
    }

    // This JVM runs the selected Kotlin host without loading the Android library.
    private fun testMissingClockBridge() {
        fun requireMissing(method: String, call: () -> Unit) {
            val failure = runCatching(call).exceptionOrNull()
            check(failure is UnsatisfiedLinkError && "WallClockNative.$method" in failure.message.orEmpty()) {
                "Missing WallClockNative.$method must stop the call, got $failure"
            }
        }
        val window = WindowSample(390f, 844f, 16f, 0f, 0f, 0f, 0f, 0f)
        val waker = object : AuthFenceWaker {
            override fun onAuthFenceWake(): Unit = error("no session was opened")
        }
        requireMissing("create") {
            createWithWallClock(
                byteArrayOf(), 1L, 1L, true, false, "", null, null, null,
                window, true, TextMeasurer(1f), waker, null,
            )
        }
        requireMissing("refresh") {
            ExactWallClock.sample(epochMs = WINTER_EPOCH_MS).refresh(1L, 10L)
        }
    }

    private fun testTimeZoneOffsets() {
        val singapore = TimeZone.getTimeZone("Asia/Singapore")
        requireHybridEquals(480.0, ExactWallClock.offsetMinutes(singapore, WINTER_EPOCH_MS), "Asia/Singapore offset")

        val stJohns = TimeZone.getTimeZone("America/St_Johns")
        requireHybridEquals(-210.0, ExactWallClock.offsetMinutes(stJohns, WINTER_EPOCH_MS), "America/St_Johns winter offset")
        requireHybridEquals(-150.0, ExactWallClock.offsetMinutes(stJohns, SUMMER_EPOCH_MS), "America/St_Johns summer DST offset")

        val kathmandu = TimeZone.getTimeZone("Asia/Kathmandu")
        requireHybridEquals(345.0, ExactWallClock.offsetMinutes(kathmandu, WINTER_EPOCH_MS), "Asia/Kathmandu +5:45 offset")

        val utc = TimeZone.getTimeZone("UTC")
        val utcOffset = ExactWallClock.offsetMinutes(utc, WINTER_EPOCH_MS)
        requireHybridEquals(0.0, utcOffset, "UTC offset")
        requireHybridEquals(0L, java.lang.Double.doubleToRawLongBits(utcOffset), "UTC offset must be +0.0")
    }

    /** Android's stub constructors throw, so the test allocates this without one. */
    private class ReceiverContext : Application() {
        lateinit var receiver: BroadcastReceiver

        override fun registerReceiver(receiver: BroadcastReceiver?, filter: IntentFilter?): Intent? {
            this.receiver = receiver!!
            return null
        }

        override fun unregisterReceiver(receiver: BroadcastReceiver?) = Unit
    }

    private fun testOffsetWake() {
        val original = TimeZone.getDefault()
        val newYork = TimeZone.getTimeZone("America/New_York")
        val owner = OwnerGate("clock")
        var refreshes = 0
        val unsafe = sun.misc.Unsafe::class.java.getDeclaredField("theUnsafe").apply { isAccessible = true }
        val context = (unsafe.get(null) as sun.misc.Unsafe)
            .allocateInstance(ReceiverContext::class.java) as ReceiverContext
        // The refresh reads the elapsed time, then fails on the native library this JVM lacks.
        val handler = Thread.getDefaultUncaughtExceptionHandler()
        val unexpected = java.util.concurrent.ConcurrentLinkedQueue<Throwable>()
        Thread.setDefaultUncaughtExceptionHandler { _, error ->
            if (error !is UnsatisfiedLinkError) unexpected.add(error)
        }
        val clock = ExactWallClock(context, owner, { 1L }, { refreshes++; 0L }, {})
        // Kotlin compiles against Android's Handler. The field is on the one this JVM loads.
        @Suppress("UNCHECKED_CAST")
        val delayed = android.os.Handler::class.java.getField("delayed").get(null)
            as MutableList<Map.Entry<Runnable, Long>>
        fun takeWake(): Runnable {
            val (wake, delay) = delayed.single()
            val at = System.currentTimeMillis() + delay
            // Time passes between arming and this read, so look back ten minutes.
            check(ExactWallClock.offsetMinutes(newYork, at) != ExactWallClock.offsetMinutes(newYork, at - 600_000)) {
                "No offset change at $at"
            }
            check(delay < 300 * 86_400_000L) { "Skipped a change before $at" }
            delayed.clear()
            return wake
        }
        try {
            TimeZone.setDefault(newYork)
            clock.register()
            val wake = takeWake()
            wake.run()
            owner.submitSync {}
            requireHybridEquals(1, refreshes, "refreshes after one wake")
            check(OffsetWake.offsetSample().epochMs.isNaN()) { "A wake must not move the launch time" }
            takeWake()
            context.receiver.onReceive(null, null)
            context.receiver.onReceive(null, null)
            takeWake()
            clock.onPause()
            clock.onResume()
            takeWake()
            for (zone in listOf(TimeZone.getTimeZone("Asia/Singapore"), SimpleTimeZone(7_200_000, "Office Time"))) {
                clock.onConfigurationChanged()
                check(delayed.size == 1) { "A configuration change must arm the wake" }
                TimeZone.setDefault(zone)
                clock.onConfigurationChanged()
                check(delayed.isEmpty()) { "${zone.id} has no change to wake for" }
                TimeZone.setDefault(newYork)
            }
            clock.onConfigurationChanged()
            check(delayed.size == 1)
            clock.onDestroy()
            check(delayed.isEmpty()) { "A destroyed activity must not wake" }
            owner.submitSync {}
            check(unexpected.isEmpty()) { unexpected }
        } finally {
            TimeZone.setDefault(original)
            owner.close {}
            Thread.setDefaultUncaughtExceptionHandler(handler)
        }
    }

    private fun testResolveTimeZoneExtra() {
        val fallback = TimeZone.getTimeZone("Asia/Singapore")
        requireHybridEquals(
            "America/St_Johns",
            ExactWallClock.resolveTimeZone("America/St_Johns", fallback).id,
            "valid broadcast extra overrides fallback",
        )
        requireHybridEquals(
            "Asia/Singapore",
            ExactWallClock.resolveTimeZone(null, fallback).id,
            "null extra uses fallback",
        )
        requireHybridEquals(
            "Asia/Singapore",
            ExactWallClock.resolveTimeZone("   ", fallback).id,
            "blank extra uses fallback",
        )
        requireHybridEquals(
            "Asia/Singapore",
            ExactWallClock.resolveTimeZone("Bogus/Zone", fallback).id,
            "unknown zone extra falls back instead of returning GMT",
        )
        requireHybridEquals(
            "UTC",
            ExactWallClock.resolveTimeZone("UTC", fallback).id,
            "explicit UTC extra is accepted",
        )
    }

    private fun testLocaleNormalization() {
        requireHybridEquals("en-JP,de-DE,ja-JP", preferredLanguages("en-JP"), "display and ordered languages")
        requireHybridEquals("en-SG", ExactWallClock.normalizeLanguageTag(Locale.forLanguageTag("en-SG")), "en-SG tag")
        requireHybridEquals("en-US", ExactWallClock.normalizeLanguageTag(Locale.forLanguageTag("en-US")), "en-US tag")
        requireHybridEquals("zh-Hans-CN", ExactWallClock.normalizeLanguageTag(Locale.forLanguageTag("zh-Hans-CN")), "zh-Hans-CN tag")
        requireHybridEquals("", ExactWallClock.normalizeLanguageTag(Locale.ROOT), "Locale.ROOT (und) becomes empty")
    }

    private fun testFullSampleSnapshot() {
        val sg = ExactWallClock.sample(
            epochMs = WINTER_EPOCH_MS,
            timeZone = TimeZone.getTimeZone("Asia/Singapore"),
            displayLocale = Locale.forLanguageTag("en-SG"),
            formatLocale = Locale.forLanguageTag("en-SG"),
        )
        requireHybridEquals(WINTER_EPOCH_MS.toDouble(), sg.epochMs, "Singapore epochMs")
        requireHybridEquals(480.0, sg.utcOffsetMinutes, "Singapore utcOffsetMinutes")
        requireHybridEquals("Asia/Singapore", sg.timeZone, "Singapore timeZone")
        requireHybridEquals("en-SG", sg.locale, "Singapore locale")
        requireHybridEquals("en-SG", sg.formatLocale, "Singapore formatLocale")

        val split = ExactWallClock.sample(
            epochMs = WINTER_EPOCH_MS,
            timeZone = TimeZone.getTimeZone("America/St_Johns"),
            displayLocale = Locale.forLanguageTag("en-CA"),
            formatLocale = Locale.forLanguageTag("fr-CA"),
        )
        requireHybridEquals(-210.0, split.utcOffsetMinutes, "St_Johns utcOffsetMinutes")
        requireHybridEquals("America/St_Johns", split.timeZone, "St_Johns timeZone")
        requireHybridEquals("en-CA", split.locale, "St_Johns display locale")
        requireHybridEquals("fr-CA", split.formatLocale, "St_Johns format locale")
    }
}
