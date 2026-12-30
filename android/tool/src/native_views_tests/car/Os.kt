package android.os

object Process {
    const val SYSTEM_UID = 1000
    @JvmStatic fun myUid() = 10001
}

class Parcel {
    var refusal: Exception? = null
    fun writeException(e: Exception) { refusal = e }
}

interface IBinder {
    fun transact(code: Int, data: Parcel, reply: Parcel?, flags: Int): Boolean

    companion object {
        const val FLAG_ONEWAY = 1
    }
}

open class Binder : IBinder {
    protected open fun onTransact(code: Int, data: Parcel, reply: Parcel?, flags: Int) = false
    override fun transact(code: Int, data: Parcel, reply: Parcel?, flags: Int) = onTransact(code, data, reply, flags)

    companion object {
        var caller = 0
        const val FLAG_ONEWAY = 1
        @JvmStatic fun getCallingUid() = caller
    }
}

class Bundle
class Handler(looper: Unit) {
    fun post(action: () -> Unit) = action()
}
