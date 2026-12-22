//! A service instance is bound to one immutable target mapping. Restart to
//! change identity. Each request revalidates that mapping in Controller.
use anyhow::{Result, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, Method, StatusCode as Code, Uri},
    response::{IntoResponse, Response},
    routing::any,
};
use serde_json::json;
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{Mutex, Semaphore};
use tznprobe_core::{
    Via,
    control::{Action, Controller, Preview, Rejected, Unknown},
};

#[derive(clap::Args)]
pub struct Service {
    target: String,
    #[arg(long, default_value_t = 8787)]
    port: u16,
    /// Create a fresh bearer credential in a private directory. Delete to revoke.
    #[arg(long)]
    token_file: PathBuf,
    /// Allow authenticated physical writes
    #[arg(long)]
    control: bool,
    /// Reserve this channel for the service until shutdown
    #[arg(long, requires = "control")]
    reserve: bool,
    /// Reserve the fixture for an isolated local labgrid worker (no bearer on this port)
    #[arg(long, requires = "control")]
    isolated_worker_port: Option<u16>,
    /// Maximum signal assertion time for simple PUT clients
    #[arg(long,default_value_t=10000,value_parser=clap::value_parser!(u16).range(1..=60000))]
    hold_ms: u16,
}
struct Device {
    controller: Controller,
    pending: Option<Preview>,
    lost: bool,
    hold_ms: u16,
}
#[derive(Clone)]
struct Listener {
    device: Arc<Mutex<Device>>,
    worker: bool,
    host: String,
    token: Arc<String>,
    path: PathBuf,
    control: bool,
    stop: Arc<AtomicBool>,
}
fn credential(path: &std::path::Path) -> Result<String> {
    let path = std::path::absolute(path)?;
    tznprobe_core::private(path.parent().unwrap())?;
    let mut bytes = [0; 32];
    openssl::rand::rand_bytes(&mut bytes)?;
    let token = bytes.iter().map(|v| format!("{v:02x}")).collect::<String>();
    let mut opts = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.create_new(true)
        .write(true)
        .open(path)?
        .write_all(token.as_bytes())?;
    Ok(token)
}
impl Service {
    pub fn run(&self, via: Via) -> Result<()> {
        ensure!(
            self.port != 0 && self.isolated_worker_port != Some(0),
            "expected nonzero ports"
        );
        let controller = Controller::open(&self.target, via)?;
        let bind = |port| std::net::TcpListener::bind(("127.0.0.1", port));
        let public = bind(self.port)?;
        let worker = self.isolated_worker_port.map(bind).transpose()?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        ctrlc::set_handler(move || flag.store(true, Ordering::Release))?;
        let rt = tokio::runtime::Runtime::new()?;
        let mut device = Device {
            controller,
            pending: None,
            lost: false,
            hold_ms: self.hold_ms,
        };
        let host = public.local_addr()?.to_string();
        let token = Arc::new(credential(&self.token_file)?);
        if worker.is_some() {
            eprintln!(
                "Isolated worker enabled. Every local process can operate power and signals."
            );
        }
        let reserved = self.reserve || worker.is_some();
        if reserved && let Err(err) = device.controller.claim() {
            if err.is::<Unknown>() {
                let _ = device.controller.relinquish();
            }
            return Err(err);
        }
        let device = Arc::new(Mutex::new(device));
        let base = Listener {
            device: device.clone(),
            worker: false,
            host,
            token,
            path: self.token_file.clone(),
            control: self.control,
            stop: stop.clone(),
        };
        let result = rt.block_on(async {
            for (sock, worker) in std::iter::once((public, false)).chain(worker.map(|s| (s, true)))
            {
                let state = Listener {
                    host: sock.local_addr()?.to_string(),
                    worker,
                    ..base.clone()
                };
                sock.set_nonblocking(true)?;
                let socket = tokio::net::TcpListener::from_std(sock)?;
                let app = Router::new()
                    .fallback(any(handle))
                    .layer(DefaultBodyLimit::max(4096))
                    .with_state(state);
                let quit = stop.clone();
                tokio::spawn(async move {
                    let slots = Arc::new(Semaphore::new(32));
                    while let Ok((stream, _)) = socket.accept().await {
                        let Ok(slot) = slots.clone().try_acquire_owned() else {
                            continue;
                        };
                        let svc = hyper_util::service::TowerToHyperService::new(app.clone());
                        tokio::spawn(async move {
                            let _slot = slot;
                            let _ = hyper::server::conn::http1::Builder::new()
                                .timer(hyper_util::rt::TokioTimer::new())
                                .header_read_timeout(Duration::from_secs(5))
                                .max_buf_size(16384)
                                .keep_alive(false)
                                .serve_connection(hyper_util::rt::TokioIo::new(stream), svc)
                                .await;
                        });
                    }
                    quit.store(true, Ordering::Release);
                });
            }
            eprintln!("Serving {} at http://{}/v1", self.target, base.host);
            let mut tick = std::time::Instant::now();
            while !stop.load(Ordering::Acquire) && base.valid() {
                tokio::time::sleep(Duration::from_millis(250)).await;
                if reserved && tick.elapsed() >= Duration::from_secs(10) {
                    let d = device.clone();
                    tokio::task::spawn_blocking(move || {
                        let mut d = d.blocking_lock();
                        if d.controller.renew().is_err() {
                            d.lost = true;
                            anyhow::bail!("worker lease uncertain, stopping")
                        }
                        Ok::<_, anyhow::Error>(())
                    })
                    .await??;
                    tick = std::time::Instant::now();
                }
            }
            Ok(())
        });
        stop.store(true, Ordering::Release);
        if reserved && let Err(e) = device.blocking_lock().controller.relinquish() {
            eprintln!("Lease release unconfirmed. Allow 30 seconds for expiry.");
            result?;
            return Err(e);
        }
        result
    }
}
impl Listener {
    fn valid(&self) -> bool {
        fs::read(&self.path).is_ok_and(|b| b == self.token.as_bytes())
    }
    fn authorized(&self, h: &HeaderMap) -> bool {
        if h.get("host").map(|v| v.as_bytes()) != Some(self.host.as_bytes())
            || h.contains_key("origin")
            || h.contains_key("sec-fetch-site")
        {
            return false;
        }
        self.worker
            || h.get("authorization").is_some_and(|v| {
                let expected = format!("Bearer {}", self.token);
                v.len() == expected.len() && openssl::memcmp::eq(v.as_bytes(), expected.as_bytes())
            })
    }
}
async fn handle(
    State(s): State<Listener>,
    method: Method,
    uri: Uri,
    h: HeaderMap,
    body: axum::body::Body,
) -> Response {
    if !s.authorized(&h) {
        return Code::UNAUTHORIZED.into_response();
    }
    if method != Method::GET && !s.control {
        return Code::FORBIDDEN.into_response();
    }
    let body = match tokio::time::timeout(Duration::from_secs(5), axum::body::to_bytes(body, 4096))
        .await
    {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => return Code::PAYLOAD_TOO_LARGE.into_response(),
        Err(_) => return Code::REQUEST_TIMEOUT.into_response(),
    };
    let Ok(mut d) =
        tokio::time::timeout(Duration::from_secs(4), s.device.clone().lock_owned()).await
    else {
        return Code::LOCKED.into_response();
    };
    let mut response = tokio::task::spawn_blocking(move || {
        if d.lost || s.stop.load(Ordering::Acquire) || !s.valid() {
            return Code::SERVICE_UNAVAILABLE.into_response();
        }
        match d.request(s.worker, method.as_str(), uri.path(), &body) {
            Ok(r) => r,
            Err(e) => {
                if let Some(Unknown(id)) = e.downcast_ref::<Unknown>() {
                    (
                        Code::BAD_GATEWAY,
                        Json(json!({"id":id,"outcome":"unknown"})),
                    )
                        .into_response()
                } else if let Some(Rejected(code)) = e.downcast_ref::<Rejected>() {
                    (
                        Code::CONFLICT,
                        Json(json!({"code":code,"outcome":"rejected"})),
                    )
                        .into_response()
                } else {
                    (
                        if method == Method::GET {
                            Code::SERVICE_UNAVAILABLE
                        } else {
                            Code::CONFLICT
                        },
                        "check target availability, capabilities and preview",
                    )
                        .into_response()
                }
            }
        }
    })
    .await
    .unwrap_or_else(|_| Code::INTERNAL_SERVER_ERROR.into_response());
    response
        .headers_mut()
        .insert("cache-control", "no-store".parse().unwrap());
    response
}
impl Device {
    fn request(&mut self, worker: bool, method: &str, path: &str, body: &[u8]) -> Result<Response> {
        let c = &self.controller;
        let name = &c.target().name;
        let route = path.split('/').collect::<Vec<_>>();
        let missing = || Code::NOT_FOUND.into_response();
        let bad = || Code::BAD_REQUEST.into_response();
        if let ["", "v1", "targets", target, rest @ ..] = route.as_slice()
            && *target == name
        {
            let pair = match rest {
                ["power"] => Some((Action::On {}, Action::Off {})),
                ["signals", "reset"] => Some((
                    Action::Hold {
                        timeout_ms: self.hold_ms,
                    },
                    Action::ReleaseReset {},
                )),
                ["signals", "recovery"] => Some((
                    Action::Assert {
                        timeout_ms: self.hold_ms,
                    },
                    Action::Release {},
                )),
                _ => None,
            };
            if let Some((on, off)) = pair {
                let state = match (method, body) {
                    ("GET", _) => c.status()?,
                    ("PUT", b"0" | b"1") => {
                        let p = c.preview(if body == b"1" { on } else { off })?;
                        c.execute(&p)?
                    }
                    _ => return Ok(bad()),
                };
                if off.unavailable(c.target(), state.fixture).is_some() || (worker && !state.leased)
                {
                    return Ok(Code::CONFLICT.into_response());
                }
                let value = match off {
                    Action::Off {} => state.applied.supply,
                    Action::Release {} => state.applied.strap,
                    _ => state.applied.reset,
                };
                return Ok(if method == "PUT" && value != (body == b"1") {
                    Code::CONFLICT.into_response()
                } else if value {
                    "1".into_response()
                } else {
                    "0".into_response()
                });
            }
            if worker {
                return Ok(missing());
            }
            return Ok(match (method, rest) {
                ("GET", []) => Json(json!({"target":c.target(),"state":c.status()?,"via":c.via()}))
                    .into_response(),
                ("POST", ["preview"]) => {
                    let Ok(action) = serde_json::from_slice::<Action>(body) else {
                        return Ok(bad());
                    };
                    let p = c.preview(action)?;
                    let reply = Json(json!({"preview":p,"summary":p.summary()})).into_response();
                    self.pending = Some(p);
                    reply
                }
                ("POST", ["operations"]) => {
                    let Ok(id) = serde_json::from_slice::<u64>(body) else {
                        return Ok(bad());
                    };
                    if self.pending.as_ref().is_none_or(|p| p.id != id) {
                        return Ok(Code::CONFLICT.into_response());
                    }
                    let p = self.pending.take().unwrap();
                    Json(c.execute(&p)?).into_response()
                }
                _ => missing(),
            });
        }
        if worker {
            return Ok(missing());
        }
        Ok(match (method, route.as_slice()) {
            ("GET", ["", "v1", "health"]) => {
                Json(json!({"service":"tznprobe","version":env!("CARGO_PKG_VERSION")}))
                    .into_response()
            }
            ("GET", ["", "v1", "targets"]) => Json(json!([name])).into_response(),
            ("GET", ["", "v1", "openapi.json"]) => Json(contract()).into_response(),
            ("GET", ["", "v1", "actions"]) => Json(schemars::schema_for!(Action)).into_response(),
            (_, ["", "v1", "operations", id, tail @ ..]) => {
                let Ok(id) = id.parse::<u64>() else {
                    return Ok(bad());
                };
                if id == 0 {
                    return Ok(bad());
                }
                match (method, tail) {
                    ("GET", []) => {
                        let state = c.status()?;
                        if state.id == id {
                            Json(state).into_response()
                        } else {
                            missing()
                        }
                    }
                    ("POST", ["cancel"]) => {
                        Json(c.execute(&c.preview(Action::Cancel { id })?)?).into_response()
                    }
                    _ => missing(),
                }
            }
            _ => missing(),
        })
    }
}

/// The worker only implements the direct digital routes. This contract
/// describes the bearer-protected listener, including write-enabled calls.
fn contract() -> serde_json::Value {
    let mut spec = json!({
        "openapi":"3.1.0","info":{"title":"tznprobe target control","version":env!("CARGO_PKG_VERSION")},
        "security":[{"token":[]}],
        "components":{"securitySchemes":{"token":{"type":"http","scheme":"bearer"}},
            "schemas":{"Action":schemars::schema_for!(Action)}},
        "paths":{}
    });
    let level = json!({"type":"string","enum":["0","1"]});
    for path in [
        "/health",
        "/actions",
        "/targets",
        "/targets/{name}",
        "/targets/{name}/power",
        "/targets/{name}/signals/reset",
        "/targets/{name}/signals/recovery",
        "/targets/{name}/preview",
        "/targets/{name}/operations",
        "/operations/{id}",
        "/operations/{id}/cancel",
    ] {
        let route = &mut spec["paths"][format!("/v1{path}")];
        for key in ["name", "id"] {
            if path.contains(&format!("{{{key}}}")) {
                route["parameters"] =
                    json!([{"name":key,"in":"path","required":true,"schema":{"type":"string"}}]);
            }
        }
        let digital = path.ends_with("/power") || path.contains("/signals/");
        let post = path.ends_with("/preview")
            || path.ends_with("/operations")
            || path.ends_with("/cancel");
        let methods: &[&str] = if digital {
            &["get", "put"]
        } else if post {
            &["post"]
        } else {
            &["get"]
        };
        for method in methods {
            let op = &mut route[*method];
            op["responses"] = json!({"200":{"description":"Current result. Check running operations before continuing."},"default":{"description":"Check identity and ownership. Never retry an uncertain write."}});
            if digital {
                op["responses"]["200"]["content"] = json!({"text/plain":{"schema":level}});
            }
            let (media, schema) = if *method == "put" {
                ("text/plain", level.clone())
            } else if path.ends_with("/preview") {
                (
                    "application/json",
                    json!({"$ref":"#/components/schemas/Action"}),
                )
            } else if path.ends_with("/operations") {
                ("application/json", json!({"type":"integer","minimum":1}))
            } else {
                continue;
            };
            op["requestBody"] = json!({"required":true,"content":{(media):{"schema":schema}}});
        }
    }
    spec
}
