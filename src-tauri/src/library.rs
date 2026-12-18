use super::*;
pub const PART: u64 = 512 * CHUNK;
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Part {
    pub mid: i64,
    pub file: i64,
    #[serde(default)]
    pub unique: String,
    pub offset: u64,
    pub size: u64,
    pub index: u64,
    pub thumbnail: i64,
    pub thumb_size: u64,
}
#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Entry {
    pub meta: Value,
    pub parts: Vec<Part>,
    pub scope: Option<usize>,
    pub imported: bool,
}
#[derive(Default, Serialize, Deserialize)]
pub struct Drive {
    pub chat: i64,
    pub files: HashMap<i64, Entry>,
    pub folder_state: Value,
    pub backups: [Option<Vec<u8>>; 2],
    pub locked: usize,
    pub broken: usize,
    pub keys: [Option<Key>; 2],
    pub encrypted: Option<usize>,
}
pub fn caption(meta: &Value, scope: Option<usize>, keys: &[Option<Key>; 2]) -> Result<String> {
    let payload = serde_json::to_string(meta)?;
    let c = if let Some(s) = scope {
        format!(
            "{}:{}",
            if s == 0 { "tde1" } else { "tdk1" },
            STANDARD.encode(seal(
                keys[s].as_ref().context("Locked drive")?,
                payload.as_bytes()
            ))
        )
    } else {
        format!("td1:{payload}")
    };
    ensure!(
        c.encode_utf16().count() <= 1024,
        "Caption too long. Shorten the name or folder path."
    );
    Ok(c)
}
fn manifest(text: &str, keys: &[Option<Key>; 2]) -> Result<(Value, Option<usize>)> {
    let (tag, body) = text.split_once(':').context("Missing caption")?;
    let (meta, scope): (Value, _) = match tag {
        "td1" => (serde_json::from_str(body)?, None),
        "tde1" | "tdk1" => {
            let s = usize::from(tag == "tdk1");
            (
                serde_json::from_slice(&open(
                    keys[s].as_ref().context("Locked")?,
                    &STANDARD.decode(body)?,
                )?)?,
                Some(s),
            )
        }
        _ => bail!("Unsupported manifest"),
    };
    ensure!(
        meta["n"].is_string()
            && meta["id"].is_string()
            && meta["s"].as_u64().is_some()
            && num(&meta["v"]) <= 2,
        "Invalid file metadata"
    );
    Ok((meta, scope))
}
pub fn classify(name: &str, mime: &str) -> u8 {
    let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "heic" | "heif" | "nef" | "arw" | "cr2"
        | "dng" | "cr3" | "avif" | "tiff" | "tif" | "webp" | "jxl" => 0,
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "flv" | "ts" => 1,
        "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a" => 2,
        "zip" | "rar" | "7z" | "tar" | "gz" => 4,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "pptx" | "pages" | "md" | "json" | "txt"
        | "csv" => 3,
        _ => match mime.split('/').next() {
            Some("image") => 0,
            Some("video") => 1,
            Some("audio") => 2,
            Some("text") => 3,
            _ => 5,
        },
    }
}
impl Part {
    pub fn has_thumbnail(&self) -> bool {
        self.thumbnail > 0 && (1..2 * CHUNK).contains(&self.thumb_size)
    }
}
impl Entry {
    pub fn size(&self) -> u64 {
        self.meta["s"].as_u64().unwrap_or(0)
    }
    pub fn name(&self) -> &str {
        string(&self.meta["n"])
    }
    pub fn check(&mut self) -> bool {
        self.parts.sort_by_key(|p| p.index);
        let size = self.size();
        let mut end = 0;
        if self.parts.len() as u64 != self.meta["pc"].as_u64().unwrap_or(1).max(1) {
            return false;
        }
        for (i, p) in self.parts.iter().enumerate() {
            if i as u64 != p.index
                || p.offset != end
                || p.size > size.saturating_sub(end)
                || p.file <= 0
            {
                return false;
            }
            end += p.size;
        }
        end == size && size <= 16 * 1024 * 1024 * 1024 * 1024
    }
    pub fn ui(&self, chat: i64) -> Value {
        let m = &self.meta;
        let id = self.parts[0].mid;
        let t = classify(self.name(), string(&m["m"]));
        let d = num(&m["d"]) / 1000;
        let base = format!("media://localhost/{chat}/{id}");
        json!({"id":id,"name":self.name(),"type":t,"size":self.size(),"path":string(&m["p"]),"added":num(&m["ct"]),"trash":num(&m["tr"])>0,"fav":m["fv"]==true,"archived":m["ar"]==true,"hidden":m["hd"]==true,"secure":self.scope.is_some(),"length":if d>0{format!("{}:{:02}",d/60,d%60)}else{String::new()},"url":format!("{base}/preview"),"hasThumb":self.parts[0].has_thumbnail(),"thumb":if t==0||t==1{Some(format!("{base}/thumb"))}else{None}})
    }
}
pub fn folder_paths(state: &Value) -> HashMap<String, String> {
    let mut paths = HashMap::new();
    if let Some(entries) = state["f"].as_array() {
        for _ in 0..64 {
            let before = paths.len();
            for e in entries {
                if num(&e["tr"]) > 0 {
                    continue;
                }
                let parent = string(&e["p"]);
                let n = string(&e["n"]);
                let name = if parent.is_empty() {
                    n.to_owned()
                } else if let Some(p) = paths.get(parent) {
                    format!("{p}/{n}")
                } else {
                    continue;
                };
                paths.insert(string(&e["id"]).to_owned(), name);
            }
            if paths.len() == before {
                break;
            }
        }
    }
    paths
}
impl Drive {
    pub fn ui(&self) -> Value {
        let mut folders: Vec<_> = folder_paths(&self.folder_state).into_values().collect();
        folders.sort();
        folders.dedup();
        json!({"chat":self.chat,"files":self.files.values().map(|f|f.ui(self.chat)).collect::<Vec<_>>(),"folders":folders,"locked":self.locked,"broken":self.broken,"encrypted":self.encrypted.is_some(),"hasBackup":self.backups.iter().any(Option::is_some)})
    }
    pub fn insert_all(&mut self, entries: HashMap<String, Entry>) {
        let paths = folder_paths(&self.folder_state);
        for mut e in entries.into_values() {
            if !e.check() {
                self.broken += 1;
                continue;
            }
            if let Some(p) = paths.get(string(&e.meta["fid"])) {
                e.meta["p"] = json!(p)
            }
            self.files.insert(e.parts[0].mid, e);
        }
    }
    fn consume(&mut self, v: &Value, entries: &mut HashMap<String, Entry>) -> Result<()> {
        let mid = num(&v["id"]);
        let c = &v["content"];
        let doc = &c["document"];
        let name = string(&doc["file_name"]);
        let text = string(&c["caption"]["text"]);
        let file = num(&doc["document"]["id"]);
        let (m, scope, imported) = if text.starts_with("td1:")
            || text.starts_with("tde1:")
            || text.starts_with("tdk1:")
        {
            if text.starts_with("tde1:") || text.starts_with("tdk1:") {
                let s = usize::from(text.starts_with("tdk1:"));
                self.encrypted = Some(self.encrypted.unwrap_or(0).max(s));
                if self.keys[s].is_none() {
                    self.locked += 1;
                    return Ok(());
                }
            }
            let (m, s) = manifest(text, &self.keys)?;
            (m, s, false)
        } else {
            if text.starts_with("#teledrive-")
                || text.starts_with("td")
                    && text
                        .split(':')
                        .next()
                        .is_some_and(|k| k.ends_with(|c: char| c.is_ascii_digit()))
                || name.starts_with("teledrive.index.")
            {
                return Ok(());
            }
            let ts = num(&v["date"]) * 1000;
            (
                json!({"id":format!("import-{mid}"),"n":name,"m":doc["mime_type"],"s":doc["document"]["size"],"ct":ts,"mt":ts,"p":""}),
                None,
                true,
            )
        };
        let split = num(&m["pc"]) > 1;
        let index = m["pi"].as_u64().unwrap_or(0);
        let part = Part {
            mid,
            file,
            index,
            offset: m["po"].as_u64().unwrap_or(0),
            size: m[if split { "ps" } else { "s" }]
                .as_u64()
                .context("Missing part size")?,
            unique: string(&doc["document"]["remote"]["unique_id"]).to_owned(),
            thumbnail: num(&doc["thumbnail"]["file"]["id"]),
            thumb_size: num(&doc["thumbnail"]["file"]["size"]) as u64,
        };
        let e = entries
            .entry(string(&m["id"]).to_string())
            .or_insert_with(|| Entry {
                meta: m.clone(),
                parts: vec![],
                scope,
                imported,
            });
        if e.parts.iter().any(|p| p.index == index) {
            return Ok(());
        }
        ensure!(
            e.scope == scope && e.size() == m["s"].as_u64().unwrap_or_default(),
            "Part metadata mismatch"
        );
        if index == 0 {
            e.meta = m;
        }
        e.parts.push(part);
        Ok(())
    }
}
impl Core {
    pub fn scan(&self, chat: i64, password: &str) -> Result<Value> {
        let _guard = self.change.lock().unwrap();
        ensure!(self.td.ready(), "Sign in first");
        ensure!(chat < 0, "Choose a private channel");
        let info = self.td.call(json!({"@type":"getChat","chat_id":chat}))?;
        ensure!(info["type"]["is_channel"] == true, "Select a channel");
        let mut d = Drive {
            chat,
            ..Default::default()
        };
        if let Ok(old) = self.load_drive(chat) {
            d.keys = old.keys
        }
        if !password.is_empty() {
            ensure!(
                self.drive.read().unwrap().chat == chat,
                "Rescan before restoring a different drive"
            );
            let mut found = false;
            for b in self.drive.read().unwrap().backups.iter().flatten() {
                if let Ok((s, k)) = recover(b, password) {
                    d.keys[s] = Some(k);
                    found = true;
                }
            }
            ensure!(found, "Unable to recover a key. Check your passphrase.");
        }
        let mut cursor = 0;
        let mut grouped = HashMap::new();
        let mut seen = 0;
        self.scanned.store(0, Ordering::Relaxed);
        loop {
            let r=self.td.call(json!({"@type":"getChatHistory","chat_id":chat,"from_message_id":cursor,"offset":0,"limit":100,"only_local":false}))?;
            let batch = r["messages"].as_array().context("No history")?;
            if batch.is_empty() {
                break;
            }
            let before = cursor;
            for v in batch {
                let mid = num(&v["id"]);
                if mid <= 0 || (cursor != 0 && mid >= cursor) {
                    continue;
                }
                cursor = mid;
                seen += 1;
                if v["content"]["@type"] != "messageDocument" {
                    continue;
                }
                let doc = &v["content"]["document"];
                let file = &doc["document"];
                let size = num(&file["size"]);
                let caption = string(&v["content"]["caption"]["text"]);
                match string(&doc["file_name"]) {
                    "teledrive.keybackup" if !caption.starts_with("td1:") => {
                        let scope = usize::from(caption.contains("#drivekey"));
                        d.encrypted = Some(d.encrypted.unwrap_or(0).max(scope));
                        if d.backups[scope].is_none() && (1..4096).contains(&size) {
                            d.backups[scope] =
                                Some(self.td.part(num(&file["id"]), 0, size as u64)?)
                        }
                    }
                    "teledrive.folders.json" if !caption.starts_with("td1:") => {
                        if d.folder_state.is_null() && (1..32 * 1024 * 1024).contains(&size) {
                            let b = self.td.part(num(&file["id"]), 0, size as u64)?;
                            let data = if b.starts_with(b"TDFS") {
                                d.keys.iter().flatten().find_map(|k| open(k, &b[4..]).ok())
                            } else {
                                Some(b)
                            };
                            if let Some(raw) = data {
                                d.folder_state = serde_json::from_slice(&raw)?
                            } else {
                                d.locked += 1
                            }
                        }
                    }
                    _ => {
                        if d.consume(v, &mut grouped).is_err() {
                            d.broken += 1
                        }
                    }
                }
            }
            self.scanned.store(seen, Ordering::Relaxed);
            if cursor == before {
                break;
            }
        }
        d.insert_all(grouped);
        self.save_drive(&d)?;
        let result = d.ui();
        *self.drive.write().unwrap() = d;
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manifest_roundtrip() {
        let keys = [Some([7; 32]), Some([8; 32])];
        let m = json!({"id":"1","n":"旅行.HEIC","s":8,"future":42});
        for s in [None, Some(0), Some(1)] {
            let c = caption(&m, s, &keys).unwrap();
            let decoded = manifest(&c, &keys).unwrap();
            assert_eq!(decoded, (m.clone(), s));
            if s.is_some() {
                assert!(manifest(&c, &[None, None]).is_err())
            }
        }
    }
    #[test]
    fn partial_rejected() {
        let mut d = Drive::default();
        let mut g = HashMap::new();
        for i in [1, 0] {
            let m = json!({"id":"x","v":2,"n":"A.mov","s":12,"pc":2,"pi":i,"po":i*6,"ps":6,"fid":"child"});
            d.consume(&json!({"id":i+5,"content":{"caption":{"text":format!("td1:{m}")},"document":{"document":{"id":i+1}}}}),&mut g).unwrap();
            assert_eq!(g.get_mut("x").unwrap().check(), i == 0)
        }
        d.folder_state = json!({"f":[{"id":"child","n":"B","p":"parent"},{"id":"parent","n":"A"}]});
        d.insert_all(g);
        assert_eq!(d.files[&5].meta["p"], "A/B")
    }
}
