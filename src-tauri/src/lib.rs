//! Desktop shell: wires the proxy engine to the window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use proxyx_core::model::{Event, WsMessage};
use proxyx_core::view::BodyView;
use proxyx_core::{Detail, Engine, Rule, SendSpec, Settings, Summary, export, system, view};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{Manager, RunEvent, State};
use tauri_plugin_dialog::DialogExt;

/// How long session updates are gathered before one message goes to the UI.
const BATCH_WINDOW: Duration = Duration::from_millis(24);

struct App {
    engine: Engine,
    config_dir: PathBuf,
    rules: Mutex<Vec<Rule>>,
    listen_error: Mutex<Option<String>>,
    /// We turned the system proxy on, so we turn it off on exit.
    owns_system_proxy: AtomicBool,
}

#[derive(Default, Serialize)]
struct Batch {
    upserts: Vec<Summary>,
    removed: Vec<u64>,
    cleared: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    listening: bool,
    port: u16,
    lan_ip: Option<String>,
    recording: bool,
    system_proxy: bool,
    cert_trusted: bool,
    cert_path: String,
    error: Option<String>,
}

type CmdResult<T> = Result<T, String>;

// Messages starting with `@` are codes the interface translates; anything
// else is shown as it is.
const SESSION_GONE: &str = "@sessionGone";
const NOT_LISTENING: &str = "@notListening";

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn load<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save<T: Serialize>(path: &Path, value: &T) -> CmdResult<()> {
    let json = serde_json::to_vec_pretty(value).map_err(err)?;
    std::fs::write(path, json).map_err(err)
}

async fn start_listener(app: &App) {
    let result = app.engine.start().await;
    *app.listen_error.lock() = result.err().map(|e| e.to_string());
}

#[tauri::command]
fn subscribe(app: State<'_, App>, channel: Channel<Batch>) {
    let mut rx = app.engine.store().subscribe();
    let _ = channel.send(Batch {
        upserts: app.engine.store().summaries(),
        cleared: true,
        ..Batch::default()
    });
    tauri::async_runtime::spawn(async move {
        while let Some(first) = rx.recv().await {
            // Gather a window's worth of events, keeping only the latest
            // summary per session, so a burst costs one IPC message.
            tokio::time::sleep(BATCH_WINDOW).await;
            let mut batch = Batch::default();
            let mut index: HashMap<u64, usize> = HashMap::new();
            let mut next = Some(first);
            while let Some(event) = next {
                match event {
                    Event::Upsert(s) => match index.get(&s.id) {
                        Some(&i) => batch.upserts[i] = s,
                        None => {
                            index.insert(s.id, batch.upserts.len());
                            batch.upserts.push(s);
                        }
                    },
                    Event::Removed(ids) => batch.removed.extend(ids),
                    Event::Cleared => {
                        batch = Batch {
                            cleared: true,
                            ..Batch::default()
                        };
                        index.clear();
                    }
                }
                next = if batch.upserts.len() < 20_000 { rx.try_recv().ok() } else { None };
            }
            if channel.send(batch).is_err() {
                break;
            }
        }
    });
}

#[tauri::command]
async fn status(app: State<'_, App>) -> CmdResult<Status> {
    let engine = app.engine.clone();
    let addr = engine.listen_addr();
    let port = addr.map(|a| a.port()).unwrap_or(engine.settings().port);
    let cert = engine.ca().cert_path().to_owned();
    let cert_path = cert.to_string_lossy().into_owned();
    // These shell out to system tools; keep them off the async workers.
    let (system_proxy, cert_trusted) = tokio::task::spawn_blocking(move || {
        (system::system_proxy_enabled(port), system::cert_trusted(&cert))
    })
    .await
    .map_err(err)?;
    Ok(Status {
        listening: addr.is_some(),
        port,
        lan_ip: proxyx_core::util::local_ip().map(|ip| ip.to_string()),
        recording: engine.store().recording(),
        system_proxy,
        cert_trusted,
        cert_path,
        error: app.listen_error.lock().clone(),
    })
}

#[tauri::command]
fn detail(app: State<'_, App>, id: u64) -> Option<Detail> {
    app.engine.store().get(id, |s| s.detail())
}

#[tauri::command]
async fn body(app: State<'_, App>, id: u64, side: String) -> CmdResult<BodyView> {
    let engine = app.engine.clone();
    // Decompression and base64 of large bodies is CPU work.
    tokio::task::spawn_blocking(move || {
        engine
            .store()
            .get(id, |s| {
                if side == "req" {
                    (s.req_body.clone(), s.req_headers.clone())
                } else {
                    (s.res_body.clone(), s.res_headers.clone())
                }
            })
            .map(|(b, h)| view::body_view(&b, &h))
            .ok_or_else(|| SESSION_GONE.to_owned())
    })
    .await
    .map_err(err)?
}

#[tauri::command]
fn ws_messages(app: State<'_, App>, id: u64, from: usize) -> Vec<WsMessage> {
    app.engine
        .store()
        .get(id, |s| s.ws.get(from..).map(<[_]>::to_vec).unwrap_or_default())
        .unwrap_or_default()
}

#[tauri::command]
fn clear(app: State<'_, App>) {
    app.engine.store().clear();
}

#[tauri::command]
fn remove(app: State<'_, App>, ids: Vec<u64>) {
    app.engine.store().remove(&ids);
}

#[tauri::command]
fn set_recording(app: State<'_, App>, on: bool) {
    app.engine.store().set_recording(on);
}

#[tauri::command]
fn get_settings(app: State<'_, App>) -> Settings {
    (*app.engine.settings()).clone()
}

#[tauri::command]
async fn set_settings(app: State<'_, App>, settings: Settings) -> CmdResult<()> {
    let old = app.engine.settings();
    let rebind = old.port != settings.port || old.allow_lan != settings.allow_lan;
    save(&app.config_dir.join("settings.json"), &settings)?;
    app.engine.set_settings(settings);
    if rebind || app.engine.listen_addr().is_none() {
        let had_proxy = app.owns_system_proxy.load(Ordering::Relaxed);
        start_listener(&app).await;
        // Keep the system pointed at the new port.
        if had_proxy && let Some(addr) = app.engine.listen_addr() {
            let _ = tokio::task::spawn_blocking(move || system::set_system_proxy(Some(addr.port()))).await;
        }
    }
    match app.listen_error.lock().clone() {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[tauri::command]
fn get_rules(app: State<'_, App>) -> Vec<Rule> {
    app.rules.lock().clone()
}

#[tauri::command]
fn set_rules(app: State<'_, App>, rules: Vec<Rule>) -> CmdResult<()> {
    for r in &rules {
        if r.enabled && !r.pattern.trim().is_empty() {
            proxyx_core::rules::compile_pattern(&r.pattern)
                .map_err(|e| format!("@rulePattern|{}|{e}", r.name.replace('|', "/")))?;
        }
    }
    save(&app.config_dir.join("rules.json"), &rules)?;
    app.engine.set_rules(rules.clone());
    *app.rules.lock() = rules;
    Ok(())
}

#[tauri::command]
async fn set_system_proxy(app: State<'_, App>, on: bool) -> CmdResult<()> {
    let port = if on {
        Some(
            app.engine
                .listen_addr()
                .ok_or(NOT_LISTENING)?
                .port(),
        )
    } else {
        None
    };
    tokio::task::spawn_blocking(move || system::set_system_proxy(port))
        .await
        .map_err(err)?
        .map_err(err)?;
    app.owns_system_proxy.store(on, Ordering::Relaxed);
    Ok(())
}

#[tauri::command]
async fn trust_cert(app: State<'_, App>) -> CmdResult<()> {
    let cert = app.engine.ca().cert_path().to_owned();
    tokio::task::spawn_blocking(move || system::trust_cert(&cert))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
async fn export_cert(handle: tauri::AppHandle, app: State<'_, App>) -> CmdResult<bool> {
    let pem = app.engine.ca().cert_pem().to_owned();
    let Some(path) = handle
        .dialog()
        .file()
        .set_file_name("proxyx-ca.pem")
        .blocking_save_file()
    else {
        return Ok(false);
    };
    std::fs::write(path.into_path().map_err(err)?, pem).map_err(err)?;
    Ok(true)
}

#[tauri::command]
fn curl(app: State<'_, App>, id: u64) -> CmdResult<String> {
    app.engine
        .store()
        .get(id, export::curl)
        .ok_or_else(|| SESSION_GONE.to_owned())
}

#[tauri::command]
async fn export_har(handle: tauri::AppHandle, app: State<'_, App>, ids: Vec<u64>) -> CmdResult<usize> {
    let Some(path) = handle
        .dialog()
        .file()
        .set_file_name("proxyx.har")
        .add_filter("HTTP Archive", &["har"])
        .blocking_save_file()
    else {
        return Ok(0);
    };
    let path = path.into_path().map_err(err)?;
    let engine = app.engine.clone();
    tokio::task::spawn_blocking(move || {
        let sessions: Vec<_> = ids
            .iter()
            .filter_map(|id| engine.store().get(*id, |s| s.clone()))
            .collect();
        let har = export::har(sessions.iter());
        let count = har["log"]["entries"].as_array().map_or(0, Vec::len);
        std::fs::write(path, serde_json::to_vec(&har).map_err(err)?).map_err(err)?;
        Ok(count)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
fn replay(app: State<'_, App>, id: u64) -> CmdResult<u64> {
    app.engine.replay(id).map_err(err)
}

#[tauri::command]
fn send(app: State<'_, App>, spec: SendSpec) -> CmdResult<u64> {
    app.engine.send(spec).map_err(err)
}

/// Put the system proxy back before the app goes away for an update: the
/// Windows installer ends the process without a normal exit.
#[tauri::command]
async fn prepare_exit(app: State<'_, App>) -> CmdResult<()> {
    if app.owns_system_proxy.swap(false, Ordering::Relaxed) {
        tokio::task::spawn_blocking(|| system::set_system_proxy(None))
            .await
            .map_err(err)?
            .map_err(err)?;
    }
    Ok(())
}

#[tauri::command]
fn restart(handle: tauri::AppHandle) {
    handle.restart();
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&config_dir)?;
            let settings: Settings = load(&config_dir.join("settings.json"));
            let rules: Vec<Rule> = load(&config_dir.join("rules.json"));
            let engine = Engine::new(&data_dir, settings)?;
            engine.set_rules(rules.clone());
            let state = App {
                engine,
                config_dir,
                rules: Mutex::new(rules),
                listen_error: Mutex::new(None),
                owns_system_proxy: AtomicBool::new(false),
            };
            tauri::async_runtime::block_on(start_listener(&state));
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            subscribe,
            status,
            detail,
            body,
            ws_messages,
            clear,
            remove,
            set_recording,
            get_settings,
            set_settings,
            get_rules,
            set_rules,
            set_system_proxy,
            trust_cert,
            export_cert,
            curl,
            export_har,
            replay,
            send,
            prepare_exit,
            restart
        ])
        .build(tauri::generate_context!())
        .expect("failed to start ProxyX");

    app.run(|handle, event| {
        if let RunEvent::Exit = event {
            let state = handle.state::<App>();
            state.engine.stop();
            // Never leave the machine pointed at a proxy that is gone.
            if state.owns_system_proxy.swap(false, Ordering::Relaxed) {
                let _ = system::set_system_proxy(None);
            }
        }
    });
}
