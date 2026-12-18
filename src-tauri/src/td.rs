// Only this module touches TDLib's C ABI. One receive thread dispatches replies
// by @extra, so a slow download never blocks authorization or the WebView.
use super::*;
use libloading::Library;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};
type SendFn = unsafe extern "C" fn(*mut c_void, *const c_char);
type Receive = unsafe extern "C" fn(*mut c_void, f64) -> *const c_char;
type Create = unsafe extern "C" fn() -> *mut c_void;
type Destroy = unsafe extern "C" fn(*mut c_void);
type DocumentKey = (i64, i64, i64);
type DocumentIds = (i64, i64, u64);
#[derive(Default)]
struct Inbox {
    pending: HashMap<u64, mpsc::Sender<Value>>,
    auth: Value,
    authorized: bool,
    fresh_database: bool,
    chats: HashMap<i64, String>,
    sends: HashMap<(i64, i64), Value>,
    progress: HashMap<i64, u64>,
    file_ids: HashMap<DocumentKey, DocumentIds>,
}
pub struct Td {
    client: RwLock<Arc<Client>>,
    library: PathBuf,
    switching: Mutex<()>,
}
struct Client {
    tx: Mutex<Option<mpsc::Sender<String>>>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
    inbox: Arc<Mutex<Inbox>>,
    counter: AtomicU64,
}
impl Client {
    fn shutdown(&self) {
        // Serialize shutdown and reject new requests before draining the queue.
        // td_json_client_destroy waits for the native scheduler on the receive thread.
        let mut worker = self.worker.lock().unwrap();
        self.tx.lock().unwrap().take();
        if let Some(handle) = worker.take() {
            let _ = handle.join();
        }
        self.inbox.lock().unwrap().pending.clear();
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.shutdown();
    }
}
fn dispatch(inbox: &mut Inbox, v: Value) {
    if let Some(id) = v["@extra"].as_u64() {
        if let Some(tx) = inbox.pending.remove(&id) {
            let _ = tx.send(v);
        }
        return;
    }
    match string(&v["@type"]) {
        "updateAuthorizationState" => {
            inbox.auth = v["authorization_state"].clone();
            inbox.authorized |= inbox.auth["@type"] == "authorizationStateReady";
        }
        "updateNewChat" => {
            let c = &v["chat"];
            if c["type"]["is_channel"] == true {
                inbox
                    .chats
                    .insert(num(&c["id"]), string(&c["title"]).to_owned());
            }
        }
        "updateChatTitle" => {
            if let Some(t) = inbox.chats.get_mut(&num(&v["chat_id"])) {
                *t = string(&v["title"]).to_owned()
            }
        }
        "updateMessageSendSucceeded" | "updateMessageSendFailed" => {
            inbox.sends.insert(
                (num(&v["message"]["chat_id"]), num(&v["old_message_id"])),
                v,
            );
        }
        "updateFile" => {
            let f = &v["file"];
            if f["remote"]["is_uploading_active"] == true {
                inbox.progress.insert(
                    num(&f["id"]),
                    num(&f["remote"]["uploaded_size"]).max(0) as u64,
                );
            } else {
                inbox.progress.remove(&num(&f["id"]));
            }
        }
        _ => {}
    }
}
impl Td {
    pub fn new(path: &Path) -> Result<Self> {
        let lib = unsafe { Library::new(path)? };
        let (create, send, receive, destroy): (Create, SendFn, Receive, Destroy) = unsafe {
            (
                *lib.get(b"td_json_client_create")?,
                *lib.get(b"td_json_client_send")?,
                *lib.get(b"td_json_client_receive")?,
                *lib.get(b"td_json_client_destroy")?,
            )
        };
        let (tx, rx) = mpsc::channel::<String>();
        let inbox = Arc::new(Mutex::new(Inbox::default()));
        let shared = inbox.clone();
        let worker = std::thread::Builder::new()
            .name("td-receive".into())
            .spawn(move || unsafe {
                let _library = lib;
                let client = create();
                if client.is_null() {
                    return;
                }
                'main: loop {
                    loop {
                        match rx.try_recv() {
                            Ok(cmd) => {
                                if let Ok(c) = CString::new(cmd) {
                                    send(client, c.as_ptr())
                                }
                            }
                            Err(mpsc::TryRecvError::Empty) => break,
                            Err(_) => break 'main,
                        }
                    }
                    let msg = receive(client, 0.012);
                    if !msg.is_null() {
                        if let Ok(v) = serde_json::from_slice(CStr::from_ptr(msg).to_bytes()) {
                            dispatch(&mut shared.lock().unwrap(), v)
                        }
                    }
                }
                destroy(client);
            })?;
        let td = Self {
            client: RwLock::new(Arc::new(Client {
                tx: Mutex::new(Some(tx)),
                worker: Mutex::new(Some(worker)),
                inbox,
                counter: AtomicU64::new(1),
            })),
            library: path.to_owned(),
            switching: Mutex::new(()),
        };
        td.call(json!({"@type":"setLogVerbosityLevel","new_verbosity_level":0}))?;
        Ok(td)
    }
    fn current(&self) -> Arc<Client> {
        self.client.read().unwrap().clone()
    }
    pub fn shutdown(&self) {
        let _gate = self.switching.lock().unwrap();
        self.current().shutdown();
    }
    pub fn call(&self, v: Value) -> Result<Value> {
        self.request(v, None, Duration::from_secs(90))
    }
    fn request(
        &self,
        mut v: Value,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        timeout: Duration,
    ) -> Result<Value> {
        let client = self.current();
        let id = client.counter.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        v["@extra"] = json!(id);
        {
            let sender = client.tx.lock().unwrap();
            let sender = sender.as_ref().context("Telegram is closing")?;
            client.inbox.lock().unwrap().pending.insert(id, tx);
            if sender.send(v.to_string()).is_err() {
                client.inbox.lock().unwrap().pending.remove(&id);
                bail!("Telegram client stopped");
            }
        }
        let until = std::time::Instant::now() + timeout;
        let r = loop {
            let remaining = until.saturating_duration_since(std::time::Instant::now());
            let stopped = cancel.is_some_and(|flag| flag.load(Ordering::Relaxed));
            if stopped || remaining.is_zero() {
                // Drop only this waiter. TDLib may be serving another reader of
                // the same file, so a global cancelDownloadFile would be unsafe.
                client.inbox.lock().unwrap().pending.remove(&id);
                ensure!(!stopped, "Preview superseded");
                bail!("Telegram request timed out");
            }
            let slice = if cancel.is_some() {
                remaining.min(Duration::from_millis(75))
            } else {
                remaining
            };
            match rx.recv_timeout(slice) {
                Ok(response) => break response,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    client.inbox.lock().unwrap().pending.remove(&id);
                    bail!("Telegram is closing");
                }
            }
        };
        ensure!(r["@type"] != "error", "{}", string(&r["message"]));
        Ok(r)
    }
    pub fn configure(&self, root: &Path, creds: &Value, key: &[u8]) -> Result<()> {
        self.configure_dc(root, creds, key, false)
    }
    pub(crate) fn configure_dc(
        &self,
        root: &Path,
        creds: &Value,
        key: &[u8],
        test_dc: bool,
    ) -> Result<()> {
        let fresh = !root.join("db").try_exists()?;
        self.call(json!({"@type":"setTdlibParameters","use_test_dc":test_dc,"database_directory":root.join("db"),"files_directory":root.join("td-cache"),"database_encryption_key":STANDARD.encode(key),"use_file_database":true,"use_chat_info_database":true,"use_message_database":true,"api_id":num(&creds["id"]),"api_hash":creds["hash"],"system_language_code":"en","device_model":"Mac","system_version":"macOS","application_version":env!("CARGO_PKG_VERSION")}))?;
        self.current().inbox.lock().unwrap().fresh_database = fresh;
        Ok(())
    }
    // TDLib does not accept setAuthenticationPhoneNumber while a QR token is active.
    // Close only a pending QR challenge. Never log out or destroy an authorized client.
    pub fn leave_qr(&self, root: &Path, creds: &Value, key: &[u8], test_dc: bool) -> Result<()> {
        let _gate = self.switching.lock().unwrap();
        if self.refresh_auth()?["state"] != "authorizationStateWaitOtherDeviceConfirmation" {
            return Ok(());
        }
        let fresh = Self::new(&self.library)?;
        let pending = tempfile::Builder::new()
            .prefix(".qr-pending-")
            .tempdir_in(root)?;
        self.call(json!({"@type":"close"}))?;
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while self.auth()["state"] != "authorizationStateClosed" {
            ensure!(
                std::time::Instant::now() < deadline,
                "Reopen TeleDrive to finish changing sign-in method."
            );
            std::thread::sleep(Duration::from_millis(30));
        }
        self.current().shutdown();
        let (signed_in, disposable) = {
            let client = self.current();
            let inbox = client.inbox.lock().unwrap();
            (inbox.authorized, inbox.fresh_database)
        };
        // If a scan succeeded while Back was being pressed, reopen that session.
        if signed_in {
            fresh.configure_dc(root, creds, key, test_dc)?;
            *self.client.write().unwrap() = fresh.current();
            return Ok(());
        }
        let db = root.join("db");
        fs::rename(&db, pending.path().join("db"))?;
        if let Err(e) = fresh.configure_dc(root, creds, key, test_dc) {
            let saved = pending.keep();
            if db.exists() {
                fs::rename(&db, saved.join("incomplete"))?;
            }
            fs::rename(saved.join("db"), &db)?;
            return Err(e);
        }
        // Only discard an unauthenticated attempt created by this process.
        if !disposable {
            let _ = pending.keep();
        }
        *self.client.write().unwrap() = fresh.current();
        Ok(())
    }
    pub fn refresh_auth(&self) -> Result<Value> {
        let state = self.call(json!({"@type":"getAuthorizationState"}))?;
        Ok(Self::auth_details(&state))
    }
    pub fn auth(&self) -> Value {
        let v = self.current().inbox.lock().unwrap().auth.clone();
        Self::auth_details(&v)
    }
    fn auth_details(v: &Value) -> Value {
        let mut out = json!({"state":v["@type"]});
        if let Some(info) = v.get("code_info") {
            out["delivery"] = info["type"]["@type"].clone();
            out["length"] = info["type"]["length"].clone();
            out["next"] = info["next_type"]["@type"].clone();
            out["timeout"] = json!(num(&info["timeout"]).max(0));
            let phone = string(&info["phone_number"]);
            if phone.len() >= 6 && phone.is_ascii() {
                out["ending"] = json!(&phone[phone.len() - 4..]);
            }
        }
        if let Some(s) = v["link"].as_str() {
            if let Ok(code) = qrcode::QrCode::new(s.as_bytes()) {
                out["qr"] =
                    json!(STANDARD.encode(code.render::<qrcode::render::svg::Color>().build()))
            }
        }
        out
    }
    // Ask TDLib for the signed-in user only. Keep file paths, phone numbers
    // and all other account fields out of the WebView.
    pub fn my_profile(&self) -> Result<Value> {
        ensure!(self.ready(), "Sign in first");
        let me = self.call(json!({"@type":"getMe"}))?;
        let name = [string(&me["first_name"]), string(&me["last_name"])]
            .join(" ")
            .trim()
            .to_owned();
        let small = &me["profile_photo"]["small"];
        let photo = self.profile_photo(small).ok();
        Ok(json!({"name":name,"photo":photo}))
    }
    fn profile_photo(&self, small: &Value) -> Result<String> {
        const MAX: u64 = 1024 * 1024;
        let id = num(&small["id"]);
        ensure!(
            id > 0 && num(&small["size"]) <= MAX as i64,
            "No small avatar"
        );
        // Telegram sometimes reports size 0 until the small file is downloaded.
        let file = if small["local"]["is_downloading_completed"] == true
            && Path::new(string(&small["local"]["path"])).is_file()
        {
            small.clone()
        } else {
            self.call(json!({"@type":"downloadFile","file_id":id,"priority":8,
                "offset":0,"limit":MAX,"synchronous":true}))?
        };
        let local = &file["local"];
        ensure!(
            local["is_downloading_completed"] == true,
            "Incomplete avatar"
        );
        let mut bytes = Vec::new();
        fs::File::open(string(&local["path"]))?
            .take(MAX + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            !bytes.is_empty() && bytes.len() as u64 <= MAX,
            "Invalid avatar size"
        );
        Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
    }
    pub fn chats(&self) -> Value {
        for list in ["chatListMain", "chatListArchive"] {
            for _ in 0..100 {
                if self
                    .call(json!({"@type":"loadChats","chat_list":{"@type":list},"limit":100}))
                    .is_err()
                {
                    break;
                }
            }
        }
        let client = self.current();
        let b = client.inbox.lock().unwrap();
        let mut channels: Vec<_> = b
            .chats
            .iter()
            .map(|(id, title)| json!({"id":id,"title":title}))
            .collect();
        channels.sort_by_key(|x| !string(&x["title"]).to_lowercase().contains("teledrive"));
        json!(channels)
    }
    pub fn ready(&self) -> bool {
        self.auth()["state"] == "authorizationStateReady"
    }
    // TDLib file IDs are process-local. Resolve the message again after restart,
    // while the persistent encrypted cache keeps serving already-read ranges.
    pub fn document(
        &self,
        chat: i64,
        part: &Part,
        cancel: Option<&std::sync::atomic::AtomicBool>,
    ) -> Result<(i64, i64, u64)> {
        let k = (chat, part.mid, part.file);
        if let Some(v) = self.current().inbox.lock().unwrap().file_ids.get(&k) {
            return Ok(*v);
        }
        let response = self.request(
            json!({"@type":"getMessage","chat_id":chat,"message_id":part.mid}),
            cancel,
            Duration::from_secs(if cancel.is_some() { 12 } else { 90 }),
        )?;
        let doc = &response["content"]["document"];
        let value = (
            num(&doc["document"]["id"]),
            num(&doc["thumbnail"]["file"]["id"]),
            num(&doc["thumbnail"]["file"]["size"]) as u64,
        );
        ensure!(
            value.0 > 0,
            "Source document unavailable. Sync this drive again."
        );
        if !part.unique.is_empty() {
            ensure!(
                doc["document"]["remote"]["unique_id"] == part.unique,
                "The document has changed. Sync the drive."
            )
        }
        self.current()
            .inbox
            .lock()
            .unwrap()
            .file_ids
            .insert(k, value);
        Ok(value)
    }
    pub fn part(&self, id: i64, offset: u64, n: u64) -> Result<Vec<u8>> {
        self.fetch_range(id, offset, n, None, 16)
    }
    pub fn stream_part(
        &self,
        id: i64,
        offset: u64,
        n: u64,
        cancel: &std::sync::atomic::AtomicBool,
        priority: i64,
    ) -> Result<Vec<u8>> {
        // Only read-only ranges may be retried. Never replay a send or edit.
        for attempt in 0..=1 {
            ensure!(!cancel.load(Ordering::Relaxed), "Preview superseded");
            let result = self.fetch_range(id, offset, n, Some(cancel), priority);
            if attempt == 0
                && result.as_ref().err().is_some_and(|e| {
                    let message = e.to_string().to_lowercase();
                    [
                        "timed out",
                        "timeout",
                        "network",
                        "connection",
                        "incomplete telegram range",
                    ]
                    .iter()
                    .any(|kind| message.contains(kind))
                })
            {
                std::thread::sleep(Duration::from_millis(120));
                continue;
            }
            return result;
        }
        unreachable!()
    }
    fn fetch_range(
        &self,
        id: i64,
        offset: u64,
        n: u64,
        cancel: Option<&std::sync::atomic::AtomicBool>,
        priority: i64,
    ) -> Result<Vec<u8>> {
        let timeout = if cancel.is_some() { 12 } else { 90 };
        let v=self.request(json!({"@type":"downloadFile","file_id":id,"priority":priority,"offset":offset,"limit":n,"synchronous":true}),cancel,Duration::from_secs(timeout))?;
        let local = &v["local"];
        let start = num(&local["download_offset"]) as u64;
        ensure!(
            local["is_downloading_completed"] == true
                || (start <= offset
                    && start + num(&local["downloaded_prefix_size"]) as u64 >= offset + n),
            "Incomplete Telegram range"
        );
        let mut data = vec![0; n as usize];
        use std::os::unix::fs::FileExt;
        fs::File::open(string(&local["path"]))?.read_exact_at(&mut data, offset)?;
        Ok(data)
    }
    pub fn uploaded(&self, id: i64) -> u64 {
        self.current()
            .inbox
            .lock()
            .unwrap()
            .progress
            .get(&id)
            .copied()
            .unwrap_or_default()
    }
    pub fn sent(&self, chat: i64, id: i64) -> Option<Value> {
        self.current()
            .inbox
            .lock()
            .unwrap()
            .sends
            .remove(&(chat, id))
    }
}
#[cfg(test)]
impl Td {
    // Replace only the network peer. Request serialization and dispatch stay real.
    pub fn fixture(mut respond: impl FnMut(Value) -> Value + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<String>();
        let inbox = Arc::new(Mutex::new(Inbox {
            auth: json!({"@type":"authorizationStateReady"}),
            ..Inbox::default()
        }));
        let shared = inbox.clone();
        let worker = std::thread::spawn(move || {
            for body in rx {
                let v: Value = serde_json::from_str(&body).unwrap();
                let extra = v["@extra"].clone();
                let mut reply = respond(v);
                reply["@extra"] = extra;
                dispatch(&mut shared.lock().unwrap(), reply);
            }
        });
        Self {
            client: RwLock::new(Arc::new(Client {
                tx: Mutex::new(Some(tx)),
                worker: Mutex::new(Some(worker)),
                inbox,
                counter: AtomicU64::new(1),
            })),
            library: PathBuf::new(),
            switching: Mutex::new(()),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn completed_transfers_release_progress_entries() {
        let mut inbox = Inbox::default();
        for id in 1..=10000 {
            for active in [true, false] {
                dispatch(
                    &mut inbox,
                    json!({"@type":"updateFile","file":{"id":id,"remote":{"is_uploading_active":active,"uploaded_size":128}}}),
                );
                assert_eq!(inbox.progress.contains_key(&id), active);
            }
        }
        assert!(inbox.progress.is_empty());
    }
    #[test]
    fn profile_uses_small_photo_even_with_unknown_size() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("small.jpg");
        fs::write(&path, [0xff, 0xd8, 0xff]).unwrap();
        let td = Td::fixture(move |v| match string(&v["@type"]) {
            "getMe" => json!({"first_name":"Dewi","last_name":"Putri","phone_number":"private",
                "profile_photo":{"small":{"id":55,"size":0},"big":{"id":77}}}),
            "downloadFile" if v["file_id"] == 55 => {
                json!({"local":{"is_downloading_completed":true,"path":path}})
            }
            _ => json!({"@type":"error","message":"Unexpected request"}),
        });
        assert_eq!(
            td.my_profile().unwrap(),
            json!({"name":"Dewi Putri","photo":"data:image/jpeg;base64,/9j/"})
        );
    }

    #[test]
    fn profile_keeps_name_when_photo_is_missing_or_unavailable() {
        for small in [
            Value::Null,
            json!({"id":123}),
            json!({"id":123,"size":2000000}),
        ] {
            let td = Td::fixture(move |v| match string(&v["@type"]) {
                "getMe" => json!({"first_name":"Dewi","profile_photo":{"small":small}}),
                _ => json!({"@type":"error","message":"offline"}),
            });
            assert_eq!(
                td.my_profile().unwrap(),
                json!({"name":"Dewi","photo":null})
            );
        }
    }
    #[test]
    fn exposes_delivery_not_full_number_or_code() {
        let info = Td::auth_details(
            &json!({"@type":"authorizationStateWaitCode","code_info":{"phone_number":"+6281234567890","type":{"@type":"authenticationCodeTypeTelegramMessage","length":5},"next_type":{"@type":"authenticationCodeTypeSms"},"timeout":12}}),
        );
        assert_eq!(info["ending"], "7890");
        assert_eq!(info["delivery"], "authenticationCodeTypeTelegramMessage");
        assert_eq!(info["next"], "authenticationCodeTypeSms");
        assert_eq!(info["timeout"], 12);
        assert!(!info.to_string().contains("62812345"));
    }
    #[test]
    fn shutdown_joins_even_with_outstanding_requests() {
        let td = Td::new(Path::new("bin/libtdjson.dylib")).unwrap();
        let client = td.current();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let _ = td.call(json!({"@type":"getAuthorizationState"}));
                });
            }
            td.shutdown();
        });
        td.shutdown();
        assert!(client.worker.lock().unwrap().is_none());
        assert!(client.inbox.lock().unwrap().pending.is_empty());
        assert!(td.refresh_auth().is_err());
    }
    #[test]
    fn shutdown_configured_client_reopens_cleanly() {
        let root = tempfile::tempdir().unwrap();
        for _ in 0..3 {
            let td = Td::new(Path::new("bin/libtdjson.dylib")).unwrap();
            td.configure_dc(
                root.path(),
                &json!({"id":1,"hash":"0".repeat(32)}),
                &[7; 32],
                true,
            )
            .unwrap();
            assert_eq!(
                td.refresh_auth().unwrap()["state"],
                "authorizationStateWaitPhoneNumber"
            );
            td.shutdown();
        }
    }
    #[test]
    fn native_client() {
        let td = Td::new(Path::new("bin/libtdjson.dylib")).unwrap();
        let state = td.call(json!({"@type":"getAuthorizationState"})).unwrap();
        assert_eq!(state["@type"], "authorizationStateWaitTdlibParameters");
        let threads: Vec<_> = (1..=12).collect();
        std::thread::scope(|scope| {
            for i in threads {
                let td = &td;
                scope.spawn(move || {
                    let v = td
                        .call(json!({"@type":"testCallString","x":i.to_string()}))
                        .unwrap();
                    assert_eq!(v["value"], i.to_string());
                });
            }
        });
    }
}

#[cfg(test)]
mod test_dc {
    use super::*;
    #[test]
    #[ignore = "requires the Telegram test network"]
    fn phone_delivery() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let td = Td::new(Path::new("bin/libtdjson.dylib"))?;
        // Opt in to using only the configured Telegram application credentials.
        // The sandbox has its own temporary database and never opens a user session.
        let Some(dir) = std::env::var_os("TELEDRIVE_TEST_APP_DIR") else {
            eprintln!("Test DC skipped. Set TELEDRIVE_TEST_APP_DIR to opt in.");
            return Ok(());
        };
        let dir = PathBuf::from(dir);
        let key: Key = fs::read(dir.join("device.key"))?[..].try_into()?;
        let creds: Value =
            serde_json::from_slice(&open(&key, &fs::read(dir.join("credentials"))?)?)?;
        td.configure_dc(tmp.path(), &creds, &[1; 32], true)?;
        ensure!(
            td.refresh_auth()?["state"] == "authorizationStateWaitPhoneNumber",
            "Phone state expected"
        );
        {
            td.call(json!({"@type":"requestQrCodeAuthentication","other_user_ids":[]}))?;
            ensure!(
                td.refresh_auth()?["state"] == "authorizationStateWaitOtherDeviceConfirmation",
                "QR expected"
            );
            td.leave_qr(tmp.path(), &creds, &[1; 32], true)?;
            ensure!(
                td.refresh_auth()?["state"] == "authorizationStateWaitPhoneNumber",
                "Back from QR failed"
            );
            eprintln!("Test DC QR to phone passed");
        }
        let phone = format!("+999662{:04}", u16::from_le_bytes(random::<2>()) % 10000);
        td.call(json!({"@type":"setAuthenticationPhoneNumber","phone_number":phone}))?;
        let wait = td.refresh_auth()?;
        eprintln!(
            "Test DC delivery {:?} length {:?}, resend {:?}, timeout {:?}",
            wait["delivery"], wait["length"], wait["next"], wait["timeout"]
        );
        ensure!(
            wait["state"] == "authorizationStateWaitCode" && wait["delivery"].is_string(),
            "Missing delivery metadata"
        );
        td.call(json!({"@type":"close"}))?;
        Ok(())
    }
}
