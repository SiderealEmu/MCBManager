mod config;
mod error;
mod fs;
mod importer;
mod json;
mod library;
mod models;
mod status;
mod updater;

use base64::Engine;
use config::{Config, ConnectionType};
use error::{AppError, AppResult};
use fs::{LocalFs, ServerFs, SftpFs, SftpSettings};
use library::World;
use models::{parse_version_str, Addon, PackType};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use status::PingResult;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Trace to stderr when MCB_DEBUG is set (used by the CI launch checks).
macro_rules! debug_log {
    ($($t:tt)*) => {
        if std::env::var_os("MCB_DEBUG").is_some() {
            eprintln!("[mcb] {}", format!($($t)*));
        }
    };
}

// ------------------------------------------------------------------ state ---

#[derive(Default)]
struct Cache {
    addons: Vec<Addon>,
    worlds: Vec<World>,
    warnings: Vec<String>,
    properties: BTreeMap<String, String>,
    server_found: bool,
    scanned: bool,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    /// unconfigured | missing | running | stopped
    pub state: String,
    pub ping: Option<PingResultView>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PingResultView {
    pub motd: String,
    pub version: String,
    pub players: i64,
    pub max_players: i64,
    pub level_name: String,
    pub gamemode: String,
    pub latency_ms: u64,
}

impl From<PingResult> for PingResultView {
    fn from(p: PingResult) -> Self {
        Self {
            motd: p.motd,
            version: p.version,
            players: p.players,
            max_players: p.max_players,
            level_name: p.level_name,
            gamemode: p.gamemode,
            latency_ms: p.latency_ms,
        }
    }
}

struct StatusCache {
    status: ServerStatus,
    checked: Option<Instant>,
}

#[derive(Default)]
struct DeleteQueue {
    queue: VecDeque<Addon>,
    states: HashMap<String, String>,
    worker_running: bool,
}

pub struct AppState {
    config: Mutex<Config>,
    fs: Mutex<Option<Box<dyn ServerFs>>>,
    cache: Mutex<Cache>,
    status: Mutex<StatusCache>,
    deletes: Mutex<DeleteQueue>,
    icons: Mutex<HashMap<String, Option<String>>>,
}

impl AppState {
    fn new() -> Self {
        Self {
            config: Mutex::new(Config::load()),
            fs: Mutex::new(None),
            cache: Mutex::new(Cache::default()),
            status: Mutex::new(StatusCache { status: ServerStatus::default(), checked: None }),
            deletes: Mutex::new(DeleteQueue::default()),
            icons: Mutex::new(HashMap::new()),
        }
    }

    fn build_fs(cfg: &Config) -> AppResult<Box<dyn ServerFs>> {
        if !cfg.is_configured() {
            return Err(AppError::not_configured());
        }
        Ok(match cfg.connection_type {
            ConnectionType::Local => Box::new(LocalFs::new(&cfg.server_path)),
            ConnectionType::Sftp => {
                debug_log!("reading the SFTP password from the credential store");
                let settings = sftp_settings(cfg, None);
                debug_log!("password read (empty: {})", settings.password.is_empty());
                Box::new(SftpFs::new(settings))
            }
        })
    }

    /// Run `f` with the server filesystem, connecting lazily.
    fn with_fs<T>(&self, f: impl FnOnce(&mut dyn ServerFs) -> AppResult<T>) -> AppResult<T> {
        let mut guard = self.fs.lock();
        if guard.is_none() {
            let cfg = self.config.lock().clone();
            *guard = Some(Self::build_fs(&cfg)?);
        }
        let result = f(guard.as_mut().expect("fs").as_mut());
        if let Err(e) = &result {
            if e.code.starts_with("sftp") {
                *guard = None; // force a fresh connection next time
            }
        }
        result
    }

    fn reset_connection(&self) {
        *self.fs.lock() = None;
        *self.cache.lock() = Cache::default();
        self.icons.lock().clear();
        self.status.lock().checked = None;
    }

    fn server_version(&self) -> Option<Vec<i64>> {
        let live = self.status.lock().status.ping.as_ref().and_then(|p| parse_version_str(&p.version));
        live.or_else(|| self.config.lock().last_known_server_version.as_deref().and_then(parse_version_str))
    }
}

fn sftp_settings(cfg: &Config, password: Option<String>) -> SftpSettings {
    SftpSettings {
        host: cfg.sftp_host.clone(),
        port: cfg.sftp_port,
        username: cfg.sftp_username.clone(),
        password: password.unwrap_or_else(|| cfg.sftp_password()),
        key_file: cfg.sftp_key_file.clone(),
        remote_path: cfg.sftp_remote_path.clone(),
        timeout_secs: cfg.sftp_timeout,
    }
}

/// Run blocking work off the async runtime.
async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppState, &AppHandle) -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        f(&st, &app)
    })
    .await
    .map_err(|e| AppError::msg(format!("Background task failed: {e}")))?
}

// --------------------------------------------------------------- snapshot ---

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    configured: bool,
    connection_type: ConnectionType,
    location: String,
    server_found: bool,
    addons: Vec<Addon>,
    worlds: Vec<World>,
    warnings: Vec<String>,
    properties: BTreeMap<String, String>,
    server_version: Option<String>,
    delete_states: HashMap<String, String>,
}

fn snapshot(st: &AppState) -> Snapshot {
    let cfg = st.config.lock().clone();
    let cache = st.cache.lock();
    Snapshot {
        configured: cfg.is_configured(),
        connection_type: cfg.connection_type.clone(),
        location: cfg.display_location(),
        server_found: cache.server_found,
        addons: cache.addons.clone(),
        worlds: cache.worlds.clone(),
        warnings: cache.warnings.clone(),
        properties: cache.properties.clone(),
        server_version: st.server_version().map(|v| models::version_string(&v)),
        delete_states: st.deletes.lock().states.clone(),
    }
}

fn full_scan(st: &AppState) -> AppResult<()> {
    let defaults: HashSet<String> = st.config.lock().default_pack_uuids.iter().cloned().collect();
    let version = st.server_version();
    let (result, props, found) = st.with_fs(|fs| {
        let r = library::scan(fs, &defaults, version.as_deref())?;
        let props = status::read_properties(fs);
        let found = match fs.local_path("") {
            Some(root) => {
                status::EXECUTABLES.iter().any(|e| root.join(e).exists()) || root.join("server.properties").exists()
            }
            None => fs.exists("server.properties") || fs.exists("behavior_packs") || fs.exists("resource_packs"),
        };
        Ok((r, props, found))
    })?;
    let mut cache = st.cache.lock();
    *cache = Cache {
        addons: result.addons,
        worlds: result.worlds,
        warnings: result.warnings,
        properties: props,
        server_found: found,
        scanned: true,
    };
    st.icons.lock().clear();
    Ok(())
}

/// Recompute flags that depend on config (defaults) without touching the server.
fn recompute_defaults(st: &AppState) {
    let defaults: HashSet<String> = st.config.lock().default_pack_uuids.iter().cloned().collect();
    for a in st.cache.lock().addons.iter_mut() {
        a.is_default = defaults.contains(&a.uuid);
    }
}

fn refresh_worlds(st: &AppState) -> AppResult<()> {
    let defaults: HashSet<String> = st.config.lock().default_pack_uuids.iter().cloned().collect();
    // World files are small; a full rescan keeps duplicate handling consistent.
    let version = st.server_version();
    let r = st.with_fs(|fs| library::scan(fs, &defaults, version.as_deref()))?;
    let mut cache = st.cache.lock();
    cache.addons = r.addons;
    cache.worlds = r.worlds;
    cache.warnings = r.warnings;
    Ok(())
}

fn find_addon(st: &AppState, id: &str) -> AppResult<Addon> {
    st.cache
        .lock()
        .addons
        .iter()
        .find(|a| a.id == id)
        .cloned()
        .ok_or_else(|| AppError::new("not_found", "That addon is no longer installed. Refresh and try again."))
}

// ----------------------------------------------------------------- status ---

fn compute_status(st: &AppState) -> ServerStatus {
    let cfg = st.config.lock().clone();
    if !cfg.is_configured() {
        return ServerStatus { state: "unconfigured".into(), ping: None, error: None };
    }
    let (port, found, scanned) = {
        let c = st.cache.lock();
        let port = c.properties.get("server-port").and_then(|p| p.parse().ok()).unwrap_or(19132u16);
        (port, c.server_found, c.scanned)
    };
    let timeout = if cfg.connection_type == ConnectionType::Local { 800 } else { 2500 };
    let ping = status::ping(&cfg.status_host(), port, Duration::from_millis(timeout));
    let process = cfg.connection_type == ConnectionType::Local && status::local_process_running();
    let (ping, error) = match ping {
        Ok(p) => (Some(PingResultView::from(p)), None),
        Err(e) => (None, Some(e)),
    };
    if let Some(p) = &ping {
        if !p.version.is_empty() {
            let mut c = st.config.lock();
            if c.last_known_server_version.as_deref() != Some(&p.version) {
                c.last_known_server_version = Some(p.version.clone());
                let _ = c.save();
            }
        }
    }
    let state = if ping.is_some() || process {
        "running"
    } else if scanned && !found {
        "missing"
    } else {
        "stopped"
    };
    ServerStatus { state: state.into(), ping, error }
}

fn current_status(st: &AppState, max_age: Duration) -> ServerStatus {
    {
        let s = st.status.lock();
        if s.checked.is_some_and(|t| t.elapsed() < max_age) {
            return s.status.clone();
        }
    }
    let fresh = compute_status(st);
    let mut s = st.status.lock();
    s.status = fresh.clone();
    s.checked = Some(Instant::now());
    fresh
}

fn ensure_stopped(st: &AppState) -> AppResult<()> {
    if current_status(st, Duration::from_secs(3)).state == "running" {
        return Err(AppError::server_running());
    }
    Ok(())
}

fn start_status_loop(app: AppHandle) {
    std::thread::spawn(move || loop {
        let st = app.state::<AppState>();
        let prev = st.status.lock().status.clone();
        let next = current_status(&st, Duration::from_millis(0));
        if next != prev {
            let _ = app.emit("status", &next);
        }
        std::thread::sleep(Duration::from_secs(5));
    });
}

// --------------------------------------------------------------- commands ---

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SettingsView {
    connection_type: ConnectionType,
    server_path: String,
    sftp_host: String,
    sftp_port: u16,
    sftp_username: String,
    sftp_has_password: bool,
    sftp_key_file: String,
    sftp_remote_path: String,
    sftp_timeout: u64,
    sftp_status_host: String,
    theme: String,
    auto_enable_after_import: bool,
    check_for_updates: bool,
    default_packs_detected: bool,
    default_pack_uuids: Vec<String>,
    configured: bool,
    location: String,
    config_path: String,
}

fn settings_view(cfg: &Config) -> SettingsView {
    SettingsView {
        connection_type: cfg.connection_type.clone(),
        server_path: cfg.server_path.clone(),
        sftp_host: cfg.sftp_host.clone(),
        sftp_port: cfg.sftp_port,
        sftp_username: cfg.sftp_username.clone(),
        sftp_has_password: !cfg.sftp_password().is_empty(),
        sftp_key_file: cfg.sftp_key_file.clone(),
        sftp_remote_path: cfg.sftp_remote_path.clone(),
        sftp_timeout: cfg.sftp_timeout,
        sftp_status_host: cfg.sftp_status_host.clone(),
        theme: cfg.theme.clone(),
        auto_enable_after_import: cfg.auto_enable_after_import,
        check_for_updates: cfg.check_for_updates,
        default_packs_detected: cfg.default_packs_detected,
        default_pack_uuids: cfg.default_pack_uuids.clone(),
        configured: cfg.is_configured(),
        location: cfg.display_location(),
        config_path: config::config_dir().join("config.json").display().to_string(),
    }
}

#[tauri::command]
fn get_settings(st: tauri::State<AppState>) -> SettingsView {
    settings_view(&st.config.lock())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsPatch {
    theme: Option<String>,
    auto_enable_after_import: Option<bool>,
    check_for_updates: Option<bool>,
    default_packs_detected: Option<bool>,
}

#[tauri::command]
fn update_settings(st: tauri::State<AppState>, patch: SettingsPatch) -> AppResult<SettingsView> {
    let mut cfg = st.config.lock();
    if let Some(t) = patch.theme {
        cfg.theme = t;
    }
    if let Some(v) = patch.auto_enable_after_import {
        cfg.auto_enable_after_import = v;
    }
    if let Some(v) = patch.check_for_updates {
        cfg.check_for_updates = v;
    }
    if let Some(v) = patch.default_packs_detected {
        cfg.default_packs_detected = v;
    }
    cfg.save()?;
    Ok(settings_view(&cfg))
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ConnectionInput {
    connection_type: ConnectionType,
    server_path: String,
    sftp_host: String,
    sftp_port: u16,
    sftp_username: String,
    /// None keeps the stored password.
    sftp_password: Option<String>,
    sftp_key_file: String,
    sftp_remote_path: String,
    sftp_timeout: u64,
    sftp_status_host: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ConnectionCheck {
    looks_like_server: bool,
    message: String,
}

fn apply_connection(cfg: &mut Config, input: &ConnectionInput) {
    cfg.connection_type = input.connection_type.clone();
    cfg.server_path = input.server_path.trim().to_string();
    cfg.sftp_host = input.sftp_host.trim().to_string();
    cfg.sftp_port = input.sftp_port.max(1);
    cfg.sftp_username = input.sftp_username.trim().to_string();
    cfg.sftp_key_file = input.sftp_key_file.trim().to_string();
    cfg.sftp_remote_path = input.sftp_remote_path.trim().to_string();
    cfg.sftp_timeout = input.sftp_timeout.clamp(3, 60);
    cfg.sftp_status_host = input.sftp_status_host.trim().to_string();
}

fn check_connection(input: &ConnectionInput, stored_password: String) -> AppResult<ConnectionCheck> {
    let mut cfg = Config::default();
    apply_connection(&mut cfg, input);
    let mut fs: Box<dyn ServerFs> = match input.connection_type {
        ConnectionType::Local => {
            let p = PathBuf::from(cfg.server_path.trim());
            if cfg.server_path.is_empty() {
                return Err(AppError::new("invalid", "Choose your server folder."));
            }
            if !p.exists() {
                return Err(AppError::new("invalid", "That folder does not exist."));
            }
            if !p.is_dir() {
                return Err(AppError::new("invalid", "Choose a folder, not a file."));
            }
            Box::new(LocalFs::new(p))
        }
        ConnectionType::Sftp => {
            let settings = sftp_settings(&cfg, Some(input.sftp_password.clone().unwrap_or(stored_password)));
            fs::test_sftp(&settings)?;
            Box::new(SftpFs::new(settings))
        }
    };
    let looks = ["server.properties", "behavior_packs", "resource_packs", "worlds"].iter().any(|p| fs.exists(p));
    Ok(ConnectionCheck {
        looks_like_server: looks,
        message: if looks {
            "Connected. This looks like a Bedrock server folder.".into()
        } else {
            "Connected, but no server.properties, behavior_packs, resource_packs or worlds were found here.".into()
        },
    })
}

#[tauri::command]
async fn test_connection(app: AppHandle, input: ConnectionInput) -> AppResult<ConnectionCheck> {
    blocking(app, move |st, _| {
        let stored = st.config.lock().sftp_password();
        check_connection(&input, stored)
    })
    .await
}

#[tauri::command]
async fn save_connection(app: AppHandle, input: ConnectionInput) -> AppResult<SettingsView> {
    blocking(app, move |st, _| {
        {
            let mut cfg = st.config.lock();
            let changed_server = cfg.connection_type != input.connection_type
                || cfg.server_path != input.server_path.trim()
                || cfg.sftp_host != input.sftp_host.trim()
                || cfg.sftp_remote_path != input.sftp_remote_path.trim();
            apply_connection(&mut cfg, &input);
            if let Some(pw) = &input.sftp_password {
                cfg.set_sftp_password(pw);
            }
            if changed_server {
                cfg.last_known_server_version = None;
            }
            cfg.save()?;
        }
        st.reset_connection();
        Ok(settings_view(&st.config.lock()))
    })
    .await
}

#[tauri::command]
async fn refresh_library(app: AppHandle) -> AppResult<Snapshot> {
    blocking(app, |st, app| {
        debug_log!("refresh_library (configured: {})", st.config.lock().is_configured());
        if !st.config.lock().is_configured() {
            return Ok(snapshot(st));
        }
        if let Err(e) = full_scan(st) {
            debug_log!("scan failed: {} ({})", e.message, e.code);
            return Err(e);
        }
        debug_log!("scan done: {} addons", st.cache.lock().addons.len());
        let status = current_status(st, Duration::from_millis(0));
        let _ = app.emit("status", &status);
        Ok(snapshot(st))
    })
    .await
}

#[tauri::command]
async fn set_addon_enabled(app: AppHandle, world: String, id: String, enabled: bool) -> AppResult<Snapshot> {
    blocking(app, move |st, _| {
        ensure_stopped(st)?;
        let addon = find_addon(st, &id)?;
        if enabled && !addon.missing_dependencies.is_empty() {
            return Err(AppError::new(
                "missing_dependencies",
                format!(
                    "\"{}\" needs {} pack(s) that aren't installed. Install its dependencies first.",
                    addon.name,
                    addon.missing_dependencies.len()
                ),
            ));
        }
        st.with_fs(|fs| library::set_enabled(fs, &world, &addon, enabled))?;
        refresh_worlds(st)?;
        Ok(snapshot(st))
    })
    .await
}

#[tauri::command]
async fn set_addon_subpack(app: AppHandle, world: String, id: String, subpack: Option<String>) -> AppResult<Snapshot> {
    blocking(app, move |st, _| {
        ensure_stopped(st)?;
        let addon = find_addon(st, &id)?;
        st.with_fs(|fs| library::set_subpack(fs, &world, &addon, subpack.as_deref()))?;
        refresh_worlds(st)?;
        Ok(snapshot(st))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BulkResult {
    snapshot: Snapshot,
    changed: usize,
    skipped: Vec<String>,
}

#[tauri::command]
async fn bulk_set_enabled(app: AppHandle, world: String, ids: Vec<String>, enabled: bool) -> AppResult<BulkResult> {
    blocking(app, move |st, _| {
        ensure_stopped(st)?;
        let mut changed = 0;
        let mut skipped = Vec::new();
        for id in ids {
            let Ok(addon) = find_addon(st, &id) else { continue };
            if enabled && !addon.missing_dependencies.is_empty() {
                skipped.push(format!("{} (missing dependencies)", addon.name));
                continue;
            }
            match st.with_fs(|fs| library::set_enabled(fs, &world, &addon, enabled)) {
                Ok(()) => changed += 1,
                Err(e) => skipped.push(format!("{} ({})", addon.name, e.message)),
            }
        }
        refresh_worlds(st)?;
        Ok(BulkResult { snapshot: snapshot(st), changed, skipped })
    })
    .await
}

#[tauri::command]
async fn reorder_addons(app: AppHandle, world: String, pack_type: PackType, order: Vec<String>) -> AppResult<Snapshot> {
    blocking(app, move |st, _| {
        ensure_stopped(st)?;
        st.with_fs(|fs| library::reorder(fs, &world, pack_type, &order))?;
        refresh_worlds(st)?;
        Ok(snapshot(st))
    })
    .await
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DeleteEvent {
    id: String,
    state: Option<String>,
    error: Option<String>,
}

#[tauri::command]
async fn delete_addons(app: AppHandle, ids: Vec<String>) -> AppResult<usize> {
    blocking(app, move |st, app| {
        ensure_stopped(st)?;
        let mut queued = 0;
        let start_worker;
        {
            let addons: Vec<Addon> = ids.iter().filter_map(|id| find_addon(st, id).ok()).collect();
            let mut q = st.deletes.lock();
            for a in addons {
                if q.states.contains_key(&a.id) {
                    continue;
                }
                q.states.insert(a.id.clone(), "queued".into());
                let _ = app.emit("delete-state", DeleteEvent { id: a.id.clone(), state: Some("queued".into()), error: None });
                q.queue.push_back(a);
                queued += 1;
            }
            start_worker = !q.worker_running && !q.queue.is_empty();
            if start_worker {
                q.worker_running = true;
            }
        }
        if start_worker {
            let app = app.clone();
            std::thread::spawn(move || delete_worker(app));
        }
        Ok(queued)
    })
    .await
}

fn delete_worker(app: AppHandle) {
    let st = app.state::<AppState>();
    loop {
        let next = {
            let mut q = st.deletes.lock();
            match q.queue.pop_front() {
                Some(a) => {
                    q.states.insert(a.id.clone(), "deleting".into());
                    Some(a)
                }
                None => {
                    q.worker_running = false;
                    None
                }
            }
        };
        let Some(addon) = next else { break };
        let _ = app.emit("delete-state", DeleteEvent { id: addon.id.clone(), state: Some("deleting".into()), error: None });
        let result = st.with_fs(|fs| {
            // Remove from every world first so no world references a missing pack.
            let ids: HashSet<String> = [addon.uuid.clone()].into_iter().collect();
            if addon.duplicate_of.is_none() {
                for w in library::world_names(fs)? {
                    library::remove_ids(fs, &w, addon.pack_type, &ids)?;
                }
            }
            fs.delete_tree(&addon.path)
        });
        st.deletes.lock().states.remove(&addon.id);
        let error = result.err().map(|e| e.message);
        let _ = app.emit("delete-state", DeleteEvent { id: addon.id.clone(), state: None, error });
        if full_scan(&st).is_ok() {
            let _ = app.emit("library", snapshot(&st));
        }
    }
}

#[tauri::command]
async fn get_icon(app: AppHandle, path: String) -> AppResult<Option<String>> {
    blocking(app, move |st, _| {
        if let Some(hit) = st.icons.lock().get(&path) {
            return Ok(hit.clone());
        }
        let data = st.with_fs(|fs| fs.read(&path)).ok().map(|bytes| {
            let mime = if path.to_lowercase().ends_with(".png") { "image/png" } else { "image/jpeg" };
            format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
        });
        st.icons.lock().insert(path, data.clone());
        Ok(data)
    })
    .await
}

#[tauri::command]
fn set_default_packs(st: tauri::State<AppState>, uuids: Vec<String>, is_default: bool) -> AppResult<Snapshot> {
    {
        let mut cfg = st.config.lock();
        for u in uuids {
            let present = cfg.default_pack_uuids.contains(&u);
            if is_default && !present {
                cfg.default_pack_uuids.push(u);
            } else if !is_default && present {
                cfg.default_pack_uuids.retain(|x| x != &u);
            }
        }
        cfg.default_packs_detected = true;
        cfg.save()?;
    }
    recompute_defaults(&st);
    Ok(snapshot(&st))
}

#[tauri::command]
fn mark_all_current_default(st: tauri::State<AppState>) -> AppResult<Snapshot> {
    let uuids: Vec<String> = {
        let cache = st.cache.lock();
        let mut seen = HashSet::new();
        cache.addons.iter().filter(|a| !a.development && seen.insert(a.uuid.clone())).map(|a| a.uuid.clone()).collect()
    };
    {
        let mut cfg = st.config.lock();
        cfg.default_pack_uuids = uuids;
        cfg.default_packs_detected = true;
        cfg.save()?;
    }
    recompute_defaults(&st);
    Ok(snapshot(&st))
}

#[tauri::command]
fn reset_default_detection(st: tauri::State<AppState>) -> AppResult<Snapshot> {
    {
        let mut cfg = st.config.lock();
        cfg.default_pack_uuids.clear();
        cfg.default_packs_detected = false;
        cfg.save()?;
    }
    recompute_defaults(&st);
    Ok(snapshot(&st))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportOutcome {
    report: importer::ImportReport,
    snapshot: Snapshot,
    auto_enabled: usize,
}

#[tauri::command]
async fn import_addons(
    app: AppHandle,
    paths: Vec<String>,
    to_development: bool,
    world: Option<String>,
) -> AppResult<ImportOutcome> {
    blocking(app, move |st, app| {
        ensure_stopped(st)?;
        if !st.cache.lock().scanned {
            full_scan(st)?;
        }
        let installed = st.cache.lock().addons.clone();
        let emitter = app.clone();
        let emit = move |ev: importer::ImportEvent| {
            let _ = emitter.emit("import-progress", ev);
        };
        let ctx = importer::ImportContext {
            to_development,
            server_version: st.server_version(),
            installed,
            emit: &emit,
        };
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let report = st.with_fs(|fs| Ok(importer::import_paths(fs, &paths, &ctx)))?;
        full_scan(st)?;

        let mut auto_enabled = 0;
        let auto = st.config.lock().auto_enable_after_import;
        if let (true, Some(world)) = (auto, world.filter(|w| !w.is_empty())) {
            for pack in &report.imported {
                let addon = st.cache.lock().addons.iter().find(|a| a.path == pack.path).cloned();
                if let Some(a) = addon {
                    if a.missing_dependencies.is_empty()
                        && a.duplicate_of.is_none()
                        && st.with_fs(|fs| library::set_enabled(fs, &world, &a, true)).is_ok()
                    {
                        auto_enabled += 1;
                    }
                }
            }
            if auto_enabled > 0 {
                refresh_worlds(st)?;
            }
        }
        Ok(ImportOutcome { report, snapshot: snapshot(st), auto_enabled })
    })
    .await
}

#[tauri::command]
async fn get_status(app: AppHandle, force: bool) -> AppResult<ServerStatus> {
    blocking(app, move |st, _| Ok(current_status(st, if force { Duration::ZERO } else { Duration::from_secs(5) })))
        .await
}

#[tauri::command]
async fn check_updates(app: AppHandle) -> AppResult<updater::UpdateInfo> {
    let version = app.package_info().version.to_string();
    tauri::async_runtime::spawn_blocking(move || updater::check(&version))
        .await
        .map_err(|e| AppError::msg(e.to_string()))?
        .map_err(|e| AppError::new("update", format!("Couldn't check for updates: {e}")))
}

/// Opens the addon's folder locally; for SFTP returns the remote path to copy.
#[tauri::command]
async fn reveal_addon(app: AppHandle, id: String) -> AppResult<Option<String>> {
    blocking(app, move |st, app| {
        let addon = find_addon(st, &id)?;
        let (local, display) = st.with_fs(|fs| Ok((fs.local_path(&addon.path), fs.display_path(&addon.path))))?;
        match local {
            Some(p) => {
                use tauri_plugin_opener::OpenerExt;
                app.opener()
                    .open_path(p.display().to_string(), None::<&str>)
                    .map_err(|e| AppError::msg(format!("Couldn't open folder: {e}")))?;
                Ok(None)
            }
            None => Ok(Some(display)),
        }
    })
    .await
}

#[tauri::command]
fn open_url(app: AppHandle, url: String) -> AppResult<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(AppError::msg("Only web links can be opened."));
    }
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_url(url, None::<&str>).map_err(|e| AppError::msg(e.to_string()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::new())
        .setup(|app| {
            debug_log!("setup; config configured: {}", app.state::<AppState>().config.lock().is_configured());
            start_status_loop(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            test_connection,
            save_connection,
            refresh_library,
            set_addon_enabled,
            set_addon_subpack,
            bulk_set_enabled,
            reorder_addons,
            delete_addons,
            get_icon,
            set_default_packs,
            mark_all_current_default,
            reset_default_detection,
            import_addons,
            get_status,
            check_updates,
            reveal_addon,
            open_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MCBManager");
}
