package exact.android.account

import exact.android.*
import java.io.IOException
import java.net.URI
import java.net.URLEncoder
import java.util.concurrent.TimeUnit
import java.util.concurrent.CompletableFuture
import java.util.concurrent.Executor

private const val api = "https://example.org"
private const val name = "auth.access_token"
private const val EXACT_LOCAL_CALLS = true
private const val SOURCE_PICTURES = false
private const val ROOT_SETTINGS = true
private fun readPicture(id: Long): ((HttpReply, (HttpReply) -> Unit) -> Unit)? = null
private class ExactModuleContext {
    val androidContext get() = this
    val applicationContext get() = this
    var sealed: ByteArray? = null
    var key: java.security.Key? = null
    fun getKey(alias: String, password: Any?) = key
    var cancel = false
    var failErase = false
    var failWrite = false
    val errors = mutableListOf<String>()
    fun deleteEntry(alias: String) {
        if (failErase) throw java.security.KeyStoreException()
        key = null
    }
    fun newKey() = javax.crypto.KeyGenerator.getInstance("AES").generateKey().also { key = it }
    var signedOut = 0
    var refused = ""
    var responseSubject = "reader"
    var access = "demo"
    var beforeRefresh: () -> Unit = {}
    val grants = mutableListOf<String>()
    var now = 100L
    var refresh = ""
    var seconds = 2L
    var subject = "different"
}

// Only the file, Android key provider and JSON codec are doubles. Use real AES-GCM.
private class FileSlot(val app: ExactModuleContext) {
    val baseFile get() = this
    fun exists() = app.sealed != null
    fun delete() {
        if (app.failErase) throw IOException()
        app.sealed = null
    }
    fun readFully() = checkNotNull(app.sealed)
    fun startWrite(): java.io.ByteArrayOutputStream {
        if (app.failWrite) throw IOException()
        return java.io.ByteArrayOutputStream()
    }
    fun finishWrite(output: java.io.ByteArrayOutputStream) { app.sealed = output.toByteArray() }
    fun failWrite(output: java.io.ByteArrayOutputStream) = Unit
}

private class Strings(private val values: List<String>) {
    constructor(text: String) : this(text.split('|'))
    fun getString(index: Int) = values[index]
    override fun toString() = values.joinToString("|")
}

private fun Account.notifySignedOut(handle: Long, now: Long) { provider.signedOut++ }

private class JSONObject(private vararg val fields: Pair<String, Any>) {
    fun opt(key: String) = fields.firstOrNull { it.first == key }?.second
    fun get(key: String) = checkNotNull(opt(key))
    fun has(key: String) = opt(key) != null
    fun getLong(key: String) = get(key) as Long
    fun getString(key: String) = get(key) as String
}

private fun Account.read(url: String, body: String?, bearer: String?): JSONObject {
    if (body != null && body.startsWith("grant_type=refresh_token")) {
        provider.beforeRefresh()
        if (provider.refused.isNotEmpty()) return checked(JSONObject("error" to provider.refused), true)
        provider.grants.add(body.substringAfter("&refresh_token=").substringBefore('&'))
    }
    if (url == "token") return JSONObject("sub" to provider.responseSubject, "access_token" to provider.access,
        "refresh_token" to provider.refresh, "token_type" to "Bearer", "expires_in" to provider.seconds)
    check(url == "profile" && bearer == provider.access)
    return JSONObject("sub" to provider.subject)
}

private class Preloads(rewrite: String) {
    private val cache = ExactPreloadCache { rewrite.byteInputStream() }
    fun rewriteOrigin(url: String) = cache.rewriteOrigin(url)
    fun take(method: String, url: String, headers: List<Pair<String, String>>,
        body: ByteArray): CompletableFuture<HttpReply>? {
        check(headers.none { it.second.startsWith('\u0000') }) { "preload lookup" }
        return cache.take(method, url, headers, body)
    }
}

private class ExactActivity(val localCalls: Account, rewrite: String) : HttpBackend {
    val owner = Executor { it.run() }
    val sessionHandle = 1L
    val preloadCache = Preloads(rewrite)
    val status = CompletableFuture<HttpReply>()
    var respond: ((HttpReply) -> Unit)? = null
    val httpCoordinator = OwnerHttpCoordinator(HttpTransport({ this }, false),
        { error(it) }, { _, reply -> status.complete(reply) }, { _, _, _ -> error("unexpected failure") })
    val dispatched = CompletableFuture<Unit>()
    var reject = false
    val Native get() = this
    val sent = mutableListOf<Pair<String, List<Pair<String, String>>>>()
    val failures = mutableListOf<Int>()
    val keptStore get() = this
    var pendingSettings = true
    var writeSettings: (() -> Unit)? = null
    fun execute(block: () -> Unit): Boolean {
        if (!pendingSettings) return false
        writeSettings = block
        return true
    }
    fun flushSettings() = check(sent.isEmpty()) { "settings first" }
    fun nowMs() = localCalls.provider.now
    fun drainOwner() = Unit
    fun failHttp(handle: Long, id: Long, kind: Int, message: String, at: Long) {
        status.complete(refusedHttpRequest())
        failures.add(kind)
        dispatched.complete(Unit)
    }

    override fun execute(method: String, url: String, headers: List<Pair<String, String>>,
        body: ByteArray, maxBytes: Int, priority: Int, onDone: (HttpReply) -> Unit): HttpCallHandle {
        sent.add(url to headers)
        respond = onDone
        if (reject) onDone(denied)
        dispatched.complete(Unit)
        return object : HttpCallHandle { override fun cancel() = Unit }
    }
}

private val denied = HttpReply(401, listOf("WWW-Authenticate" to "Bearer"), "expired".toByteArray())

suspend fun main() {
    val provider = ExactModuleContext()
    fun window() = Account(provider, "issuer", "", "token", "profile", "", "", "", name, "$api/books") { _, result ->
        result.code.toByteArray()
    }
    var account = window()
    fun request(case: String, allowed: Boolean, url: String = "$api/me",
        rewrite: String = "", value: String = "\u0000$name") {
        val host = ExactActivity(account, rewrite)
        val extra = "Accept" to "application/json"
        val headers = listOf(extra, "Authorization" to value)
        host.dispatchHttp(DecodedHttpRequest(1, "GET", url, headers, byteArrayOf(), 0))
        host.dispatched.get(10, TimeUnit.SECONDS)
        if (allowed) {
            val expected = listOf(extra, "Authorization" to "Bearer demo")
            check(host.sent == listOf(url to expected) && host.failures.isEmpty()) { case }
        } else {
            check(host.sent.isEmpty() && host.failures == listOf(HTTP_FAIL_REFUSED)) { case }
        }
    }
    for (aborted in listOf(false, true)) {
        val host = ExactActivity(account, "")
        host.dispatchHttp(DecodedHttpRequest(1, "POST", "$api/say", emptyList(), byteArrayOf(), 0))
        check(host.sent.isEmpty()) { "settings first" }
        if (aborted) check(host.httpCoordinator.abortOnOwner(1))
        checkNotNull(host.writeSettings)()
        check(host.sent.size == if (aborted) 0 else 1) { "aborted: $aborted" }
    }
    suspend fun signIn() = account.reply(provider, "exactSignIn").decodeToString()
    request("missing token", false)
    check(signIn() == "invalid_userinfo") { "subject mismatch" }
    request("unconfirmed token", false)
    provider.subject = "reader"
    check(signIn() == "signed_in")
    request("literal placeholder", false, value = "Bearer {secret:$name}")
    request("substitution", true)
    request("stale seal", false, value = "Bearer \u0001old\u0001")
    request("wrong name", false, value = "\u0000other")
    request("other origin", false, url = "https://example.org:444/me")
    request("rewritten origin", false, rewrite = "$api\nhttps://other.example")
    provider.now += 1999
    request("before expiry", true)
    provider.now++
    request("expired token", false)
    check(signIn() == "signed_in")
    check(account.reply(provider, "exactSignOut").decodeToString() == "signed_out")
    request("signed out", false)
    check(signIn() == "signed_in")
    request("uppercase scheme", true, url = "HTTPS://EXAMPLE.ORG:443/me")
    val headers = listOf("Authorization" to "\u0000$name")
    fun issue(method: String = "GET", reject: Boolean = true, settings: Boolean = false) = ExactActivity(account, "").also {
        it.pendingSettings = settings
        it.reject = reject
        it.dispatchHttp(DecodedHttpRequest(1, method, "$api/me", headers, byteArrayOf(), 0))
        if (settings) checkNotNull(it.writeSettings)()
    }
    fun rejected(case: String, host: ExactActivity = issue(), attempts: Int = 1) {
        check(host.status.get(10, TimeUnit.SECONDS) === denied && host.sent.size == attempts) { case }
        check(host.httpCoordinator.tracker.pendingCount() == 0)
    }
    rejected("preserve 401")
    provider.key = javax.crypto.spec.SecretKeySpec(ByteArray(12), "AES")
    provider.refresh = "first"
    check(signIn() == "signed_in") { "invalidated key" }
    check(provider.sealed != null && !provider.sealed!!.decodeToString().contains("reader"))
    val other = Account(provider, "issuer", "", "token", "profile", "other", "", "", name, "$api/books") { _, result ->
        result.state.toByteArray()
    }
    check(other.reply(provider, "exactAccount").decodeToString() == "signed-out") { "provider binding" }
    provider.now += 2000
    provider.refresh = "second"
    request("renew expired bearer", true)
    check(provider.grants == listOf("first"))
    account = window()
    account.reply(provider, "exactAccount")
    request("restore rotated grant", true)
    check(provider.grants == listOf("first", "second"))
    val beforeSend = checkNotNull(account.authorization(name, api))
    val lateRead = issue(reject = false)
    lateRead.dispatched.get(10, TimeUnit.SECONDS)
    provider.access = "rotated"
    rejected("retry GET", attempts = 2)
    lateRead.reject = true
    checkNotNull(lateRead.respond)(denied)
    rejected("late 401", lateRead, 2)
    check(lateRead.sent.last().second.single().second == "Bearer rotated") { "late 401" }
    rejected("retry POST", issue("POST"))
    rejected("POST after settings", issue("POST", settings = true))
    check(provider.grants.size == 3) { "late 401" }
    check(beforeSend.value() == "Bearer rotated")
    val renewed = CompletableFuture<Unit>()
    provider.access = "next"
    beforeSend.refresh { renewed.complete(Unit) }
    renewed.get(10, TimeUnit.SECONDS)
    check(beforeSend.value() == "Bearer next") { "sent grant" }
    provider.now += 2000
    val entered = CompletableFuture<Unit>()
    val release = CompletableFuture<Unit>()
    provider.beforeRefresh = {
        entered.complete(Unit)
        release.get(10, TimeUnit.SECONDS)
    }
    fun pending() = issue(reject = false)
    val group = List(3) { pending() }
    entered.get(10, TimeUnit.SECONDS)
    release.complete(Unit)
    for (host in group) {
        host.dispatched.get(10, TimeUnit.SECONDS)
        check(host.sent.size == 1) { "shared renewal" }
    }
    check(provider.grants.size == 5) { "shared renewal" }
    provider.refused = "temporarily_unavailable"
    rejected("transient refusal")
    provider.refused = ""
    provider.subject = "other"
    provider.responseSubject = "other"
    rejected("renewal subject")
    provider.subject = "reader"
    provider.responseSubject = "reader"
    provider.refused = "invalid_grant"
    rejected("invalid grant")
    check(provider.signedOut == 1) { "invalid grant" }
    check(provider.sealed == null && provider.key == null) { "erase grant" }
    account = window()
    account.reply(provider, "exactAccount")
    request("revoked grant", false)
    provider.access = "demo"
    provider.refused = ""
    check(signIn() == "signed_in")
    provider.now += 2000
    val finish = CompletableFuture<Unit>()
    provider.beforeRefresh = { finish.get(10, TimeUnit.SECONDS) }
    val late = pending()
    check(account.reply(provider, "exactSignOut").decodeToString() == "signed_out")
    finish.complete(Unit)
    late.dispatched.get(10, TimeUnit.SECONDS)
    check(late.sent.isEmpty())
    account = window()
    account.reply(provider, "exactAccount")
    request("forget grant", false)
    provider.seconds = Long.MAX_VALUE
    check(signIn() == "signed_in") { "long lifetime" }
    request("long lifetime", true)

    suspend fun failedErasure() {
        check(signIn() == "signed_in")
        provider.failErase = true
        check(account.reply(provider, "exactSignOut").decodeToString() == "signed_out")
        request("cleared memory", false)
        check(provider.sealed?.isEmpty() == true && provider.errors.size == 2)
        account = window()
        account.reply(provider, "exactAccount")
        request("cleared disk", false)
        check(signIn() == "signed_in")
        provider.failWrite = true
        check(account.reply(provider, "exactSignOut").decodeToString() == "signed_out")
        request("failed overwrite", false)
        check(provider.errors.size == 5 && provider.errors.any { "overwrite" in it })
        provider.errors.clear()
        provider.sealed = null
        provider.refresh = ""
        check(signIn() == "signed_in" && provider.errors.isEmpty())
    }

    suspend fun cancelledSignIn() {
        check(signIn() == "signed_in")
        val read = issue(reject = false)
        provider.cancel = true
        check(signIn() == "cancelled")
        read.reject = true
        checkNotNull(read.respond)(denied)
        rejected("cancelled sign-in", read, 2)
    }

    suspend fun expiredReplacement() {
        check(signIn() == "signed_in")
        val read = issue(reject = false)
        provider.refresh = "replacement"
        rejected("rotate", attempts = 2)
        provider.now += 2000
        read.reject = true
        checkNotNull(read.respond)(denied)
        rejected("expired replacement", read, 2)
        check(provider.grants.takeLast(2) == listOf("first", "replacement"))
    }

    suspend fun staleActivity() {
        for (subject in listOf("reader", "", "another")) {
            provider.responseSubject = "reader"
            provider.subject = "reader"
            provider.refresh = "first"
            check(signIn() == "signed_in")
            val otherWindow = window()
            if (subject.isEmpty()) {
                otherWindow.reply(provider, "exactSignOut")
            } else {
                provider.refresh = "second"
                provider.responseSubject = subject
                provider.subject = subject
                check(otherWindow.reply(provider, "exactSignIn").decodeToString() == "signed_in")
            }
            val saved = provider.sealed
            val notifications = provider.signedOut
            provider.refused = "invalid_grant"
            rejected("stale refusal")
            provider.refused = ""
            check(provider.sealed === saved)
            if (subject == "reader") {
                val count = provider.grants.size
                request("adopt grant", true)
                check(provider.grants.size == count + 1)
                check(provider.grants.last() == "second" && provider.signedOut == notifications)
            } else {
                check(provider.signedOut == notifications + 1)
                request("discard stale account", false)
            }
        }
    }

    provider.seconds = 2
    provider.refresh = "first"
    cancelledSignIn()
    provider.cancel = false
    expiredReplacement()
    staleActivity()
    failedErasure()
}

interface ExactOperationEntry {
    interface Bearer {
        fun value(): String?
        fun refresh(done: (signedOut: Boolean) -> Unit)
    }
}
