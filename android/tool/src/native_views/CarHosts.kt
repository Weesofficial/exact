package dev.exact.car

import android.content.pm.PackageManager

internal fun forEachCarSigner(add: (String, String) -> Unit) {
    for ((host, signers) in HOSTS) for (signer in signers) add(host, signer)
}

internal fun PackageManager.signedCarHost(name: String): Boolean =
    HOSTS[name].orEmpty().any {
        val digest = it.chunked(2) { byte -> byte.toString().toInt(16).toByte() }.toByteArray()
        hasSigningCertificate(name, digest, PackageManager.CERT_INPUT_SHA256)
    }

/**
 * Signer SHA-256 digests for Android Auto and the automotive templates host from
 * `hosts_allowlist_sample` in androidx.car.app:app 1.8.0. The resource itself could be overlaid by
 * another library.
 */
private val HOSTS = mapOf(
    "com.google.android.projection.gearhead" to listOf(
        "fdb00c43dbde8b51cb312aa81d3b5fa17713adb94b28f598d77f8eb89daceedf",
        "70811a3eacfd2e83e18da9bfede52df16ce91f2e69a44d21f18ab66991130771",
        "1975b2f17177bc89a5dff31f9e64a6cae281a53dc1d1d59b1d147fe1c82afa00",
    ),
    "com.google.android.apps.automotive.templates.host" to listOf(
        "c241ffbc8e287c4e9a4ad19632ba1b1351ad361d5177b7d7b29859bd2b7fc631",
        "dd66deaf312d8daec7adbe85a218ecc8c64f3b152f9b5998d5b29300c2623f61",
        "50e603d333c6049a37bd751375d08f3bd0abebd33facd30bd17b64b89658b421",
    ),
)
