use anyhow::{anyhow, bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, Manager};
mod crypto;
mod library;
mod media;
mod td;
mod transfer;
mod update;
use crypto::*;
use library::*;
use transfer::*;
fn disk_usage(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if meta.is_file() {
        return meta.blocks() * 512;
    }
    if !meta.is_dir() {
        return 0;
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|item| disk_usage(&item.path()))
        .sum()
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn num(v: &Value) -> i64 {
    v.as_i64().unwrap_or_default()
}
fn store(path: &Path, key: &Key, data: &impl Serialize) -> Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    temp.write_all(&seal(key, &serde_json::to_vec(data)?))?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}
struct Core {
    root: PathBuf,
    key: Key,
    td: td::Td,
    drive: RwLock<Drive>,
    cache: Mutex<media::Cache>,
    change: Mutex<()>,
    lanes: [Mutex<()>; 16],
    thumbnails: media::Thumbnails,
    player: Mutex<media::Playback>,
    scanned: AtomicU64,
    queue: Mutex<Vec<Job>>,
    uploading: Mutex<std::collections::HashSet<(i64, String)>>,
    profiles: Mutex<Vec<Backup>>,
    settings: Mutex<Value>,
    dropped: Mutex<Vec<PathBuf>>,
    _lock: fs::File,
}
impl Core {
    fn init(root: PathBuf, lib: PathBuf) -> Result<Arc<Self>> {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        fs::create_dir_all(&root)?;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        let lock = fs::File::create(root.join("app.lock"))?;
        // Launch Services may start the new process just before the old one exits.
        for attempt in 0..=40 {
            match fs2::FileExt::try_lock_exclusive(&lock) {
                Ok(()) => break,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && attempt < 40 => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(e).context("Another TeleDrive instance is active"),
            }
        }
        let path = root.join("device.key");
        if !path.exists() {
            fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&path)?
                .write_all(&random::<32>())?;
        }
        let key: Key = fs::read(path)?[..].try_into()?;
        let cache = media::Cache::new(&root.join("previews.sqlite"), key)?;
        let td = td::Td::new(&lib)?;
        let read = |name: &str| -> Result<Value> {
            Ok(serde_json::from_slice(&open(
                &key,
                &fs::read(root.join(name))?,
            )?)?)
        };
        let settings = read("preferences")
            .unwrap_or_else(|_| json!({"gb":5,"days":7,"parallel":2,"exit":false}));
        if let Ok(creds) = read("credentials") {
            td.configure(&root, &creds, &key)?
        }
        let mut queue: Vec<Job> = serde_json::from_value(read("jobs").unwrap_or(json!([])))?;
        for j in &mut queue {
            if matches!(j.state.as_str(), "Running" | "Pending") {
                j.state = "Paused".into();
                j.action.clear();
            }
        }
        let profiles = serde_json::from_value(read("backups").unwrap_or(json!([])))?;
        let core = Arc::new(Self {
            root,
            key,
            cache: Mutex::new(cache),
            td,
            drive: Default::default(),
            change: Default::default(),
            lanes: Default::default(),
            thumbnails: Default::default(),
            player: Default::default(),
            scanned: Default::default(),
            queue: Mutex::new(queue),
            uploading: Default::default(),
            profiles: Mutex::new(profiles),
            settings: Mutex::new(settings),
            dropped: Default::default(),
            _lock: lock,
        });
        Ok(core)
    }
    fn save_drive(&self, d: &Drive) -> Result<()> {
        store(&self.root.join(format!("{}.index", d.chat)), &self.key, d)
    }
    fn load_drive(&self, chat: i64) -> Result<Drive> {
        Ok(serde_json::from_slice(&open(
            &self.key,
            &fs::read(self.root.join(format!("{chat}.index")))?,
        )?)?)
    }
    fn entry(&self, chat: i64, id: i64) -> Result<Entry> {
        let d = self.drive.read().unwrap();
        ensure!(d.chat == chat, "Wrong drive");
        d.files.get(&id).cloned().context("File not in index")
    }
    fn cleanup(&self, clear: bool) -> Result<()> {
        if clear {
            self.player.lock().unwrap().clear_memory();
        }
        let settings = self.settings.lock().unwrap().clone();
        let days = num(&settings["days"]).clamp(1, 365) as u64;
        let size = num(&settings["gb"]).clamp(1, 100) as u64 * 1024 * CHUNK;
        self.cache
            .lock()
            .unwrap()
            .clean(if clear { 0 } else { size }, days)?;
        if self.td.ready() && (clear || !self.player.lock().unwrap().busy()) {
            let _=self.td.call(json!({"@type":"optimizeStorage","size":0,"ttl":if clear{0}else{120},"count":0,"immunity_delay":if clear{0}else{60}}));
        }
        Ok(())
    }
    fn api(self: &Arc<Self>, op: &str, p: Value) -> Result<Value> {
        let chat = num(&p["chat"]);
        match op {
            "cancelThumbnail" => {
                self.thumbnails.cancel(num(&p["ticket"]));
                Ok(Value::Null)
            }
            "shown" => {
                if UI_READY.load(Ordering::Relaxed) == 2 {
                    if p["decoded"] != true {
                        return Ok(json!({
                            "testDrive": self.drive.read().unwrap().ui(),
                            "testSeek": std::env::args().any(|v| v == "--seek-test")
                        }));
                    }
                    if p["video"].is_object() {
                        println!("Native video decoded {}", p["video"]);
                    } else {
                        println!("Native thumbnail decoded");
                    }
                }
                UI_READY.store(1, Ordering::Relaxed);
                Ok(Value::Null)
            }
            "telegramPortal" => {
                use objc2_app_kit::NSWorkspace;
                use objc2_foundation::{NSString, NSURL};
                // Only this fixed URL can be opened. Never pass credentials to the browser.
                let url = NSURL::URLWithString(&NSString::from_str("https://my.telegram.org/apps"))
                    .context("Invalid Telegram portal URL")?;
                ensure!(
                    NSWorkspace::sharedWorkspace().openURL(&url),
                    "Cannot open browser"
                );
                Ok(Value::Null)
            }
            "auth" => self.td.refresh_auth(),
            "myProfile" => self.td.my_profile(),
            "playback" => self.playback(
                chat,
                num(&p["id"]),
                p["enabled"] == true,
                p["closing"] == true,
            ),
            "streamStats" => self.stream_stats(chat, num(&p["id"]), num(&p["ahead"])),
            "warmPhotos" => self.warm_photos(chat, &p["ids"]),
            "cachedFiles" => self.cached_files(chat),
            "diskUsage" => Ok(json!({
                "telegram": disk_usage(&self.root.join("td-cache")),
                "previews": (["previews.sqlite","previews.sqlite-wal","previews.sqlite-shm"].iter().map(|name|disk_usage(&self.root.join(name))).sum::<u64>())
            })),
            "leaveQr" => {
                let creds: Value = serde_json::from_slice(&open(
                    &self.key,
                    &fs::read(self.root.join("credentials"))?,
                )?)?;
                self.td.leave_qr(&self.root, &creds, &self.key, false)?;
                self.td.refresh_auth()
            }
            "resend" => {
                let a = self.td.refresh_auth()?;
                ensure!(
                    a["state"] == "authorizationStateWaitCode"
                        && a["next"].is_string()
                        && a["timeout"] == 0,
                    "Telegram hasn't made another code available yet."
                );
                self.td.call(json!({"@type":"resendAuthenticationCode","reason":{"@type":"resendCodeReasonUserRequest"}}))
            }
            "configure" => {
                ensure!(
                    (1..=i32::MAX as i64).contains(&num(&p["id"]))
                        && string(&p["hash"]).len() == 32
                        && string(&p["hash"]).bytes().all(|b| b.is_ascii_hexdigit()),
                    "Enter a valid API ID and hash"
                );
                self.td.configure(&self.root, &p, &self.key)?;
                store(&self.root.join("credentials"), &self.key, &p)?;
                Ok(Value::Null)
            }
            "phone" => {
                let phone = string(&p["value"]);
                ensure!(
                    phone.starts_with('+')
                        && !phone.starts_with("+0")
                        && (5..=16).contains(&phone.len())
                        && phone[1..].bytes().all(|c| c.is_ascii_digit()),
                    "Enter a valid international phone number."
                );
                self.td
                    .call(json!({"@type":"setAuthenticationPhoneNumber","phone_number":phone}))
            }
            "qr" => self
                .td
                .call(json!({"@type":"requestQrCodeAuthentication","other_user_ids":[]})),
            "code" => self
                .td
                .call(json!({"@type":"checkAuthenticationCode","code":p["value"]})),
            "password" => self
                .td
                .call(json!({"@type":"checkAuthenticationPassword","password":p["value"]})),
            "email" => self
                .td
                .call(json!({"@type":"setAuthenticationEmailAddress","email_address":p["value"]})),
            "emailCode" => self.td.call(json!({
                "@type":"checkAuthenticationEmailCode",
                "code":{"@type":"emailAddressAuthenticationCode","code":p["value"]}
            })),
            "chats" => Ok(self.td.chats()),
            "scanned" => Ok(json!(self.scanned.load(Ordering::Relaxed))),
            "scan" => self.scan(chat, string(&p["password"])),
            "index" => {
                ensure!(self.td.ready(), "Sign in first");
                let _guard = self.change.lock().unwrap();
                let d = self.load_drive(chat)?;
                ensure!(d.chat == chat, "Drive mismatch");
                let ui = d.ui();
                *self.drive.write().unwrap() = d;
                Ok(ui)
            }
            "library" => {
                let d = self.drive.read().unwrap();
                ensure!(chat != 0 && d.chat == chat, "Drive changed");
                Ok(d.ui())
            }
            "edit" => self.edit(chat, &p),
            "stats" => Ok(json!({
                "cache": self.cache.lock().unwrap().size(),
                "free":fs2::available_space(&self.root)?,
                "settings":self.settings.lock().unwrap().clone(),
                "version":env!("CARGO_PKG_VERSION")
            })),
            "preferences" => {
                store(&self.root.join("preferences"), &self.key, &p)?;
                *self.settings.lock().unwrap() = p;
                self.cleanup(false)?;
                Ok(Value::Null)
            }
            "clear" => {
                self.cleanup(true)?;
                Ok(Value::Null)
            }
            "quicklook" => self.quicklook(chat, num(&p["id"]), p["convert"] == true),
            "profiles" => Ok(self.profiles(chat)),
            "chooseBackup" | "removeBackup" | "scheduleBackup" => self.backup(op, &p),
            "check" => match update::pending() {
                Some(version) => Ok(json!({"installed":version})),
                None => update::check(),
            },
            "install" => {
                ensure!(!self.busy(), "Pause transfers before updating");
                update::install(string(&p["version"]))?;
                Ok(Value::Null)
            }
            _ => self.transfers(op, &p),
        }
    }
}
// Return binary data directly. Image bytes never go through JSON or base64.
#[tauri::command]
async fn thumbnail(
    core: tauri::State<'_, Arc<Core>>,
    chat: i64,
    id: i64,
    ticket: i64,
) -> std::result::Result<tauri::ipc::Response, String> {
    let state = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        state
            .thumbnail(chat, id, ticket)
            .map(tauri::ipc::Response::new)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn drive(
    app: tauri::AppHandle,
    core: tauri::State<'_, Arc<Core>>,
    op: String,
    p: Value,
) -> std::result::Result<Value, String> {
    if op == "restart" {
        if update::pending().is_none() {
            return Err("No installed update is waiting for restart.".into());
        }
        if core.busy() {
            return Err("Pause active transfers before restarting TeleDrive.".into());
        }
        app.request_restart();
        return Ok(Value::Null);
    }
    let state = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || state.api(&op, p).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| e.to_string())?
}
fn smoke_window(app: &tauri::AppHandle) -> Result<()> {
    let window = app.get_webview_window("main").context("No main window")?;
    ensure!(
        window.is_resizable()? && window.is_maximizable()?,
        "Window cannot be maximized"
    );
    let initial = window.is_maximized()?;
    for maximize in [!initial, initial] {
        if maximize {
            window.maximize()?;
        } else {
            window.unmaximize()?;
        }
        for _ in 0..45 {
            if window.is_maximized()? == maximize {
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        ensure!(
            window.is_maximized()? == maximize,
            "Window did not change state"
        );
    }
    println!("Window maximize and restore passed");
    Ok(())
}
static UI_READY: AtomicU64 = AtomicU64::new(0);
fn main() {
    let smoke = std::env::args().any(|v| v == "--smoke-test");
    let test_root = smoke.then(|| tempfile::tempdir().expect("isolated smoke data"));
    let thumbs = Arc::new(tokio::sync::Semaphore::new(3));
    let previews = Arc::new(tokio::sync::Semaphore::new(4));
    tauri::Builder::default()
        .setup(move |app| {
            let lib = app.path().resource_dir()?.join("bin/libtdjson.dylib");
            let root = if let Some(tmp) = test_root {
                let root = tmp.path().to_owned();
                app.manage(tmp);
                let app_handle = app.handle().clone();
                std::thread::spawn(move || {
                    for _ in 0..150 {
                        if UI_READY.load(Ordering::Relaxed) == 1 {
                            if std::env::args().any(|v| v == "--window-test") {
                                if let Err(e) = smoke_window(&app_handle) {
                                    eprintln!("{e}");
                                    app_handle.exit(1);
                                    return;
                                }
                            }
                            println!("Native shell ready");
                            app_handle.exit(0);
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    app_handle.exit(1)
                });
                root
            } else {
                app.path().app_data_dir()?
            };
            let core = Core::init(root, lib)?;
            let video_test = smoke && std::env::args().any(|v| v == "--video-test");
            if video_test {
                app.get_webview_window("main")
                    .context("No main window")?
                    .set_focus()?;
            }
            if video_test || (smoke && std::env::args().any(|v| v == "--thumbnail-test")) {
                // Seed only the isolated test cache. VideoTest.mov is generated by the test.
                let (name, sample) = if video_test {
                    ("VideoTest.mov", fs::read("VideoTest.mov")?)
                } else {
                    (
                        "Sample.jpg",
                        app.asset_resolver()
                            .get("assets/alps.jpg".into())
                            .context("Missing test image")?
                            .bytes()
                            .to_vec(),
                    )
                };
                let size = sample.len() as u64;
                for (index, block) in sample.chunks(CHUNK as usize).enumerate() {
                    core.cache
                        .lock()
                        .unwrap()
                        .put(&format!("-100:42:17:{index}"), block, false)?;
                }
                let mut d = core.drive.write().unwrap();
                d.chat = -100;
                d.files.insert(
                    42,
                    Entry {
                        meta: json!({"s":size,"n":name}),
                        parts: vec![Part {
                            mid: 42,
                            file: 17,
                            size,
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                );
                UI_READY.store(2, Ordering::Relaxed);
            }
            if smoke && std::env::args().any(|v| v == "--configured-test") {
                // Synthetic, unauthenticated TDLib instance in the smoke test tempdir.
                core.td.configure_dc(
                    &core.root,
                    &json!({"id":1,"hash":"0".repeat(32)}),
                    &core.key,
                    true,
                )?;
            }
            if !smoke {
                if let Ok(exe) = tauri::process::current_binary(&app.env()) {
                    std::thread::spawn(move || {
                        if let Some(bundle) = exe.ancestors().nth(3) {
                            update::migrate_legacy_backups(bundle);
                        }
                    });
                }
            }
            app.manage(core.clone());
            let bg = core.clone();
            std::thread::spawn(move || loop {
                let _ = bg.cleanup(false);
                std::thread::sleep(Duration::from_secs(120));
            });
            let scheduler = core.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(60));
                scheduler.scheduled();
            });
            let worker = core.clone();
            std::thread::spawn(move || loop {
                worker.tick();
                std::thread::sleep(Duration::from_millis(400));
            });
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = e {
                *w.state::<Arc<Core>>().dropped.lock().unwrap() = paths.clone();
                let _ = w.emit("local-drop", ());
            }
        })
        .register_asynchronous_uri_scheme_protocol("media", move |ctx, req, reply| {
            let c = ctx.app_handle().state::<Arc<Core>>().inner().clone();
            let slots = if req.uri().path().ends_with("/thumb") {
                thumbs.clone()
            } else {
                previews.clone()
            };
            tauri::async_runtime::spawn(async move {
                let permit = slots.acquire_owned().await.unwrap();
                tauri::async_runtime::spawn_blocking(move || {
                    let _permit = permit;
                    let res = c.media(req).unwrap_or_else(|_| {
                        tauri::http::Response::builder()
                            .status(422)
                            .body(vec![])
                            .unwrap()
                    });
                    reply.respond(res);
                });
            });
        })
        .invoke_handler(tauri::generate_handler![drive, thumbnail])
        .build(tauri::generate_context!())
        .expect("Cannot start TeleDrive")
        .run(move |app, event| {
            if let tauri::RunEvent::Exit = event {
                let c = app.state::<Arc<Core>>();
                if c.settings.lock().unwrap()["exit"] == true {
                    let _ = c.cleanup(true);
                }
                c.td.shutdown();
                if smoke {
                    println!("Telegram client stopped");
                }
            }
        });
}

#[cfg(test)]
mod workflows;
