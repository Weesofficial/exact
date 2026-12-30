//! Session-owned workers for declared HTTP reads (LLP 1231.000 D7).
pub(crate) use crate::http_agent::{agent, allow};
#[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
use crate::Http;
use crate::HttpAnswer;
use exact_core_engine::Capability;
use exact_engine_api::{FailureKind, Reply, Work};
use std::sync::{mpsc, Arc, Mutex};

#[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
pub(crate) mod pictures;
#[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
pub use pictures::SourcePictures;

struct Read {
    url: String,
    request: Request,
    limit: Option<u32>,
    answer: Answer,
}

enum Request {
    Get {
        accept: String,
        headers: Vec<(String, String)>,
    },
    #[cfg(any(feature = "sends", feature = "web-writes", feature = "loopback-post"))]
    Post {
        body: Vec<u8>,
        client: Option<String>,
    },
}

enum Answer {
    Data(HttpAnswer),
    #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
    Picture(Box<dyn FnOnce(Option<Vec<u8>>) + Send>),
}

#[derive(Clone)]
pub struct Reads {
    queue: mpsc::SyncSender<Read>,
    #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
    pictures: Arc<SourcePictures>,
}

type Response = ureq::http::Response<ureq::Body>;

impl Reads {
    #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
    pub fn open() -> Result<Self, String> {
        Self::workers(&agent(), 4, 16, response)
    }

    /// Fetch a still for `answer`, which runs on the worker. False means the URL is refused
    /// or the queue is full.
    #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
    pub fn picture(&self, url: String, answer: Box<dyn FnOnce(Option<Vec<u8>>) + Send>) -> bool {
        exact_linux_api::read_url(&url)
            && self
                .queue
                .try_send(Read {
                    url,
                    request: Request::Get {
                        accept: "image/png, image/jpeg, image/webp".into(),
                        headers: Vec::new(),
                    },
                    limit: None,
                    answer: Answer::Picture(answer),
                })
                .is_ok()
    }

    fn workers(
        agent: &ureq::Agent,
        count: usize,
        queued: usize,
        decode: fn(Response) -> Result<Reply, ureq::Error>,
    ) -> Result<Self, String> {
        let (tx, rx) = mpsc::sync_channel::<Read>(queued);
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..count {
            let agent = agent.clone();
            let rx = rx.clone();
            std::thread::Builder::new()
                .name("exact-read".into())
                .spawn(move || loop {
                    // Release the receiver before waiting on the network.
                    let next = rx.lock().unwrap().recv();
                    let Ok(job) = next else { break };
                    let request = || match &job.request {
                        Request::Get { accept, headers } => {
                            let mut get = allow(agent.get(&job.url), job.limit);
                            for (name, value) in headers {
                                get = get.header(name, value);
                            }
                            get.header("Accept", accept).call()
                        }
                        #[cfg(any(
                            feature = "sends",
                            feature = "web-writes",
                            feature = "loopback-post"
                        ))]
                        Request::Post { body, client } => submit(
                            allow(agent.post(&job.url), job.limit),
                            body,
                            client.as_deref(),
                        ),
                    };
                    let read = || request().and_then(decode).unwrap_or_else(failure);
                    match job.answer {
                        Answer::Data(data) if !data.closed() => data.give(read()),
                        Answer::Data(_) => (),
                        #[cfg(any(
                            feature = "web-reads",
                            all(target_os = "linux", feature = "reads")
                        ))]
                        Answer::Picture(done) => done(request().and_then(picture).ok()),
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        Ok(Self {
            queue: tx,
            #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
            pictures: Arc::new(SourcePictures::new(agent.clone())),
        })
    }
}

#[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
impl Http for Reads {
    #[cfg(all(target_os = "linux", feature = "reads"))]
    fn image(&self, url: String, answer: Box<dyn FnOnce(Option<Vec<u8>>) + Send>) -> bool {
        self.picture(url, answer)
    }

    fn pictures(&self) -> Option<&Arc<SourcePictures>> {
        Some(&self.pictures)
    }

    fn submit(&mut self, work: &Work<Capability>, answer: HttpAnswer) {
        if work.capability.picture.is_some() {
            return self.pictures.submit(work, answer);
        }
        let mut client = false;
        let mut accepted = None;
        let mut headers = Vec::with_capacity(work.headers.len().saturating_sub(1));
        let headers_valid = work.headers.iter().all(|(name, value)| {
            if name.eq_ignore_ascii_case("accept") {
                return accepted.replace(value).is_none();
            }
            if name.eq_ignore_ascii_case(exact_linux_api::LOOPBACK_CLIENT_HEADER) {
                if client || !exact_linux_api::loopback_client(&work.url, value) {
                    return false;
                }
                client = true;
            }
            headers.push((name.clone(), value.clone()));
            true
        });
        let Some(accept) = accepted.filter(|_| {
            headers_valid
                && work.method == "GET"
                && work.body.is_empty()
                && exact_linux_api::read_url(&work.url)
        }) else {
            return answer.give(refused("request outside the declared read provider"));
        };
        let job = Read {
            url: work.url.clone(),
            request: Request::Get {
                accept: accept.clone(),
                headers,
            },
            limit: answer.limit,
            answer: Answer::Data(answer),
        };
        self.queue(job);
    }
}

/// A session whose plan declares no reads keeps no workers.
#[cfg(feature = "web-reads")]
impl Http for Option<Reads> {
    fn pictures(&self) -> Option<&Arc<SourcePictures>> {
        self.as_ref()?.pictures()
    }

    fn submit(&mut self, work: &Work<Capability>, answer: HttpAnswer) {
        match self {
            Some(reads) => reads.submit(work, answer),
            None => answer.give(refused("this session has no read provider")),
        }
    }
}

/// An embedding chooses the carrier when it opens the window.
#[cfg(feature = "web-writes")]
impl Http for Option<Box<dyn Http>> {
    fn pictures(&self) -> Option<&Arc<SourcePictures>> {
        self.as_ref()?.pictures()
    }

    fn submit(&mut self, work: &Work<Capability>, answer: HttpAnswer) {
        match self {
            Some(http) => http.submit(work, answer),
            None => answer.give(refused("this session has no HTTP provider")),
        }
    }

    fn dispatch<'a>(
        &mut self,
        owner: &dyn Fn(&Capability) -> Option<exact_core_engine::HttpOwner<'a>>,
    ) {
        if let Some(http) = self {
            http.dispatch(owner);
        }
    }

    fn finished(&mut self, capability: &Capability) {
        if let Some(http) = self {
            http.finished(capability);
        }
    }
}

impl Reads {
    #[cfg(any(feature = "sends", feature = "web-writes", feature = "loopback-post"))]
    pub(crate) fn post_json(
        &self,
        url: String,
        body: Vec<u8>,
        client: Option<String>,
        answer: HttpAnswer,
    ) {
        self.queue(Read {
            url,
            request: Request::Post { body, client },
            limit: answer.limit,
            answer: Answer::Data(answer),
        });
    }

    fn queue(&self, job: Read) {
        if let Err(e) = self.queue.try_send(job) {
            let job = match e {
                mpsc::TrySendError::Full(job) | mpsc::TrySendError::Disconnected(job) => job,
            };
            match job.answer {
                Answer::Data(data) => data.give(refused("HTTP read queue unavailable")),
                #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
                Answer::Picture(_) => (),
            }
        }
    }
}

/// One declared JSON exchange per press. Only the owning window can use it.
#[cfg(feature = "loopback")]
pub struct Loopback {
    #[cfg(feature = "post-attention")]
    pub(crate) attention: Option<PostAttention>,
    #[cfg(feature = "loopback-stream")]
    pub(crate) stream: Option<crate::ndjson::Streams>,
    plan: Arc<exact_plan::Plan>,
    active: Option<(exact_engine_api::Ticket, bool)>,
    reads: Reads,
    agent: ureq::Agent,
}

#[cfg(feature = "post-attention")]
pub(crate) struct PostAttention {
    pub gate: &'static str,
    pub success: &'static str,
    pub ticket: Option<u64>,
    pub ready: bool,
}

#[cfg(feature = "loopback")]
impl Drop for Loopback {
    fn drop(&mut self) {
        // An on-wire submission can finish within the process (LLP 1172.000 E12).
        if !matches!(self.active, Some((_, true))) {
            self.agent.clone().shutdown();
        }
    }
}

#[cfg(feature = "loopback")]
impl Loopback {
    pub fn origin(url: &str) -> Result<&str, String> {
        let (port, path) = url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.split_once('/'))
            .ok_or("use http://127.0.0.1 with an explicit port and path")?;
        if !port
            .parse::<u16>()
            .is_ok_and(|n| n != 0 && n.to_string() == port)
            || !path.split('/').all(|s| {
                !s.is_empty()
                    && s.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            })
        {
            return Err("use a numeric port and fixed path segments".into());
        }
        Ok(&url[..url.len() - path.len() - 1])
    }

    pub(super) fn open(plan: &Arc<exact_plan::Plan>) -> Result<Self, String> {
        for row in plan.fetches.iter() {
            Self::origin(plan.str(row.url))?;
            plan.sources
                .get(row.source.0 as usize)
                .ok_or("missing loopback source")?;
        }
        let agent = agent();
        Ok(Self {
            #[cfg(feature = "loopback-stream")]
            stream: None,
            plan: plan.clone(),
            #[cfg(feature = "post-attention")]
            attention: None,
            active: None,
            reads: Reads::workers(&agent, 1, 1, single_json)?,
            agent,
        })
    }

    pub(super) fn finished(&mut self, cap: &Capability) {
        if self.active.is_some_and(|(id, _)| id == cap.ticket()) {
            self.active = None;
        }
    }

    #[cfg(feature = "post-attention")]
    pub(crate) fn submitted(
        &mut self,
        work: &Work<Capability>,
        enabled: impl FnOnce(&str) -> bool,
    ) {
        if let Some(a) = &mut self.attention {
            let ticket = work.capability.ticket();
            if self.active.is_some_and(|(id, _)| id == ticket) {
                a.ready = false;
                a.ticket = (work.method == "POST" && enabled(a.gate)).then_some(ticket);
            }
        }
    }

    pub(super) fn submit(
        &mut self,
        work: &Work<Capability>,
        answer: HttpAnswer,
        owner: Option<exact_core_engine::HttpOwner<'_>>,
    ) {
        let Some(exact_core_engine::HttpOwner::Mutation(name)) = owner else {
            return answer.give(refused("use a fresh press for this request"));
        };
        if self.active.is_some()
            || !self.plan.fetch_named(name).is_some_and(|row| {
                self.plan.str(row.method) == work.method && self.plan.str(row.url) == work.url
            })
        {
            return answer.give(refused("expected one declared loopback request"));
        }
        let accept =
            |(k, v): &(String, String)| k.eq_ignore_ascii_case("accept") && v == "application/json";
        let id = work.capability.ticket();
        #[cfg(feature = "loopback-post")]
        if work.method == "POST"
            && !work.cacheable
            && (1..=65536).contains(&work.body.len())
            && matches!(work.headers.as_slice(), [a, (k,v)] if accept(a) && k.eq_ignore_ascii_case("content-type") && v == "application/json")
        {
            #[cfg(feature = "loopback-stream")]
            if let Some(stream) = &mut self.stream {
                match stream.selected(work) {
                    Ok(true) => {
                        self.active = Some((id, false));
                        stream.start(work, answer);
                        return;
                    }
                    Err(reason) => return answer.give(refused(reason)),
                    Ok(false) => (),
                }
            }
            self.active = Some((id, true));
            self.reads
                .post_json(work.url.clone(), work.body.clone(), None, answer);
            return;
        }
        if work.method != "GET"
            || !work.body.is_empty()
            || !matches!(work.headers.as_slice(), [a] if accept(a))
        {
            return answer.give(refused("use a JSON GET or a JSON POST of at most 64 KiB"));
        }
        self.active = Some((id, false));
        self.reads.queue(Read {
            url: work.url.clone(),
            request: Request::Get {
                accept: "application/json".into(),
                headers: Vec::new(),
            },
            limit: answer.limit,
            answer: Answer::Data(answer),
        });
    }
}

#[cfg(feature = "loopback")]
fn single_json(reply: Response) -> Result<Reply, ureq::Error> {
    for value in reply.headers().get_all(ureq::http::header::CONTENT_TYPE) {
        let media = value
            .as_bytes()
            .split(|&b| b == b';')
            .next()
            .unwrap()
            .trim_ascii();
        if media.eq_ignore_ascii_case(b"application/x-ndjson")
            || media.eq_ignore_ascii_case(b"application/ndjson")
            || media.eq_ignore_ascii_case(b"application/json-seq")
            || media.eq_ignore_ascii_case(b"text/event-stream")
        {
            return Ok(refused("expected one JSON response, received a stream"));
        }
    }
    response(reply)
}

#[cfg(any(feature = "web-writes", all(target_os = "linux", feature = "sends")))]
pub(crate) fn send(work: &Work<Capability>, limit: Option<u32>) -> Result<Reply, ureq::Error> {
    // No pool reuse on the write path. A new connection makes one attempt.
    let request = match work.method.as_str() {
        "POST" => agent().post(&work.url),
        "PATCH" => agent().patch(&work.url),
        _ => return Ok(refused("unsupported submission")),
    };
    submit(allow(request, limit), &work.body, client(work)).and_then(response)
}

#[cfg(any(feature = "web-writes", all(target_os = "linux", feature = "sends")))]
pub(crate) fn client(work: &Work<Capability>) -> Option<&str> {
    work.headers.iter().find_map(|(name, value)| {
        name.eq_ignore_ascii_case(exact_linux_api::LOOPBACK_CLIENT_HEADER)
            .then_some(value.as_str())
    })
}

#[cfg(any(feature = "sends", feature = "web-writes", feature = "loopback-post"))]
fn submit(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &[u8],
    _client: Option<&str>,
) -> Result<Response, ureq::Error> {
    let request = request.header("Accept", "application/json");
    #[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
    let request = match _client {
        Some(value) => request.header(exact_linux_api::LOOPBACK_CLIENT_HEADER, value),
        None => request,
    };
    if body.is_empty() {
        request.send_empty()
    } else {
        request
            .header("Content-Type", "application/json")
            .send(body)
    }
}

pub(crate) fn response(mut response: Response) -> Result<Reply, ureq::Error> {
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_owned())))
        .collect();
    let body = response
        .body_mut()
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_to_vec()?;
    Ok(Reply::Response {
        status,
        headers,
        body,
    })
}

/// A picture's bytes, with one more than the decoder takes when the reply is too large.
#[cfg(any(feature = "web-reads", all(target_os = "linux", feature = "reads")))]
fn picture(mut response: Response) -> Result<Vec<u8>, ureq::Error> {
    use std::io::Read;
    let most = exact_linux_api::STILL_BYTES as u64 + 1;
    let mut bytes = Vec::new();
    let body = response.body_mut().with_config().limit(most + 1).reader();
    body.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn refused(message: &str) -> Reply {
    Reply::Failed {
        kind: FailureKind::Refused,
        message: message.into(),
    }
}

pub(crate) fn failure(error: ureq::Error) -> Reply {
    let kind = match error {
        ureq::Error::Timeout(_) => FailureKind::Timeout,
        ureq::Error::BodyExceedsLimit(_) | ureq::Error::LargeResponseHeader(..) => {
            return refused("HTTP response exceeded its limit")
        }
        _ => FailureKind::Network,
    };
    Reply::Failed {
        kind,
        message: "HTTP request failed".into(),
    }
}

#[cfg(all(test, feature = "web-reads"))]
mod tests;
