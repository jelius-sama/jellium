/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::sync::mpsc;

use anyhow::Result;
use futures::AsyncReadExt as _;
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use gpui::http_client::http::header::{HeaderName, HeaderValue};
use gpui::http_client::http::{Method, Request, Response, StatusCode};
use gpui::http_client::{AsyncBody, HttpClient, Url};

/// The name this install goes by on the server's logs, the way Jellyfin's dashboard lists it.
const USER_AGENT: &str = "Jellium";

/// How many requests the client answers at once, so a page full of covers cannot start more
/// threads than the page is worth.
const WORKERS: usize = 4;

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
/// is drawn. It answers over reqwest's blocking client on a small pool of workers of its own,
/// so a page full of covers never blocks the interface's thread and never outruns the pool.
pub struct Client {
    agent: HeaderValue,
    workers: mpsc::SyncSender<Job>,
}

impl Client {
    pub fn new() -> Self {
        // reqwest wants a rustls provider chosen before it builds a client, and the ring
        // provider is the one that builds without a C toolchain beyond a C compiler.
        #[allow(deprecated)]
        rustls::crypto::ring::default_provider().install_default().ok();
        let client = match reqwest::blocking::Client::builder().user_agent(USER_AGENT).build() {
            Ok(client) => client,
            Err(err) => {
                eprintln!("[http] the client could not be built: {err}");
                reqwest::blocking::Client::new()
            }
        };
        let (sender, receiver) = mpsc::sync_channel::<Job>(WORKERS * 4);
        let receiver = std::sync::Arc::new(std::sync::Mutex::new(receiver));
        for index in 0..WORKERS {
            let client = client.clone();
            let receiver = receiver.clone();
            let worker = std::thread::Builder::new()
                .name(format!("http-{index}"))
                .spawn(move || {
                    loop {
                        let next = receiver
                            .lock()
                            .map(|receiver| receiver.recv())
                            .unwrap_or_else(|_| Err(mpsc::RecvError));
                        match next {
                            Ok(job) => answer(&client, job),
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

impl Default for Client {
    fn default() -> Self {
        return Self::new();
    }
}

/// Runs one job on its worker thread and hands the answer back, or a failure to say why it
/// never got there.
fn answer(client: &reqwest::blocking::Client, job: Job) {
    let Job {
        method,
        url,
        headers,
        body,
        reply,
    } = job;
    let method = match reqwest::Method::from_bytes(method.as_str().as_bytes()) {
        Ok(method) => method,
        Err(_) => {
            let _ = reply.send(Err(anyhow::anyhow!("unsupported method")));
            return;
        }
    };
    let mut request = client.request(method, url);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let answer = match request.body(body).send() {
        Ok(response) => {
            let status = response.status();
            let headers = response
                .headers()
                .iter()
                .map(|(name, value)| (name.clone(), value.clone()))
                .collect();
            let body = match response.bytes() {
                Ok(bytes) => bytes.to_vec(),
                Err(err) => {
                    let _ = reply.send(Err(anyhow::anyhow!("the body could not be read: {err}")));
                    return;
                }
            };
            Ok(Answer {
                status,
                headers,
                body,
            })
        }
        Err(err) => Err(anyhow::anyhow!("{err}")),
    };
    let _ = reply.send(answer);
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
                headers: parts.headers.iter().map(|(name, value)| (name.clone(), value.clone())).collect(),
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
                .map_err(|err| anyhow::anyhow!("{err}"));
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