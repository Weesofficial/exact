package dev.exact.car

import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.os.Binder
import android.os.IBinder
import android.os.Parcel
import android.util.Log
import androidx.car.app.CarAppService
import androidx.car.app.validation.HostValidator

/**
 * The base of the class that `host.android.carAppService` in app.json names. Any app can bind the
 * exported service, so this class checks the caller of each transaction before the library or the
 * app sees it. The app builds its screens in `onCreateSession`.
 */
abstract class PoiCarAppService : CarAppService() {
    private val debuggable
        get() = applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE != 0

    final override fun createHostValidator(): HostValidator =
        if (debuggable) {
            HostValidator.ALLOW_ALL_HOSTS_VALIDATOR
        } else {
            val builder = HostValidator.Builder(this)
            forEachCarSigner { host, signer -> builder.addAllowedHost(host, signer) }
            builder.build()
        }

    // Android shares one binding across intents that match by filter, ignoring extras.
    // The library can share one session across several different bindings.
    private val bindings = mutableMapOf<Intent.FilterComparison, IBinder>()

    final override fun onBind(intent: Intent): IBinder =
        if (debuggable) super.onBind(intent) else Gate(intent)

    private fun bindHost(intent: Intent): IBinder = synchronized(bindings) {
        bindings.getOrPut(Intent.FilterComparison(intent)) { super.onBind(intent) }
    }

    final override fun onUnbind(intent: Intent): Boolean = synchronized(bindings) {
        if (debuggable || bindings.remove(Intent.FilterComparison(intent)) != null) {
            super.onUnbind(intent)
        } else {
            false
        }
    }

    /** Another app can start an exported service too, and no car host does. */
    final override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        stopSelf(startId)
        return START_NOT_STICKY
    }

    /** Runs for every caller. Set the app's state up in `onCreateSession`. */
    final override fun onCreate() = super.onCreate()

    /** Android knows the caller only during a transaction, and gives one Binder to several callers. */
    private inner class Gate(private val intent: Intent) : Binder() {
        override fun onTransact(code: Int, data: Parcel, reply: Parcel?, flags: Int): Boolean {
            val uid = getCallingUid()
            if (packageManager.getPackagesForUid(uid).orEmpty().any(::isCarHost)) {
                return bindHost(intent).transact(code, data, reply, flags)
            }
            Log.w("ExactCar", "Refused UID $uid, which is not a car host.")
            if (flags and FLAG_ONEWAY == 0) {
                reply?.writeException(SecurityException("UID $uid is not a car host."))
            }
            return true
        }
    }

    private fun isCarHost(name: String): Boolean {
        // Only a car's system defines this permission. On a phone, any app could define it.
        return packageManager.signedCarHost(name) || packageManager.hasSystemFeature(PackageManager.FEATURE_AUTOMOTIVE) &&
            packageManager.checkPermission(HostValidator.TEMPLATE_RENDERER_PERMISSION, name) ==
            PackageManager.PERMISSION_GRANTED
    }
}
