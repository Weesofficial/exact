package exact.android

import exact.android.images.SOURCE_PICTURES
import exact.android.images.readPicture

internal fun ExactActivity.dispatchBearer(
    r: DecodedHttpRequest,
    url: String,
    scheduleOnOwner: (() -> Unit) -> Unit,
): Boolean {
    fun refuse(): Boolean {
        Native.failHttp(sessionHandle, r.id, HTTP_FAIL_REFUSED,
            "Sign in and check the API origin in auth.resource", nowMs())
        scheduleOnOwner { drainOwner() }
        return true
    }
    // A marker left after the session checked its seal belongs to an earlier login.
    if (r.headers.any { '\u0001' in it.second || "{secret:" in it.second }) return refuse()
    if (r.headers.none { it.second.startsWith('\u0000') }) return false
    fun send(headers: List<Pair<String, String>>, receive: ((HttpReply, (HttpReply) -> Unit) -> Unit)?) {
        sendHttp(r, url, scheduleOnOwner, headers, receive, true)
    }
    val (key, value) = r.headers.singleOrNull { it.second.startsWith('\u0000') } ?: return refuse()
    if (!key.equals("Authorization", true)) return refuse()
    val grant = localCalls?.authorization(value.substring(1), url) ?: return refuse()
    fun headers(bearer: String) = r.headers.map {
        if (it.second == value) key to bearer else it
    }
    val mayRetry = r.method.equals("GET", true) || r.method.equals("HEAD", true)
    val tracker = httpCoordinator.tracker
    fun renew(rejected: HttpReply?) {
        tracker.noteInitialHttp()
        tracker.register(r.id)
        grant.refresh { signedOut ->
            scheduleOnOwner {
                if (signedOut) localCalls?.notifySignedOut(sessionHandle, nowMs())
                val next = grant.value()
                if (next == null && rejected != null) {
                    if (httpCoordinator.deliverOnOwner(r.id, rejected) || signedOut) drainOwner()
                } else if (tracker.complete(r.id)) {
                    if (next == null) refuse() else send(headers(next), null)
                } else if (signedOut) {
                    drainOwner()
                }
            }
        }
    }
    val bearer = grant.value()
    if (bearer == null) {
        renew(null)
    } else if (mayRetry) {
        val read = if (SOURCE_PICTURES && r.picture) readPicture(r.id) else null
        send(headers(bearer)) { reply, give ->
            fun deliver(answer: HttpReply) {
                if (answer.status == 401) scheduleOnOwner {
                    if (tracker.complete(r.id)) renew(answer)
                } else give(answer)
            }
            if (read == null) deliver(reply) else read(reply, ::deliver)
        }
    } else {
        send(headers(bearer), null)
    }
    return true
}
