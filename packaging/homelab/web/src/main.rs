use anyhow::{ensure, Context, Result};
use axum::{
    body::Body,
    extract::{DefaultBodyLimit, Multipart, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Form, Json, Router,
};
use cordn_backup::{desktop, Staged, MAX};
use cordn_server::{
    config::{ServerConfig, StorageBackend},
    runtime,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    env, fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;
use tempfile::NamedTempFile;
use tokio::{
    io::AsyncWriteExt,
    sync::{oneshot, Mutex},
    task::JoinHandle,
};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Config {
    relay_urls: Vec<String>,
    server_name: String,
    server_about: Option<String>,
    server_website: Option<String>,
    is_announced: bool,
    max_age_days: u32,
}

impl Config {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.server_name.trim().is_empty()
                && self.server_name.len() <= 256
                && (1..=36500).contains(&self.max_age_days),
            "Invalid name or retention"
        );
        ensure!(
            (1..=32).contains(&self.relay_urls.len()) && serde_json::to_vec(self)?.len() <= 65536,
            "Invalid settings size"
        );
        for relay in &self.relay_urls {
            ensure!(
                nostr::RelayUrl::parse(relay).is_ok()
                    && url::Url::parse(relay).is_ok_and(|u| matches!(u.scheme(), "ws" | "wss")
                        && u.username().is_empty()
                        && u.password().is_none()),
                "Invalid relay"
            );
        }
        Ok(())
    }
}

struct Worker {
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<anyhow::Result<()>>,
    health: Box<dyn Fn() -> Value + Send + Sync>,
}
struct Manager {
    root: PathBuf,
    defaults: ServerConfig,
    workers: HashMap<String, Worker>,
    pending: Option<(String, Staged)>,
    download: Option<(String, fs::File)>,
}
type Shared = Arc<Mutex<Manager>>;
type Api = Result<Json<Value>, (StatusCode, &'static str)>;
const INVALID: (StatusCode, &str) = (
    StatusCode::BAD_REQUEST,
    "Check the settings and coordinator state, then try again.",
);
const BUSY: (StatusCode, &str) = (
    StatusCode::CONFLICT,
    "Another operation is in progress. Try again shortly.",
);
fn random() -> String {
    nostr::Keys::generate().secret_key().to_secret_hex()
}
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = NamedTempFile::new_in(path.parent().context("Missing parent")?)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}
fn identity(dir: &Path) -> Result<String> {
    let value: Value = serde_json::from_slice(&fs::read(dir.join("cordn-identity.json"))?)?;
    let secret = value["private_key_hex"]
        .as_str()
        .context("Missing identity")?;
    runtime::validate_private_key(secret)?;
    Ok(secret.to_owned())
}
fn config(dir: &Path) -> Result<Config> {
    Ok(serde_json::from_slice(&fs::read(
        dir.join("cordn-config.json"),
    )?)?)
}

impl Manager {
    fn dir(&self, id: &str) -> PathBuf {
        self.root.join("instances").join(id)
    }
    fn list(&self) -> Result<Vec<desktop::Info>> {
        if !self.root.join("instances.json").try_exists()?
            && self.root.join("instances").try_exists()?
            && fs::read_dir(self.root.join("instances"))?.next().is_none()
        {
            return Ok(vec![]);
        }
        desktop::registry(&self.root)
    }
    fn add(&self, name: String, cfg: Config, legacy: bool) -> Result<String> {
        cfg.validate()?;
        let mut items = if legacy { vec![] } else { self.list()? };
        ensure!(
            items.len() < MAX
                && !name.trim().is_empty()
                && name.len() <= 128
                && !name.chars().any(char::is_control)
                && !items.iter().any(|i| i.name.eq_ignore_ascii_case(&name)),
            "Invalid coordinator name or capacity"
        );
        let parent = self.root.join("instances");
        fs::create_dir_all(&parent)?;
        let tmp = tempfile::Builder::new()
            .prefix("c")
            .rand_bytes(20)
            .tempdir_in(parent)?;
        let dir = tmp.path();
        let id = dir.file_name().unwrap().to_str().unwrap().to_owned();
        let secret = if legacy {
            fs::read_to_string(self.root.join("identity.hex"))?
                .trim()
                .to_string()
        } else {
            random()
        };
        runtime::validate_private_key(&secret)?;
        write(
            &dir.join("cordn-identity.json"),
            &serde_json::to_vec(&json!({"private_key_hex":secret}))?,
        )?;
        write(&dir.join("cordn-config.json"), &serde_json::to_vec(&cfg)?)?;
        if legacy {
            for file in ["cordn.sqlite", "cordn.sqlite-wal"] {
                if self.root.join(file).try_exists()? {
                    fs::copy(self.root.join(file), dir.join(file))?;
                }
            }
            write(&dir.join("resume"), b"1")?;
        }
        cordn_core::SqliteCoordinatorStorage::open(
            dir.join("cordn.sqlite").to_str(),
            cordn_core::Synchronous::Normal,
        )?;
        items.push(desktop::Info {
            id: id.clone(),
            name,
            created_at: SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64,
        });
        write(
            &self.root.join("instances.json"),
            &serde_json::to_vec(&items)?,
        )?;
        let _ = tmp.keep();
        Ok(id)
    }
    async fn start(&mut self, id: &str) -> Result<()> {
        let dir = self.dir(id);
        let c = config(&dir)?;
        c.validate()?;
        let mut cfg = self.defaults.clone();
        cfg.private_key_hex = Some(identity(&dir)?);
        cfg.server_name = c.server_name;
        cfg.server_about = c.server_about;
        cfg.server_website = c.server_website;
        cfg.is_announced = c.is_announced;
        cfg.relay_urls = c.relay_urls;
        cfg.max_age_ms = i64::from(c.max_age_days) * 86_400_000;
        cfg.storage.backend = StorageBackend::Sqlite;
        cfg.storage.sqlite_path = Some(dir.join("cordn.sqlite").to_string_lossy().into_owned());
        let server = runtime::start(cfg).await?;
        let health = server.health();
        let (stop, rx) = oneshot::channel();
        write(&dir.join("resume"), b"1")?;
        let task = tokio::spawn(server.run_until(async move {
            let _ = rx.await;
        }));
        self.workers.insert(
            id.to_string(),
            Worker {
                stop: Some(stop),
                task,
                health: Box::new(move || json!(health.snapshot())),
            },
        );
        Ok(())
    }
    async fn stop(&mut self, id: &str) {
        // A disconnected HTTP request must not detach a worker that still owns SQLite.
        if let Some(worker) = self.workers.get_mut(id) {
            if let Some(stop) = worker.stop.take() {
                let _ = stop.send(());
            }
            let _ = (&mut worker.task).await;
            self.workers.remove(id);
        }
    }
    fn status(&self) -> Result<Value> {
        let mut rows = vec![];
        for info in self.list()? {
            let dir = self.dir(&info.id);
            let cfg = config(&dir)?;
            let public = nostr::Keys::parse(&identity(&dir)?)?.public_key().to_hex();
            let (npub, nprofile) = runtime::pubkey_display(&public, &cfg.relay_urls)?;
            let worker = self.workers.get(&info.id);
            let running = worker.is_some_and(|w| !w.task.is_finished());
            let bytes: u64 = ["cordn.sqlite", "cordn.sqlite-wal"]
                .iter()
                .filter_map(|p| dir.join(p).metadata().ok())
                .map(|m| m.len())
                .sum();
            rows.push(json!({"info":info,"config":cfg,"npub":npub,"publicKey":public,"nprofile":nprofile,"bytes":bytes,"running":running,"failed":!running && dir.join("resume").exists(),"health":worker.filter(|_|running).map(|w|(w.health)())}));
        }
        Ok(json!({"instances":rows,"max":MAX,"version":env!("CARGO_PKG_VERSION")}))
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Command {
    Add { name: String, config: Config },
    Save { id: String, config: Config },
    Start { id: String },
    Stop { id: String },
    Delete { id: String },
    Confirm { ticket: String },
    Cancel { ticket: String },
}

async fn command(State(shared): State<Shared>, Json(cmd): Json<Command>) -> Api {
    let mut m = shared.try_lock().map_err(|_| BUSY)?;
    let mut items = m.list().map_err(|_| INVALID)?;
    match &cmd {
        Command::Add { .. } | Command::Confirm { .. } | Command::Cancel { .. } => {}
        Command::Save { id, .. }
        | Command::Start { id }
        | Command::Stop { id }
        | Command::Delete { id } => {
            if !items.iter().any(|i| i.id == *id) {
                return Err(INVALID);
            }
            if !matches!(cmd, Command::Stop { .. })
                && m.workers.get(id).is_some_and(|w| !w.task.is_finished())
            {
                return Err((StatusCode::CONFLICT, "Stop this coordinator first."));
            }
        }
    }
    match cmd {
        Command::Add { name, config } => {
            let id = m.add(name, config, false).map_err(|_| {
                (
                    StatusCode::BAD_REQUEST,
                    "Choose a unique name and valid relay URLs. Maximum five coordinators.",
                )
            })?;
            return Ok(Json(json!({"id":id})));
        }
        Command::Save { id, config } => {
            config.validate().map_err(|_| INVALID)?;
            write(
                &m.dir(&id).join("cordn-config.json"),
                &serde_json::to_vec(&config).map_err(|_| INVALID)?,
            )
            .map_err(|_| INVALID)?;
        }
        Command::Start { id } => m.start(&id).await.map_err(|_| {
            (
                StatusCode::CONFLICT,
                "Could not start. Check the relay settings and storage.",
            )
        })?,
        Command::Stop { id } => {
            let mark = m.dir(&id).join("resume");
            if mark.exists() {
                fs::remove_file(mark).map_err(|_| INVALID)?;
            }
            m.stop(&id).await;
        }
        Command::Delete { id } => {
            if items.len() <= 1 {
                return Err((StatusCode::CONFLICT, "Keep at least one coordinator."));
            }
            items.retain(|i| i.id != id);
            write(
                &m.root.join("instances.json"),
                &serde_json::to_vec(&items).map_err(|_| INVALID)?,
            )
            .map_err(|_| INVALID)?;
            fs::remove_dir_all(m.dir(&id)).map_err(|_| INVALID)?;
        }
        Command::Confirm { ticket } | Command::Cancel { ticket }
            if !m.pending.as_ref().is_some_and(|p| p.0 == ticket) =>
        {
            return Err((
                StatusCode::CONFLICT,
                "Preview expired. Select the backup again.",
            ))
        }
        Command::Confirm { .. } => {
            let stage = m.pending.take().unwrap().1;
            let added = desktop::install(&m.root, stage).map_err(|_| {
                (
                    StatusCode::CONFLICT,
                    "Could not install the whole batch. Check capacity and free space.",
                )
            })?;
            return Ok(Json(
                json!({"id":added[0].id,"names":added.iter().map(|i|&i.name).collect::<Vec<_>>()}),
            ));
        }
        Command::Cancel { .. } => m.pending = None,
    }
    Ok(Json(json!({})))
}

fn expire(shared: Shared, ticket: String) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(300)).await;
        let mut m = shared.lock().await;
        if m.pending.as_ref().is_some_and(|p| p.0 == ticket) {
            m.pending = None;
        }
        if m.download.as_ref().is_some_and(|p| p.0 == ticket) {
            m.download = None;
        }
    });
}

#[derive(Deserialize)]
struct Pass {
    passphrase: String,
}
async fn export(State(shared): State<Shared>, Json(p): Json<Pass>) -> Api {
    if p.passphrase.is_empty() || p.passphrase.len() > 16384 {
        return Err(INVALID);
    }
    let guard = shared.clone().try_lock_owned().map_err(|_| BUSY)?;
    if guard.workers.values().any(|w| !w.task.is_finished()) {
        return Err((
            StatusCode::CONFLICT,
            "Stop all coordinators before exporting.",
        ));
    }
    let ticket = tokio::task::spawn_blocking(move || -> Result<String> {
        let mut m = guard;
        let dir = tempfile::tempdir_in(&m.root)?;
        let path = dir.path().join("setup.age");
        desktop::save(&m.root, &path, p.passphrase, env!("CARGO_PKG_VERSION"))?;
        let ticket = random();
        m.download = Some((ticket.clone(), fs::File::open(path)?));
        Ok(ticket)
    })
    .await
    .map_err(|_| INVALID)?
    .map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            "Export failed. Check storage and coordinator data.",
        )
    })?;
    expire(shared, ticket.clone());
    Ok(Json(json!({"ticket":ticket})))
}
#[derive(Deserialize)]
struct Ticket {
    ticket: String,
}
async fn download(
    State(shared): State<Shared>,
    Form(t): Form<Ticket>,
) -> Result<Response, StatusCode> {
    let mut m = shared.lock().await;
    if !m.download.as_ref().is_some_and(|p| p.0 == t.ticket) {
        return Err(StatusCode::FORBIDDEN);
    }
    let file = m.download.take().unwrap().1;
    Ok((
        [
            (
                "Content-Disposition",
                "attachment; filename=cordn-setup.age",
            ),
            ("Content-Type", "application/octet-stream"),
        ],
        Body::from_stream(tokio_util::io::ReaderStream::new(
            tokio::fs::File::from_std(file),
        )),
    )
        .into_response())
}

async fn inspect(State(shared): State<Shared>, mut form: Multipart) -> Api {
    let root = shared.try_lock().map_err(|_| BUSY)?.root.clone();
    let mut password = form
        .next_field()
        .await
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?;
    if password.name() != Some("passphrase") {
        return Err(INVALID);
    }
    let mut pass = vec![];
    while let Some(chunk) = password.chunk().await.map_err(|_| INVALID)? {
        if pass.len() + chunk.len() > 16384 {
            return Err(INVALID);
        }
        pass.extend_from_slice(&chunk);
    }
    let pass = String::from_utf8(pass).map_err(|_| INVALID)?;
    drop(password);
    let mut field = form
        .next_field()
        .await
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?;
    if field.name() != Some("archive") {
        return Err(INVALID);
    }
    let mut file = tokio::fs::File::from_std(tempfile::tempfile_in(&root).map_err(|_| INVALID)?);
    while let Some(chunk) = field.chunk().await.map_err(|_| INVALID)? {
        file.write_all(&chunk).await.map_err(|_| INVALID)?;
    }
    use tokio::io::AsyncSeekExt;
    file.rewind().await.map_err(|_| INVALID)?;
    let file = file.into_std().await;
    let guard = shared.clone().try_lock_owned().map_err(|_| BUSY)?;
    let (guard, stage, free) = tokio::task::spawn_blocking(move || -> Result<_> {
        let stage = cordn_backup::inspect(&root, file, pass)?;
        for record in &stage.records {
            serde_json::from_slice::<Config>(&record.config)?.validate()?;
        }
        let free = MAX - guard.list()?.len();
        Ok((guard, stage, free))
    })
    .await
    .map_err(|_| INVALID)?
    .map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            "Cannot verify this backup. Check the passphrase, file and available storage.",
        )
    })?;
    // Only retain private staging after the caller receives the blocking task's result.
    let mut m = guard;
    let ticket = random();
    let preview = json!({"free":free,"manifest":stage.manifest,"ticket":ticket});
    if stage.records.len() <= free {
        m.pending = Some((ticket.clone(), stage));
        expire(shared, ticket);
    }
    Ok(Json(preview))
}

#[tokio::main]
async fn main() -> Result<()> {
    let root = env::current_dir()?;
    let _lock = desktop::lock(&root)?;
    let defaults = cordn_server::config::load()?;
    let mut m = Manager {
        root: root.clone(),
        defaults: defaults.clone(),
        workers: HashMap::new(),
        pending: None,
        download: None,
    };
    if !root.join("instances.json").try_exists()? && root.join("identity.hex").try_exists()? {
        ensure!(
            !root.join("instances").exists(),
            "Existing instance data without registry"
        );
        m.add(
            "Coordinator 1".into(),
            Config {
                relay_urls: defaults.relay_urls,
                server_name: defaults.server_name,
                server_about: defaults.server_about,
                server_website: defaults.server_website,
                is_announced: defaults.is_announced,
                max_age_days: (defaults.max_age_ms / 86_400_000) as u32,
            },
            true,
        )?;
    }
    for item in m.list()? {
        if m.dir(&item.id).join("resume").exists() && m.start(&item.id).await.is_err() {
            eprintln!("Could not resume coordinator; check settings in the console.");
        }
    }
    let shared = Arc::new(Mutex::new(m));
    let socket = env::var_os("CORDN_WEB_SOCKET");
    let token = if socket.is_none() {
        let path = root.join("admin.token");
        if !path.try_exists()? {
            write(&path, random().as_bytes())?;
        }
        let key = fs::read_to_string(path)?;
        ensure!(
            key.len() == 64 && key.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid console key"
        );
        Some(key)
    } else {
        None
    };
    let api = Router::new()
        .route(
            "/status",
            get(|State(s): State<Shared>| async move {
                s.try_lock()
                    .map_err(|_| BUSY)?
                    .status()
                    .map(Json)
                    .map_err(|_| INVALID)
            }),
        )
        .route("/command", post(command))
        .route("/export", post(export))
        .route(
            "/inspect",
            post(inspect).layer(DefaultBodyLimit::max(17usize << 30)),
        )
        .route_layer(middleware::from_fn(move |req: Request, next: Next| {
            let allowed = req.headers().get("x-cordn").is_some_and(|h| h == "console")
                && token.as_ref().is_none_or(|key| {
                    req.headers()
                        .get("x-cordn-key")
                        .is_some_and(|h| bool::from(h.as_bytes().ct_eq(key.as_bytes())))
                });
            async move {
                if allowed {
                    next.run(req).await
                } else {
                    StatusCode::UNAUTHORIZED.into_response()
                }
            }
        }));
    let app=Router::new().nest("/api",api).route("/download",post(download))
        .route("/",get(||async{Html(include_str!("index.html"))}))
        .route("/console.css",get(||async{([("content-type","text/css")],include_str!("console.css"))}))
        .route("/console.js",get(||async{([("content-type","text/javascript")],include_str!("console.js"))}))
        .layer(middleware::from_fn(|req:Request,next:Next|async move {let mut res=next.run(req).await;
            for (k,v) in [("cache-control","no-store"),("content-security-policy","default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'; object-src 'none'"),("x-content-type-options","nosniff"),("referrer-policy","no-referrer")] {res.headers_mut().insert(k,v.parse().unwrap());}res
        })).with_state(shared.clone());
    let shutdown = async {
        let mut term =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
        tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
    };
    if let Some(path) = socket {
        let _ = fs::remove_file(&path);
        let listener = tokio::net::UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o660))?;
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown)
            .await?;
    } else {
        let listener = tokio::net::TcpListener::bind(
            env::var("CORDN_WEB_BIND").unwrap_or_else(|_| "127.0.0.1:8080".into()),
        )
        .await?;
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown)
            .await?;
    }
    let mut m = shared.lock().await;
    for id in m.workers.keys().cloned().collect::<Vec<_>>() {
        m.stop(&id).await;
    }
    Ok(())
}
