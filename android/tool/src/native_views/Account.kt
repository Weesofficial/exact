package exact.android.app

import android.app.Activity
import android.content.Intent
import android.net.Uri
import exact.android.ExactModuleContext
import exact.android.ExactOperationEntry
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.URI
import java.net.URL
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import javax.net.ssl.HttpsURLConnection
import kotlin.coroutines.suspendCoroutine
import org.json.JSONObject

/** Only the confirmed subject enters an answer. */
internal class Login(
    val subject: String = "",
    private val bearer: String? = null,
    private val expires: Long = Long.MAX_VALUE,
    val refresh: String? = null,
) {
    fun value(now: Long) = if (bearer == null || now >= expires) null else "Bearer $bearer"

    fun allows(resource: String, destination: String): Boolean {
        fun origin(url: String): Pair<String, Int>? {
            val uri = try { URI(url) } catch (_: java.net.URISyntaxException) { return null }
            if (!uri.scheme.equals("https", true) || uri.rawUserInfo != null) return null
            val host = uri.host ?: return null
            val port = if (uri.port == -1) 443 else uri.port
            if (port !in 1..65535) return null
            return host.lowercase() to port
        }
        val allowed = origin(resource) ?: return false
        return allowed == origin(destination)
    }
}

internal class Account(
    private val issuer: String,
    private val authorization: String,
    private val token: String,
    private val userInfo: String,
    private val client: String,
    private val callback: String,
    private val scope: String,
    private val secret: String,
    private val resource: String,
    private val encode: (String, ResultFields) -> ByteArray,
) {
    internal class ResultFields(val subject: String, val code: String) {
        val state = if (subject.isEmpty()) "signed-out" else "signed-in"
        val error = ""
        val ok = code == "signed_in" || code == "signed_out"
        val retryable = !ok && code != "invalid_userinfo"
        val message = when (code) {
            "cancelled" -> "Sign-in was cancelled or the browser does not support Auth Tab."
            "invalid_userinfo" -> "Check that UserInfo accepts the API token and returns a matching subject."
            "userinfo_unavailable" -> "Check the UserInfo connection and try again."
            "sign_in_failed" -> "Sign-in failed. Check the issuer, callback and token endpoint."
            else -> ""
        }
    }

    private class UserInfoFailure(val code: String) : Exception()

    private class InvalidGrant : Exception()

    private var ticketCounter = 0L
    private var generation = 0L
    private var login = Login()
    private var store: GrantStore? = null
    private var waiting: MutableList<(Boolean) -> Unit>? = null

    @Synchronized fun authorization(name: String, destination: String): ExactOperationEntry.Bearer? {
        if (name != secret) return null
        if (!login.allows(resource, destination)) return null
        // A late 401 can reuse a concurrent refresh, but never a different sign-in.
        val epoch = generation
        return object : ExactOperationEntry.Bearer {
            private var initial = login
            private var attempted = false

            override fun value() = synchronized(this@Account) {
                if (!attempted) initial = login
                if (generation != epoch || (attempted && login === initial)) null
                else login.value(android.os.SystemClock.elapsedRealtime())
            }

            override fun refresh(done: (Boolean) -> Unit): Unit = synchronized(this@Account) {
                attempted = true
                if (generation != epoch) return@synchronized done(false)
                if (login !== initial) {
                    if (login.value(android.os.SystemClock.elapsedRealtime()) != null) return@synchronized done(false)
                    initial = login
                }
                if (initial.refresh == null) return@synchronized done(false)
                val pending = waiting
                if (pending != null) {
                    pending.add(done)
                } else {
                    val callbacks = mutableListOf(done)
                    waiting = callbacks
                    Thread { renew(initial, callbacks) }.start()
                }
            }
        }
    }

    private fun renew(initial: Login, callbacks: List<(Boolean) -> Unit>) {
        val next = try {
            val form = linkedMapOf("grant_type" to "refresh_token", "client_id" to client,
                "refresh_token" to checkNotNull(initial.refresh))
            exchange(tokenForm(form), initial)
        } catch (_: InvalidGrant) {
            Login()
        } catch (_: Exception) {
            null
        }
        val signedOut = synchronized(this) {
            if (waiting !== callbacks) return@synchronized false
            waiting = null
            if (next == null) return@synchronized false
            val disk = store
            login = try {
                if (disk == null) next else disk.replace(initial, next) ?: return@synchronized false
            } catch (_: Exception) {
                if (next.subject.isNotEmpty()) return@synchronized false
                android.util.Log.e("Exact", "Could not erase the saved account")
                next
            }
            if (login.subject.isEmpty()) {
                generation++
                ticketCounter++
            }
            login.subject.isEmpty()
        }
        callbacks.forEachIndexed { index, done -> done(signedOut && index == 0) }
    }

    suspend fun reply(context: ExactModuleContext, operation: String): ByteArray {
        synchronized(this) {
            if (resource.isNotEmpty() && store == null) {
                val disk = GrantStore(checkNotNull(context.androidContext),
                    listOf(issuer, authorization, token, userInfo, client, callback, scope, secret, resource))
                login = disk.load()
                store = disk
            }
        }
        if (operation == "exactAccount") return synchronized(this) {
            encode(operation, ResultFields(login.subject, ""))
        }
        val ticket = synchronized(this) { ++ticketCounter }
        if (operation == "exactSignOut") return finish(operation, ticket, Login(), "signed_out")
        require(operation == "exactSignIn")
        return try {
            val identity = signIn(context)
            if (identity == null) finish(operation, ticket, null, "cancelled")
            else finish(operation, ticket, identity, "signed_in")
        } catch (e: UserInfoFailure) {
            finish(operation, ticket, null, e.code)
        } catch (_: Exception) {
            finish(operation, ticket, null, "sign_in_failed")
        }
    }

    @Synchronized private fun finish(operation: String, ticket: Long, identity: Login?, code: String): ByteArray {
        if (ticket != ticketCounter) return encode(operation, ResultFields("", "cancelled"))
        if (identity != null) {
            if (identity.subject.isNotEmpty()) store?.save(identity)
            waiting = null
            generation++
            login = identity
            if (identity.subject.isEmpty()) store?.save(identity)
        }
        return encode(operation, ResultFields(login.subject, code))
    }

    private fun tokenForm(form: MutableMap<String, String>): String {
        Uri.parse(authorization).getQueryParameter("resource")?.let { form["resource"] = it }
        return form.entries.joinToString("&") { it.key + "=" + URLEncoder.encode(it.value, "UTF-8") }
    }

    private fun base64(bytes: ByteArray) = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)

    private suspend fun signIn(context: ExactModuleContext): Login? {
        val random = SecureRandom()
        val state = base64(ByteArray(32).also(random::nextBytes))
        val verifier = base64(ByteArray(32).also(random::nextBytes))
        val challenge = base64(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()))
        val url = Uri.parse(authorization).buildUpon()
            .appendQueryParameter("client_id", client)
            .appendQueryParameter("redirect_uri", callback)
            .appendQueryParameter("response_type", "code")
            .appendQueryParameter("scope", scope)
            .appendQueryParameter("state", state)
            .appendQueryParameter("code_challenge_method", "S256")
            .appendQueryParameter("code_challenge", challenge)
            .build()
        // AuthTabIntent returns the redirect to this invocation through the activity result.
        val intent = Intent(Intent.ACTION_VIEW, url)
            .addCategory(Intent.CATEGORY_BROWSABLE)
            .putExtras(android.os.Bundle().apply {
                putBinder("android.support.customtabs.extra.SESSION", null)
            })
            .putExtra("androidx.browser.auth.extra.LAUNCH_AUTH_TAB", true)
            .putExtra("androidx.browser.auth.extra.REDIRECT_SCHEME", Uri.parse(callback).scheme)
        val result = context.present(intent)
        if (result.resultCode != Activity.RESULT_OK) return null
        val uri = requireNotNull(result.data?.data)
        require(uri.fragment == null && uri.toString().substringBefore('?') == callback)
        require(uri.getQueryParameters("state") == listOf(state) && !uri.queryParameterNames.contains("error"))
        val issuers = uri.getQueryParameters("iss")
        require(issuers.isEmpty() || issuers == listOf(issuer))
        val code = uri.getQueryParameters("code").single()
        require(code.isNotBlank())
        val form = linkedMapOf("grant_type" to "authorization_code", "code" to code,
            "client_id" to client, "redirect_uri" to callback, "code_verifier" to verifier)
        val body = tokenForm(form)
        return suspendCoroutine { continuation ->
            Thread {
                continuation.resumeWith(runCatching { exchange(body) })
            }.start()
        }
    }

    private fun exchange(body: String, previous: Login? = null): Login {
        val start = android.os.SystemClock.elapsedRealtime()
        val response = read(token, body, null)
        val bearer = response.get("access_token") as String
        require(bearer.matches(Regex("[A-Za-z0-9._~+/-]+=*")))
        require(response.getString("token_type").equals("Bearer", true))
        val expires = if (response.has("expires_in")) {
            val seconds = response.getLong("expires_in")
            require(seconds > 0)
            if (seconds > (Long.MAX_VALUE - start) / 1000) Long.MAX_VALUE else start + seconds * 1000
        } else Long.MAX_VALUE
        return try {
            val subject = identity(response, read(userInfo, null, bearer))
            require(previous == null || previous.subject == subject)
            val refresh = (response.opt("refresh_token") as? String)?.takeIf { it.isNotBlank() }
            if (resource.isEmpty()) Login(subject) else Login(subject, bearer, expires, refresh ?: previous?.refresh)
        } catch (_: IOException) {
            throw UserInfoFailure("userinfo_unavailable")
        } catch (_: Exception) {
            throw UserInfoFailure("invalid_userinfo")
        }
    }

    private fun identity(response: JSONObject, profile: JSONObject): String {
        val sub = profile.get("sub") as String
        require(sub.isNotBlank())
        for (key in listOf("access_token", "refresh_token", "id_token")) {
            val secret = response.opt(key) as? String
            require(secret.isNullOrEmpty() || !sub.contains(secret))
        }
        for (record in listOf(response, profile)) {
            for (key in listOf("issuer", "iss")) require(!record.has(key) || record.get(key) == issuer)
            for (key in listOf("subject", "sub")) require(!record.has(key) || record.get(key) == sub)
        }
        return sub
    }

    private fun checked(response: JSONObject, refused: Boolean): JSONObject {
        if (refused && response.opt("error") == "invalid_grant") throw InvalidGrant()
        require(!refused)
        return response
    }

    private fun read(url: String, body: String?, bearer: String?): JSONObject {
        val http = URL(url).openConnection() as HttpsURLConnection
        try {
            http.connectTimeout = 15000
            http.readTimeout = 15000
            http.instanceFollowRedirects = false
            http.useCaches = false
            http.setRequestProperty("Accept", "application/json")
            if (bearer != null) http.setRequestProperty("Authorization", "Bearer " + bearer)
            if (body != null) {
                http.doOutput = true
                http.setRequestProperty("Content-Type", "application/x-www-form-urlencoded")
                http.outputStream.use { it.write(body.toByteArray()) }
            }
            val status = http.responseCode
            if (status == 429 || status in 500..599) throw IOException()
            val refused = body != null && status in listOf(400, 401)
            require(status == 200 || refused)
            val bytes = ByteArrayOutputStream()
            (if (refused) checkNotNull(http.errorStream) else http.inputStream).use { input ->
                val chunk = ByteArray(4096)
                while (true) {
                    val n = input.read(chunk)
                    if (n < 0) break
                    require(bytes.size() + n <= 32768)
                    bytes.write(chunk, 0, n)
                }
            }
            val response = JSONObject(bytes.toByteArray().decodeToString(throwOnInvalidSequence = true))
            return checked(response, refused)
        } finally {
            http.disconnect()
        }
    }
}

/** A replacement activity can use the grant, but only for the same provider and API. */
private class GrantStore(context: android.content.Context, config: List<String>) {
    private val app = context.applicationContext
    private val file = android.util.AtomicFile(java.io.File(app.noBackupFilesDir, "exact.account"))
    private val aad = org.json.JSONArray(config).toString().toByteArray()
    private val alias = "exact.account"

    private fun keys() = java.security.KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    fun load(): Login = synchronized(app) {
        try {
            if (!file.baseFile.exists()) return Login()
            val bytes = file.readFully()
            if (bytes.isEmpty()) return Login()
            val cipher = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(javax.crypto.Cipher.DECRYPT_MODE, keys().getKey(alias, null),
                javax.crypto.spec.GCMParameterSpec(128, bytes, 0, 12))
            cipher.updateAAD(aad)
            val data = org.json.JSONArray(String(cipher.doFinal(bytes, 12, bytes.size - 12), Charsets.UTF_8))
            Login(data.getString(0), refresh = data.getString(1))
        } catch (_: Exception) {
            Login()
        }
    }

    fun replace(previous: Login, next: Login): Login? = synchronized(app) {
        val kept = load()
        if (kept.subject != previous.subject || kept.refresh != previous.refresh) {
            if (next.subject.isNotEmpty()) return null
            return if (kept.subject == previous.subject) kept else Login()
        }
        save(next)
        next
    }

    private fun newKey(): java.security.Key =
        javax.crypto.KeyGenerator.getInstance("AES", "AndroidKeyStore").run {
            init(android.security.keystore.KeyGenParameterSpec.Builder(alias,
                android.security.keystore.KeyProperties.PURPOSE_ENCRYPT or
                    android.security.keystore.KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes("GCM").setEncryptionPaddings("NoPadding").setKeySize(256).build())
            generateKey()
        }

    private fun encrypt(key: java.security.Key) =
        javax.crypto.Cipher.getInstance("AES/GCM/NoPadding").apply {
            init(javax.crypto.Cipher.ENCRYPT_MODE, key)
        }

    private fun write(bytes: ByteArray) {
        val output = file.startWrite()
        try {
            output.write(bytes)
            file.finishWrite(output)
        } catch (e: Exception) {
            file.failWrite(output)
            throw e
        }
    }

    private fun erase() {
        try {
            if (!file.baseFile.exists()) return
            file.delete()
            check(!file.baseFile.exists())
        } catch (_: Exception) {
            android.util.Log.e("Exact", "Could not delete the saved account")
            try {
                write(byteArrayOf())
                check(file.readFully().isEmpty())
            } catch (_: Exception) {
                android.util.Log.e("Exact", "Could not overwrite the saved account")
            }
        }
        try {
            keys().deleteEntry(alias)
        } catch (_: Exception) {
            android.util.Log.e("Exact", "Could not delete the account key")
        }
    }

    fun save(login: Login) = synchronized(app) {
        if (login.refresh == null) {
            erase()
        } else {
            val cipher = try {
                keys().getKey(alias, null)?.let(::encrypt)
            } catch (_: java.security.InvalidKeyException) {
                null
            } catch (_: java.security.UnrecoverableKeyException) {
                null
            } ?: encrypt(newKey())
            cipher.updateAAD(aad)
            val bytes = org.json.JSONArray(listOf(login.subject, login.refresh)).toString().toByteArray()
            write(cipher.iv + cipher.doFinal(bytes))
        }
    }
}
