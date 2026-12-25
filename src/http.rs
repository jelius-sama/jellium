/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock, mpsc};
use std::time::Duration;

use anyhow::Result;
use futures::AsyncReadExt as _;
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use gpui::http_client::http::header::{HeaderName, HeaderValue};
use gpui::http_client::http::{Method, Request, Response, StatusCode};
use gpui::http_client::{AsyncBody, HttpClient, Url};
use jellyfin::NetworkConfig;

use crate::cache;

/// The name this install goes by on the server's logs, the way Jellyfin's dashboard lists it.
const USER_AGENT: &str = "Jellium";

/// How many requests the client answers at once, so a page full of covers cannot start more
/// threads than the page is worth.
const WORKERS: usize = 4;

struct RuntimeState {
    client: RwLock<reqwest::blocking::Client>,
    retry_count: AtomicU32,
    cache_max_bytes: AtomicU64,
}

static STATE: OnceLock<Arc<RuntimeState>> = OnceLock::new();

fn runtime_state(config: &NetworkConfig, cache_max_mb: u32) -> Arc<RuntimeState> {
    return STATE
        .get_or_init(|| {
            let client = jellyfin::build_client(config, Some(USER_AGENT)).unwrap_or_else(|err| {
                eprintln!("[http] the client could not be built: {err}");
                return reqwest::blocking::Client::new();
            });
            return Arc::new(RuntimeState {
                client: RwLock::new(client),
                retry_count: AtomicU32::new(config.retry_count),
                cache_max_bytes: AtomicU64::new(u64::from(cache_max_mb) * 1024 * 1024),
            });
        })
        .clone();
}

/// Applies updated Network and cache size settings immediately to active artwork workers
/// and evicts excess LRU cache entries if the cap was lowered.
pub fn reconfigure(config: &NetworkConfig, cache_max_mb: u32) {
    let max_bytes = u64::from(cache_max_mb) * 1024 * 1024;
    if let Some(state) = STATE.get() {
        state.retry_count.store(config.retry_count, Ordering::Relaxed);
        state.cache_max_bytes.store(max_bytes, Ordering::Relaxed);
        if let Ok(built) = jellyfin::build_client(config, Some(USER_AGENT))
            && let Ok(mut guard) = state.client.write()
        {
            *guard = built;
        }
    }
    cache::evict_to_limit(max_bytes);
}

/// One request on its way to a worker: the parts the server reads, the body in full, and the
/// channel the answer comes back on.
struct Job {
    method: Method,
    url: String,
    headers: Vec<(HeaderName, HeaderValue)>,
    body: Vec<u8>,
    reply: oneshot::Sender<Result<Answer>>,
}

/// What a worker brings back: the status, the headers and the whole body, which the artwork
/// reads to the end anyway.
struct Answer {
    status: StatusCode,
    headers: Vec<(HeaderName, HeaderValue)>,
    body: Vec<u8>,
}

/// The HTTP client the app's artwork is fetched through, which gpui asks for whenever a cover
/// is drawn. It answers over reqwest's blocking client on a small pool of workers with an
/// MDN-compliant `304 Not Modified` disk cache and LRU eviction.
pub struct Client {
    agent: HeaderValue,
    workers: mpsc::SyncSender<Job>,
}

impl Client {
    pub fn new(config: &NetworkConfig, cache_max_mb: u32) -> Self {
        let state = runtime_state(config, cache_max_mb);
        let (sender, receiver) = mpsc::sync_channel::<Job>(WORKERS * 4);
        let receiver = Arc::new(std::sync::Mutex::new(receiver));
        for index in 0..WORKERS {
            let state = state.clone();
            let receiver = receiver.clone();
            let worker = std::thread::Builder::new()
                .name(format!("http-{index}"))
                .spawn(move || {
                    loop {
                        let next = receiver
                            .lock()
                            .map(|receiver| return receiver.recv())
                            .unwrap_or_else(|_| return Err(mpsc::RecvError));
                        match next {
                            Ok(job) => answer(&state, job),
                            Err(_) => break,
                        }
                    }
                });
            match worker {
                Ok(_) => {}
                Err(err) => eprintln!("[http] worker {index} could not start: {err}"),
            }
        }
        return Self {
            agent: HeaderValue::from_static(USER_AGENT),
            workers: sender,
        };
    }
}

/// Runs one job on its worker thread, consulting the HTTP disk cache for GET requests and
/// handling `304 Not Modified` conditional revalidation per MDN / RFC 9110.
fn answer(state: &RuntimeState, job: Job) {
    let Job {
        method,
        url,
        mut headers,
        body,
        reply,
    } = job;
    let is_get = method == Method::GET;
    let now = cache::now_secs();
    let cached = if is_get {
        storage::cache_entry(&url)
    } else {
        None
    };

    // Fast path: fresh cached entry needs no network round trip.
    if let Some(ref entry) = cached
        && cache::is_fresh(entry, now)
        && let Some(bytes) = cache::read_body(entry)
    {
        let _ = storage::touch_cache_entry(&url, now);
        let _ = reply.send(Ok(Answer {
            status: StatusCode::OK,
            headers: cache::headers_from_entry(entry),
            body: bytes,
        }));
        return;
    }

    // Stale cached entry: attach If-None-Match / If-Modified-Since for 304 revalidation.
    if let Some(ref entry) = cached {
        for (name, val) in cache::conditional_headers(entry) {
            if !headers.iter().any(|(existing, _)| return existing == name) {
                headers.push((name, val));
            }
        }
    }

    let req_method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(method) => method,
        Err(_) => {
            let _ = reply.send(Err(anyhow::anyhow!("unsupported method")));
            return;
        }
    };
    let client = match state.client.read() {
        Ok(guard) => guard.clone(),
        Err(_) => reqwest::blocking::Client::new(),
    };
    let attempts = state.retry_count.load(Ordering::Relaxed).saturating_add(1);
    let mut last_err: Option<anyhow::Error> = None;

    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(200 * u64::from(attempt)));
        }
        let mut request = client.request(req_method.clone(), &url);
        for (name, value) in &headers {
            request = request.header(name, value);
        }
        match request.body(body.clone()).send() {
            Ok(response) => {
                let status = response.status();
                if status.is_server_error() && attempt + 1 < attempts {
                    last_err = Some(anyhow::anyhow!("server returned {status}"));
                    continue;
                }
                let resp_headers: Vec<(HeaderName, HeaderValue)> = response
                    .headers()
                    .iter()
                    .map(|(name, value)| return (name.clone(), value.clone()))
                    .collect();

                // 304 Not Modified: keep cached body, merge updated headers, return 200 OK.
                if status == StatusCode::NOT_MODIFIED
                    && let Some(ref entry) = cached
                    && let Some(cached_body) = cache::read_body(entry)
                {
                    let merged = cache::merge_304_entry(entry, &resp_headers, cache::now_secs());
                    let _ = storage::put_cache_entry(&merged);
                    let _ = reply.send(Ok(Answer {
                        status: StatusCode::OK,
                        headers: cache::headers_from_entry(&merged),
                        body: cached_body,
                    }));
                    return;
                }

                let resp_body = match response.bytes() {
                    Ok(bytes) => bytes.to_vec(),
                    Err(err) => {
                        let _ = reply.send(Err(anyhow::anyhow!("the body could not be read: {err}")));
                        return;
                    }
                };
                if is_get && status == StatusCode::OK {
                    let max_bytes = state.cache_max_bytes.load(Ordering::Relaxed);
                    cache::store_response(&url, &resp_headers, &resp_body, max_bytes);
                }
                let _ = reply.send(Ok(Answer {
                    status,
                    headers: resp_headers,
                    body: resp_body,
                }));
                return;
            }
            Err(err) => {
                last_err = Some(anyhow::anyhow!("{err}"));
            }
        }
    }
    let _ = reply.send(Err(
        last_err.unwrap_or_else(|| return anyhow::anyhow!("request failed")),
    ));
}

impl HttpClient for Client {
    fn send(&self, request: Request<AsyncBody>) -> BoxFuture<'static, Result<Response<AsyncBody>>> {
        let sender = self.workers.clone();
        async move {
            let (parts, mut body) = request.into_parts();
            let mut bytes = Vec::new();
            if let Err(err) = body.read_to_end(&mut bytes).await {
                return Err(anyhow::anyhow!("the request body could not be read: {err}"));
            }
            let (reply, answered) = oneshot::channel();
            let job = Job {
                method: parts.method,
                url: parts.uri.to_string(),
                headers: parts
                    .headers
                    .iter()
                    .map(|(name, value)| return (name.clone(), value.clone()))
                    .collect(),
                body: bytes,
                reply,
            };
            if sender.send(job).is_err() {
                return Err(anyhow::anyhow!("the http workers are gone"));
            }
            let answer = match answered.await {
                Ok(Ok(answer)) => answer,
                Ok(Err(err)) => return Err(err),
                Err(_) => return Err(anyhow::anyhow!("the http worker stopped")),
            };
            let mut response = Response::builder().status(answer.status);
            for (name, value) in answer.headers {
                response = response.header(name, value);
            }
            return response
                .body(AsyncBody::from(answer.body))
                .map_err(|err| return anyhow::anyhow!("{err}"));
        }
        .boxed()
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        return Some(&self.agent);
    }

    fn proxy(&self) -> Option<&Url> {
        return None;
    }
}
