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
    chats: HashMap<i64, String>,
    sends: HashMap<(i64, i64), Value>,
    progress: HashMap<i64, u64>,
    file_ids: HashMap<DocumentKey, DocumentIds>,
}
pub struct Td {
    tx: mpsc::Sender<String>,
    inbox: Arc<Mutex<Inbox>>,
    counter: AtomicU64,
}
fn dispatch(inbox: &mut Inbox, v: Value) {
    if let Some(id) = v["@extra"].as_u64() {
        if let Some(tx) = inbox.pending.remove(&id) {
            let _ = tx.send(v);
        }
        return;
    }
    match string(&v["@type"]) {
        "updateAuthorizationState" => inbox.auth = v["authorization_state"].clone(),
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
                inbox
                    .progress
                    .insert(num(&f["id"]), num(&f["remote"]["uploaded_size"]) as u64);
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
        std::thread::Builder::new()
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
            tx,
            inbox,
            counter: AtomicU64::new(1),
        };
        td.call(json!({"@type":"setLogVerbosityLevel","new_verbosity_level":0}))?;
        Ok(td)
    }
    pub fn call(&self, mut v: Value) -> Result<Value> {
        let id = self.counter.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        self.inbox.lock().unwrap().pending.insert(id, tx);
        v["@extra"] = json!(id);
        self.tx.send(v.to_string())?;
        let r = rx.recv_timeout(Duration::from_secs(90)).map_err(|_| {
            self.inbox.lock().unwrap().pending.remove(&id);
            anyhow!("Telegram request timed out")
        })?;
        ensure!(r["@type"] != "error", "{}", string(&r["message"]));
        Ok(r)
    }
    pub fn configure(&self, root: &Path, creds: &Value, key: &[u8]) -> Result<()> {
        self.call(json!({"@type":"setTdlibParameters","database_directory":root.join("db"),"files_directory":root.join("td-cache"),"database_encryption_key":STANDARD.encode(key),"use_file_database":true,"use_chat_info_database":true,"use_message_database":true,"api_id":num(&creds["id"]),"api_hash":creds["hash"],"system_language_code":"en","device_model":"Mac","system_version":"macOS","application_version":env!("CARGO_PKG_VERSION")}))?;
        Ok(())
    }
    pub fn auth(&self) -> Value {
        let v = self.inbox.lock().unwrap().auth.clone();
        let mut out = json!({"state":v["@type"]});
        if let Some(s) = v["link"].as_str() {
            if let Ok(code) = qrcode::QrCode::new(s.as_bytes()) {
                out["qr"] =
                    json!(STANDARD.encode(code.render::<qrcode::render::svg::Color>().build()))
            }
        }
        out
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
        let b = self.inbox.lock().unwrap();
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
    pub fn document(&self, chat: i64, part: &Part) -> Result<(i64, i64, u64)> {
        let k = (chat, part.mid, part.file);
        if let Some(v) = self.inbox.lock().unwrap().file_ids.get(&k) {
            return Ok(*v);
        }
        let response =
            self.call(json!({"@type":"getMessage","chat_id":chat,"message_id":part.mid}))?;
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
        self.inbox.lock().unwrap().file_ids.insert(k, value);
        Ok(value)
    }
    pub fn part(&self, id: i64, offset: u64, n: u64) -> Result<Vec<u8>> {
        let v=self.call(json!({"@type":"downloadFile","file_id":id,"priority":24,"offset":offset,"limit":n,"synchronous":true}))?;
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
        self.inbox
            .lock()
            .unwrap()
            .progress
            .get(&id)
            .copied()
            .unwrap_or_default()
    }
    pub fn sent(&self, chat: i64, id: i64) -> Option<Value> {
        self.inbox.lock().unwrap().sends.remove(&(chat, id))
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
        std::thread::spawn(move || {
            for body in rx {
                let v: Value = serde_json::from_str(&body).unwrap();
                let extra = v["@extra"].clone();
                let mut reply = respond(v);
                reply["@extra"] = extra;
                dispatch(&mut shared.lock().unwrap(), reply);
            }
        });
        Self {
            tx,
            inbox,
            counter: AtomicU64::new(1),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
