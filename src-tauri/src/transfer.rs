use super::*;
use ring::digest::{Context as Sha, SHA256};
use std::io::{Seek, SeekFrom};
use uuid::Uuid;
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Job {
    pub id: u64,
    pub chat: i64,
    pub state: String,
    pub kind: String,
    pub size: u64,
    pub done: u64,
    pub error: String,
    pub local: PathBuf,
    pub entry: Entry,
    pub folder: String,
    pub action: String,
}
fn hex(ctx: Sha) -> String {
    ctx.finish()
        .as_ref()
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
fn hash(path: &Path) -> Result<String> {
    hash_while(path, || Ok(()))
}
fn hash_while(path: &Path, mut checkpoint: impl FnMut() -> Result<()>) -> Result<String> {
    let mut f = fs::File::open(path)?;
    let mut buf = vec![0; CHUNK as usize];
    let mut h = Sha::new(&SHA256);
    loop {
        checkpoint()?;
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n])
    }
    Ok(hex(h))
}
fn safe(name: &str) -> String {
    let s = name.replace(['/', ':', '\\', '\0'], "_");
    if s.is_empty() || s == "." || s == ".." {
        "file".into()
    } else {
        s
    }
}
fn collect(path: &Path, parent: &str, paths: &mut Vec<(PathBuf, String)>) -> Result<()> {
    if path.is_symlink() {
        return Ok(());
    }
    if path.is_file() {
        paths.push((path.into(), parent.to_owned()))
    } else if path.is_dir() {
        let folder = format!(
            "{parent}/{}",
            path.file_name().unwrap_or_default().to_string_lossy()
        )
        .trim_matches('/')
        .to_string();
        ensure!(folder.len() <= 512, "Folder path is too long");
        for item in fs::read_dir(path)? {
            let item = item?;
            if !item.file_name().to_string_lossy().starts_with('.') {
                collect(&item.path(), &folder, paths)?
            }
        }
    }
    Ok(())
}
fn formatted(text: String) -> Value {
    json!({"@type":"formattedText","text":text,"entities":[]})
}
impl Core {
    pub fn busy(&self) -> bool {
        self.queue
            .lock()
            .unwrap()
            .iter()
            .any(|j| j.state == "Running")
    }
    fn commit(&self, q: &[Job]) -> Result<()> {
        store(&self.root.join("jobs"), &self.key, &q)
    }
    pub fn transfers(&self, op: &str, p: &Value) -> Result<Value> {
        let chat = num(&p["chat"]);
        ensure!(
            chat != 0 && chat == self.drive.read().unwrap().chat,
            "Open your drive first"
        );
        let id = num(&p["id"]) as u64;
        let mut add = vec![];
        match op {
            "upload" | "drop" | "folder" | "snapshot" => {
                let paths = match op {
                    "snapshot" => vec![self
                        .profiles
                        .lock()
                        .unwrap()
                        .iter()
                        .find(|b| b.chat == chat && b.id == id)
                        .context("Backup removed")?
                        .source
                        .clone()],
                    "drop" => std::mem::take(&mut *self.dropped.lock().unwrap()),
                    "folder" => rfd::FileDialog::new().pick_folder().into_iter().collect(),
                    _ => rfd::FileDialog::new().pick_files().unwrap_or_default(),
                };
                let mut items = vec![];
                for path in paths {
                    let absolute = path.canonicalize()?;
                    let root = self.root.canonicalize()?;
                    ensure!(
                        !root.starts_with(&absolute) && !absolute.starts_with(&root),
                        "Refusing to upload the application data directory"
                    );
                    collect(&path, string(&p["folder"]), &mut items)?
                }
                let d = self.drive.read().unwrap();
                ensure!(
                    d.locked == 0 && d.broken == 0,
                    "Resolve incomplete or locked entries before uploading"
                );
                if let Some(s) = d.encrypted {
                    ensure!(
                        d.keys[s].is_some(),
                        "Recover the drive key before uploading"
                    )
                }
                let existing: std::collections::HashSet<_> = d
                    .files
                    .values()
                    .filter_map(|e| e.meta["h"].as_str().map(str::to_owned))
                    .collect();
                drop(d);
                for (local, folder) in items {
                    if op == "snapshot" && existing.contains(&hash(&local)?) {
                        continue;
                    }
                    let d = self.drive.read().unwrap();
                    ensure!(d.chat == chat, "Drive changed");
                    let size = local.metadata()?.len();
                    let name = local.file_name().context("Filename")?.to_string_lossy();
                    let mime = mime_guess::from_path(&local)
                        .first_or_octet_stream()
                        .to_string();
                    let meta = json!({"id":Uuid::new_v4().to_string(),"n":name,"s":size,"p":folder,"m":mime,"e":d.encrypted.is_some(),"ct":now(),"mt":now()});
                    add.push(Job {
                        chat,
                        kind: "Upload".into(),
                        size,
                        local,
                        folder,
                        entry: Entry {
                            meta,
                            scope: d.encrypted,
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                }
            }
            "download" => {
                let e = self.entry(chat, id as i64)?;
                if let Some(local) = rfd::FileDialog::new()
                    .set_file_name(safe(e.name()))
                    .save_file()
                {
                    ensure!(
                        !local.exists(),
                        "Choose a new filename to avoid overwriting an existing download"
                    );
                    add.push(Job {
                        chat,
                        kind: "Download".into(),
                        local,
                        size: e.size(),
                        folder: string(&e.meta["p"]).into(),
                        entry: e,
                        ..Default::default()
                    })
                }
            }
            "jobs" => {}
            "control" => {
                let mut q = self.queue.lock().unwrap();
                let act = string(&p["action"]);
                for j in q
                    .iter_mut()
                    .filter(|j| j.chat == chat && (id == 0 || j.id == id))
                {
                    match act {
                        "pause" if j.state == "Running" => j.action = "Paused".into(),
                        "pause" if j.state == "Pending" => j.state = "Paused".into(),
                        "resume" if j.state == "Paused" => j.state = "Pending".into(),
                        "retry" if j.state == "Failed" => {
                            j.state = "Pending".into();
                            j.error.clear()
                        }
                        "remove" if j.state == "Running" => j.action = "Canceled".into(),
                        "remove" => j.state = "Canceled".into(),
                        "clear" if j.state == "Completed" => j.state = "Canceled".into(),
                        _ => {}
                    }
                }
                q.retain(|j| j.state != "Canceled");
                self.commit(&q)?;
            }
            _ => bail!("Unknown action"),
        }
        let mut q = self.queue.lock().unwrap();
        if !add.is_empty() {
            for mut j in add {
                j.id = q.last().map(|j| j.id + 1).unwrap_or(1);
                j.state = if p["paused"] == true {
                    "Paused"
                } else {
                    "Pending"
                }
                .into();
                if !q
                    .iter()
                    .any(|x| x.local == j.local && x.chat == chat && x.state != "Completed")
                {
                    q.push(j)
                }
            }
            self.commit(&q)?;
        }
        if op == "snapshot" {
            let mut rows = self.profiles.lock().unwrap();
            if let Some(b) = rows.iter_mut().find(|b| b.chat == chat && b.id == id) {
                b.last = now()
            }
            store(&self.root.join("backups"), &self.key, &*rows)?;
        }
        Ok(Value::Array(q.iter().filter(|j|j.chat==chat).map(|j|{
 let f=if j.entry.parts.is_empty()||j.kind=="Upload"&&j.state!="Completed"{json!({"id":-1,"name":j.entry.name(),"size":j.size,"path":j.folder,"type":classify(j.entry.name(),string(&j.entry.meta["m"])),"added":j.entry.meta["ct"]})}else{j.entry.ui(chat)};
 json!({"file":f,"id":j.id,"kind":j.kind,"state":j.state,"done":if j.state=="Completed"{1.0}else{j.done as f64/j.size.max(1)as f64},"error":j.error,"action":j.action})
 }).collect()))
    }
    pub fn tick(self: &Arc<Self>) {
        let chat = self.drive.read().unwrap().chat;
        if chat == 0 || !self.td.ready() {
            return;
        }
        let limit = if self.player.lock().unwrap().busy() {
            1
        } else {
            num(&self.settings.lock().unwrap()["parallel"]).clamp(1, 4) as usize
        };
        let mut q = self.queue.lock().unwrap();
        let slots = limit.saturating_sub(q.iter().filter(|j| j.state == "Running").count());
        for j in q
            .iter_mut()
            .filter(|j| j.chat == chat && j.state == "Pending")
            .take(slots)
        {
            j.state = "Running".into();
            j.action.clear();
            let mut task = j.clone();
            let core = self.clone();
            std::thread::spawn(move || {
                let result = if task.kind == "Upload" {
                    core.upload(&mut task)
                } else {
                    core.download(&task)
                };
                let mut q = core.queue.lock().unwrap();
                if let Some(j) = q.iter_mut().find(|j| j.id == task.id) {
                    if let Err(err) = result {
                        if !j.action.is_empty() && err.to_string() == "Stopped" {
                            j.state = std::mem::take(&mut j.action)
                        } else {
                            j.state = "Failed".into();
                            j.error = err.to_string();
                            j.action.clear()
                        }
                    } else {
                        j.state = "Completed".into();
                        j.action.clear();
                        j.done = j.size;
                        j.entry = task.entry
                    }
                }
                q.retain(|j| j.state != "Canceled");
                let _ = core.commit(&q);
            });
        }
    }
    fn report(&self, id: u64, done: u64, interrupt: bool) -> Result<()> {
        let mut q = self.queue.lock().unwrap();
        let j = q.iter_mut().find(|j| j.id == id).context("Stopped")?;
        j.done = done.min(j.size);
        ensure!(!interrupt || j.action.is_empty(), "Stopped");
        Ok(())
    }
    fn download(&self, j: &Job) -> Result<()> {
        let mut temp =
            tempfile::NamedTempFile::new_in(j.local.parent().context("No destination")?)?;
        let mut digest = Sha::new(&SHA256);
        let mut offset = 0;
        while offset < j.size {
            self.report(j.id, offset, true)?;
            let stop = j.size.min(offset + CHUNK);
            let bytes = self.read(j.chat, &j.entry, offset, stop)?;
            temp.write_all(&bytes)?;
            digest.update(&bytes);
            offset = stop;
        }
        if let Some(expected) = j.entry.meta["h"].as_str().filter(|x| x.len() == 64) {
            ensure!(hex(digest) == expected, "SHA-256 check failed")
        }
        temp.as_file().sync_all()?;
        self.report(j.id, offset, true)?;
        temp.persist_noclobber(&j.local)?;
        Ok(())
    }
    fn upload(&self, j: &mut Job) -> Result<()> {
        let hash = hash_while(&j.local, || self.report(j.id, j.done, true))?;
        // Reserve the digest before checking the persisted drive. No queue or
        // digest lock is held while hashing, waiting for TDLib or saving files.
        let key = (j.chat, hash.clone());
        ensure!(
            self.uploading.lock().unwrap().insert(key.clone()),
            "Upload already in progress (matching SHA-256)"
        );
        let result = self.upload_reserved(j, hash);
        self.uploading.lock().unwrap().remove(&key);
        result
    }
    fn upload_reserved(&self, j: &mut Job, hash: String) -> Result<()> {
        let d = self.drive.read().unwrap();
        ensure!(
            j.chat == d.chat && d.locked == 0 && d.encrypted == j.entry.scope,
            "Drive configuration changed"
        );
        ensure!(
            !d.files.values().any(|e| e.meta["h"] == hash),
            "Already uploaded (matching SHA-256)"
        );
        let count = if j.size > 1_950_000_000 {
            j.size.div_ceil(PART)
        } else {
            1
        };
        let mut src = fs::File::open(&j.local)?;
        ensure!(src.metadata()?.len() == j.size, "Source size changed");
        let keys = d.keys;
        if let Some((id, _)) = folder_paths(&d.folder_state)
            .iter()
            .find(|(_, p)| **p == j.folder)
        {
            j.entry.meta["fid"] = json!(id)
        }
        drop(d);
        if let Some(h) = j.entry.meta["h"].as_str() {
            ensure!(h == hash, "File changed while paused")
        }
        j.entry.meta["h"] = json!(hash);
        for i in j.entry.parts.len() as u64..count {
            let offset = PART * i;
            let size = if count == 1 {
                j.size
            } else {
                PART.min(j.size - offset)
            };
            self.report(j.id, offset, true)?;
            let mut meta = j.entry.meta.clone();
            if count > 1 {
                for (k, v) in [
                    ("pc", count),
                    ("pi", i),
                    ("po", offset),
                    ("ps", size),
                    ("v", 2),
                ] {
                    meta[k] = json!(v)
                }
            }
            let text = caption(&meta, j.entry.scope, &keys)?;
            let tmp = tempfile::tempdir()?;
            let staged = if count > 1 || j.entry.scope.is_some() {
                let n = if j.entry.scope.is_some() {
                    Uuid::new_v4().to_string()
                } else {
                    format!("{}.{:03}", safe(j.entry.name()), i + 1)
                };
                let path = tmp.path().join(n);
                let mut out = fs::File::create(&path)?;
                src.seek(SeekFrom::Start(offset))?;
                if let Some(s) = j.entry.scope {
                    encrypt_stream(
                        keys[s].as_ref().context("Locked drive")?,
                        &mut src,
                        size,
                        &mut out,
                    )?
                } else {
                    let written = std::io::copy(&mut (&mut src).take(size), &mut out)?;
                    ensure!(written == size, "Source truncated")
                }
                path
            } else {
                j.local.clone()
            };
            self.report(j.id, offset, true)?;
            let msg=self.td.call(json!({"@type":"sendMessage","chat_id":j.chat,"input_message_content":{"@type":"inputMessageDocument","document":{"@type":"inputFileLocal","path":staged},"disable_content_type_detection":true,"caption":formatted(text)}}))?;
            let old = num(&msg["id"]);
            let file = num(&msg["content"]["document"]["document"]["id"]);
            let sent = if msg["sending_state"].is_null() {
                msg
            } else {
                let mut elapsed = 0;
                loop {
                    if let Some(result) = self.td.sent(j.chat, old) {
                        ensure!(
                            result["@type"] == "updateMessageSendSucceeded",
                            "Telegram send failed: {}",
                            string(&result["error"]["message"])
                        );
                        break result["message"].clone();
                    }
                    let uploaded = self.td.uploaded(file).min(size);
                    self.report(j.id, offset + uploaded, false)?;
                    std::thread::sleep(Duration::from_millis(250));
                    elapsed += 1;
                    ensure!(
                        elapsed < 86400,
                        "Delivery unconfirmed. Rescan before retrying"
                    );
                }
            };
            let mid = num(&sent["id"]);
            let file = num(&sent["content"]["document"]["document"]["id"]);
            ensure!(mid > 0 && file > 0, "Unexpected response from Telegram");
            if i == 0 {
                j.entry.meta = meta
            }
            j.entry.parts.push(Part {
                mid,
                unique: string(&sent["content"]["document"]["document"]["remote"]["unique_id"])
                    .to_owned(),
                file,
                index: i,
                size,
                offset,
                thumbnail: num(&sent["content"]["document"]["thumbnail"]["file"]["id"]),
                thumb_size: num(&sent["content"]["document"]["thumbnail"]["file"]["size"]).max(0)
                    as u64,
            });
            let mut q = self.queue.lock().unwrap();
            let current = q.iter_mut().find(|x| x.id == j.id).context("Stopped")?;
            current.entry = j.entry.clone();
            current.done = offset + size;
            self.commit(&q)?;
        }
        let _guard = self.change.lock().unwrap();
        let mut d = self.drive.write().unwrap();
        ensure!(
            d.chat == j.chat && j.entry.check(),
            "Refresh this drive to see your upload"
        );
        d.files.insert(j.entry.parts[0].mid, j.entry.clone());
        self.save_drive(&d)
    }
    pub fn edit(&self, chat: i64, p: &Value) -> Result<Value> {
        let _guard = self.change.lock().unwrap();
        let id = num(&p["id"]);
        let e = self.entry(chat, id)?;
        ensure!(!e.imported, "Original Telegram caption protected");
        let mut m = e.meta.clone();
        for field in ["ar", "hd", "fv"] {
            if p[field].is_boolean() {
                m[field] = p[field].clone()
            }
        }
        if p["trash"].is_boolean() {
            m["tr"] = if p["trash"] == true {
                json!(now())
            } else {
                Value::Null
            }
        }
        if let Some(name) = p["name"].as_str() {
            ensure!(!name.is_empty(), "Name required");
            m["n"] = json!(name)
        }
        let d = self.drive.read().unwrap();
        if let Some(folder) = p["folder"].as_str() {
            m["p"] = json!(folder);
            m["fid"] = json!(folder_paths(&d.folder_state)
                .into_iter()
                .find(|(_, v)| v == folder)
                .map(|(k, _)| k))
        }
        let text = caption(&m, e.scope, &d.keys)?;
        drop(d);
        self.td.call(json!({"@type":"editMessageCaption","chat_id":chat,"message_id":id,"caption":formatted(text)}))?;
        let mut d = self.drive.write().unwrap();
        let entry = d.files.get_mut(&id).context("Missing file")?;
        entry.meta = m;
        let out = entry.ui(chat);
        self.save_drive(&d)?;
        Ok(out)
    }
}
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Backup {
    id: u64,
    chat: i64,
    source: PathBuf,
    interval: u64,
    last: u64,
}
impl Core {
    pub fn profiles(&self, chat: i64) -> Value {
        let rows = self.profiles.lock().unwrap();
        Value::Array(rows.iter().filter(|b|b.chat==chat).map(|b|json!({"id":b.id,"name":b.source.file_name().unwrap_or_default().to_string_lossy(),"interval":b.interval,"last":b.last})).collect())
    }
    pub fn backup(&self, op: &str, p: &Value) -> Result<Value> {
        let chat = num(&p["chat"]);
        let id = num(&p["id"]) as u64;
        ensure!(
            chat != 0 && chat == self.drive.read().unwrap().chat,
            "No active drive"
        );
        let source = if op == "chooseBackup" {
            rfd::FileDialog::new().pick_folder()
        } else {
            None
        };
        let mut rows = self.profiles.lock().unwrap();
        if let Some(source) = source {
            ensure!(
                !source.is_symlink() && source.is_dir(),
                "Select a folder, not an alias."
            );
            let source = source.canonicalize()?;
            let root = self.root.canonicalize()?;
            ensure!(
                !root.starts_with(&source) && !source.starts_with(&root),
                "Choose a folder that does not contain TeleDrive session data"
            );
            ensure!(
                !rows.iter().any(|b| b.chat == chat && b.source == source),
                "Folder already selected"
            );
            rows.push(Backup {
                id: now(),
                chat,
                source,
                ..Default::default()
            });
        }
        if op == "removeBackup" {
            rows.retain(|b| !(b.chat == chat && b.id == id))
        }
        if op == "scheduleBackup" {
            let hours = num(&p["hours"]);
            ensure!(matches!(hours, 0 | 1 | 24 | 168), "Invalid schedule");
            let b = rows
                .iter_mut()
                .find(|b| b.chat == chat && b.id == id)
                .context("Unknown backup")?;
            b.interval = hours as u64;
        }
        store(&self.root.join("backups"), &self.key, &*rows)?;
        drop(rows);
        Ok(self.profiles(chat))
    }
    pub fn scheduled(&self) {
        let chat = self.drive.read().unwrap().chat;
        if chat == 0 || !self.td.ready() {
            return;
        }
        let due: Vec<_> = self
            .profiles
            .lock()
            .unwrap()
            .iter()
            .filter(|v| {
                v.chat == chat
                    && v.interval != 0
                    && now().saturating_sub(v.last) >= v.interval * 3600000
            })
            .cloned()
            .collect();
        for row in due {
            if self
                .transfers("snapshot", &json!({"chat":chat,"id":row.id}))
                .is_err()
            {
                break;
            }
        }
    }
}
