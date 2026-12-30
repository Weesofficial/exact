package android.content.pm

class ApplicationInfo {
    @JvmField var flags = 0

    companion object {
        const val FLAG_DEBUGGABLE = 2
    }
}

/** The installed apps: each UID with its package, and the signer and permissions of each package. */
object PackageManager {
    const val SIGNATURE_MATCH = 0
    fun checkSignatures(a: String, b: String) =
        if (signers[a] != null && signers[a] == signers[b]) SIGNATURE_MATCH else -1

    const val FEATURE_AUTOMOTIVE = "android.hardware.type.automotive"
    const val CERT_INPUT_SHA256 = 1
    const val PERMISSION_GRANTED = 0
    val packages = mutableMapOf<Int, String>()
    val signers = mutableMapOf<String, String>()
    val permissions = mutableSetOf<Pair<String, String>>()
    var automotive = false

    fun getPackagesForUid(uid: Int): Array<String>? = packages[uid]?.let { arrayOf(it) }
    fun hasSystemFeature(name: String) = automotive && name == FEATURE_AUTOMOTIVE
    fun checkPermission(permission: String, name: String) = if (permission to name in permissions) 0 else -1
    fun hasSigningCertificate(name: String, certificate: ByteArray, type: Int) =
        type == CERT_INPUT_SHA256 && certificate.joinToString("") { "%02x".format(it) } == signers[name]
}
