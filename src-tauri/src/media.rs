use super::*;
use std::sync::atomic::AtomicBool;

use core_foundation::{
    base::TCFType,
    data::{CFData, CFDataRef},
};
use rusqlite::{params, Connection, OptionalExtension};
use tauri::http::{Request, Response};

#[derive(Default)]
pub struct Thumbnails {
    active: Mutex<HashMap<i64, Arc<AtomicBool>>>,
    // Separate from the range locks: generating a thumbnail can itself read ranges.
    lanes: [Mutex<()>; 32],
}
impl Thumbnails {
    pub fn cancel(&self, ticket: i64) {
        if let Some(flag) = self.active.lock().unwrap().get(&ticket) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}
fn check_cancelled(cancel: &AtomicBool) -> Result<()> {
    ensure!(
        !cancel.load(Ordering::Relaxed),
        "Thumbnail no longer needed"
    );
    Ok(())
}

pub struct Cache {
    db: Connection,
    key: Key,
}
impl Cache {
    pub fn new(path: &Path, key: Key) -> Result<Self> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;
 CREATE TABLE IF NOT EXISTS chunks(id TEXT PRIMARY KEY,thumb INTEGER, at INTEGER, data BLOB);
 CREATE INDEX IF NOT EXISTS access ON chunks(thumb,at);",
        )?;
        Ok(Self { db, key })
    }
    pub fn get(&self, id: &str) -> Result<Option<Vec<u8>>> {
        let row = self
            .db
            .prepare_cached("SELECT at,data FROM chunks WHERE id=?")?
            .query_row([id], |r| {
                let at: u64 = r.get(0)?;
                let data = r.get_ref(1)?.as_blob()?;
                Ok((at, open(&self.key, data).ok()))
            })
            .optional()?;
        let Some((at, bytes)) = row else {
            return Ok(None);
        };
        // Expiry is in days. Avoid rewriting a SQLite page for every video
        // range hit or every revisit to the same row of thumbnails.
        let time = now();
        if bytes.is_some() && time.saturating_sub(at) >= 60_000 {
            self.db
                .prepare_cached("UPDATE chunks SET at=? WHERE id=?")?
                .execute(params![time, id])?;
        }
        Ok(bytes)
    }
    fn contains(&self, id: &str) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached("SELECT 1 FROM chunks WHERE id=?")?
            .exists([id])?)
    }
    pub fn put(&self, id: &str, data: &[u8], thumb: bool) -> Result<()> {
        self.db
            .prepare_cached("INSERT OR REPLACE INTO chunks VALUES(?,?,?,?)")?
            .execute(params![id, thumb, now(), seal(&self.key, data)])?;
        Ok(())
    }
    pub fn size(&self) -> u64 {
        self.db
            .query_row(
                "SELECT coalesce(sum(length(data)),0) FROM chunks",
                [],
                |r| r.get(0),
            )
            .unwrap_or_default()
    }
    pub fn clean(&self, limit: u64, days: u64) -> Result<()> {
        if limit == 0 {
            self.db
                .execute_batch("DELETE FROM chunks; PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
            return Ok(());
        }
        self.db.execute(
            "DELETE FROM chunks WHERE at < ?",
            [now().saturating_sub(days * 86400000)],
        )?;
        for (thumb, budget) in [(true, 500 * CHUNK), (false, limit)] {
            self.db.execute("DELETE FROM chunks WHERE id IN (SELECT id FROM (SELECT id, sum(length(data)) OVER(ORDER BY at DESC,rowid DESC) AS used FROM chunks WHERE thumb=?) WHERE used>?)",params![thumb,budget])?;
        }
        Ok(())
    }
}
pub fn range(header: Option<&str>, len: u64) -> Result<(u64, u64)> {
    ensure!(len > 0, "Empty file");
    let Some(h) = header else { return Ok((0, len)) };
    let (a, b) = h
        .strip_prefix("bytes=")
        .context("Invalid range")?
        .split_once('-')
        .context("Invalid range")?;
    let start = if a.is_empty() {
        len.saturating_sub(b.parse()?)
    } else {
        a.parse()?
    };
    let end = if a.is_empty() || b.is_empty() {
        len
    } else {
        len.min(b.parse::<u64>()?.saturating_add(1))
    };
    ensure!(start < end, "Range outside file");
    Ok((start, end))
}
extern "C" {
    fn TDCreatePreview(bytes: *const u8, length: usize, small: bool) -> CFDataRef;
}
fn render_image(src: &[u8], small: bool, ext: &str) -> Result<Vec<u8>> {
    // SAFETY: the synchronous ImageIO bridge borrows src only until return.
    // Its non-null result is retained once and transferred to CFData.
    let data = unsafe { TDCreatePreview(src.as_ptr(), src.len(), small) };
    if !data.is_null() {
        let jpeg = unsafe { CFData::wrap_under_create_rule(data) };
        return Ok(jpeg.bytes().to_vec());
    }
    // Keep the previous converter for formats ImageIO could not thumbnail.
    sips_image(src, small, ext)
}
fn sips_image(src: &[u8], small: bool, ext: &str) -> Result<Vec<u8>> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join(format!("source.{ext}"));
    fs::write(&path, src)?;
    let dest = tmp.path().join("preview.jpg");
    let mut cmd = std::process::Command::new("/usr/bin/sips");
    if small {
        cmd.args(["-Z", "800"]);
    }
    let r = cmd
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "96"])
        .arg(path)
        .arg("--out")
        .arg(&dest)
        .output()?;
    ensure!(r.status.success(), "macOS cannot decode this image");
    Ok(fs::read(dest)?)
}
const VIDEO_BATCH: u64 = 4 * CHUNK;
const VIDEO_AHEAD: u64 = 24 * CHUNK;

#[derive(Clone, Copy, PartialEq)]
enum ReadMode {
    Regular,
    Stream,
    Warm,
    Cached,
    Photo,
}

#[derive(Default)]
pub struct Playback {
    ahead: u64,
    received: u64,
    foreground: Arc<AtomicBool>,
    // WebKit frequently reads ~250 KB at a time. Hold only the last eight
    // decrypted 1 MiB blocks for the active player, never the full movie.
    hot: std::collections::VecDeque<(String, Vec<u8>)>,
    photos: Arc<AtomicBool>,
    active: Option<(i64, i64)>,
    session: Option<(i64, i64)>,
    window: Option<(u64, u64)>,
    cancel: Arc<AtomicBool>,
    running: bool,
}

impl Playback {
    pub fn busy(&self) -> bool {
        self.active.is_some()
    }
    pub fn clear_memory(&mut self) {
        self.hot.clear();
        self.photos.store(true, Ordering::Relaxed);
        self.cancel.store(true, Ordering::Relaxed);
        self.window = None;
    }
    fn remember(&mut self, id: String, bytes: &[u8]) {
        if self.hot.len() >= 8 {
            self.hot.pop_front();
        }
        self.hot.push_back((id, bytes.to_vec()));
    }
}
impl Core {
    pub fn stream_stats(&self, chat: i64, id: i64, ahead: i64) -> Result<Value> {
        let mut p = self.player.lock().unwrap();
        if p.active != Some((chat, id)) {
            return Ok(Value::Null);
        }
        if ahead > 0 {
            p.ahead = (ahead.clamp(4, 64) as u64) * CHUNK;
        }
        Ok(
            json!({"bytes":p.received,"ahead":p.ahead,"memory":p.hot.iter().map(|(_,b)|b.len()).sum::<usize>()}),
        )
    }

    pub fn playback(&self, chat: i64, id: i64, enabled: bool, closing: bool) -> Result<Value> {
        if enabled {
            let entry = self.entry(chat, id)?;
            ensure!(
                classify(entry.name(), string(&entry.meta["m"])) == 1,
                "Not a video"
            );
        }
        let mut player = self.player.lock().unwrap();
        if enabled || player.session == Some((chat, id)) {
            player.clear_memory();
            // Pausing a WebKit media element does not invalidate its pending HTTP
            // response. Only interrupt it on close or replacement.
            if closing || player.session != Some((chat, id)) {
                player.foreground.store(true, Ordering::Relaxed);
                player.foreground = Arc::default();
            }
            player.session = (!closing).then_some((chat, id));
            player.ahead = VIDEO_AHEAD;
            player.received = 0;
            player.cancel = Arc::default();
            player.active = enabled.then_some((chat, id));
            player.window = None;
        }
        Ok(Value::Null)
    }

    // Only one producer follows the player's actual byte requests. A seek
    // replaces its target and closing the viewer drops all pending work.
    fn buffer_video(
        self: &Arc<Self>,
        chat: i64,
        mid: i64,
        end: u64,
        len: u64,
        session: &Arc<AtomicBool>,
    ) {
        let start = end.next_multiple_of(CHUNK).min(len);
        let mut p = self.player.lock().unwrap();
        if p.active != Some((chat, mid)) || !Arc::ptr_eq(session, &p.cancel) || start >= len {
            return;
        }
        let target = (start + p.ahead).min(len);
        let cursor = match p.window {
            Some((cursor, old_end)) if start <= old_end && target >= old_end => cursor.max(start),
            _ => start,
        };
        p.window = Some((cursor, target));
        if p.running || cursor >= target {
            return;
        }
        p.running = true;
        drop(p);
        let core = self.clone();
        std::thread::spawn(move || core.fill_buffer());
    }
    fn fill_buffer(&self) {
        loop {
            let (key, start, end, cancel) = {
                let mut p = self.player.lock().unwrap();
                let (Some(key), Some((start, stop))) = (p.active, p.window) else {
                    p.running = false;
                    return;
                };
                if start >= stop {
                    p.running = false;
                    return;
                }
                let end = stop.min(start + VIDEO_BATCH);
                p.window = Some((end, stop));
                (key, start, end, p.cancel.clone())
            };
            let (chat, mid) = key;
            let result = self
                .entry(chat, mid)
                .and_then(|e| self.read_blocks(chat, &e, start, end, &cancel, ReadMode::Warm));
            if result.is_err() {
                // Speculation is best effort. Let the foreground request retry.
                let mut p = self.player.lock().unwrap();
                if Arc::ptr_eq(&p.cancel, &cancel)
                    && p.window.is_some_and(|(cursor, _)| cursor == end)
                {
                    p.window = None;
                }
            }
        }
    }

    pub fn read(&self, chat: i64, e: &Entry, start: u64, end: u64) -> Result<Vec<u8>> {
        self.read_cancelable(chat, e, start, end, &AtomicBool::new(false))
    }
    fn read_cancelable(
        &self,
        chat: i64,
        e: &Entry,
        start: u64,
        end: u64,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>> {
        self.read_blocks(chat, e, start, end, cancel, ReadMode::Regular)
    }
    fn read_blocks(
        &self,
        chat: i64,
        e: &Entry,
        start: u64,
        end: u64,
        cancel: &AtomicBool,
        mode: ReadMode,
    ) -> Result<Vec<u8>> {
        let warm = mode == ReadMode::Warm;
        let stream = mode == ReadMode::Stream;
        let fetch = |file, offset, len| {
            if mode == ReadMode::Regular {
                return self.td.part(file, offset, len);
            }
            ensure!(mode != ReadMode::Cached, "Not cached");
            let bytes = self.td.stream_part(
                file,
                offset,
                len,
                cancel,
                if warm {
                    26
                } else if mode == ReadMode::Photo {
                    6
                } else {
                    32
                },
            )?;
            let mut p = self.player.lock().unwrap();
            if std::ptr::eq(cancel, p.foreground.as_ref())
                || std::ptr::eq(cancel, p.cancel.as_ref())
            {
                p.received += len;
            }
            Ok(bytes)
        };
        ensure!(start <= end && end <= e.size(), "Invalid range");
        let video = classify(e.name(), string(&e.meta["m"])) == 1;
        let mut out = Vec::new();
        for part in e
            .parts
            .iter()
            .filter(|p| p.offset < end && p.offset + p.size > start)
        {
            let a = start.saturating_sub(part.offset);
            let b = (end - part.offset).min(part.size);
            let mut pos = a;
            while pos < b {
                check_cancelled(cancel)?;
                let idx = pos / CHUNK;
                let off = idx * CHUNK;
                let n = (part.size - off).min(CHUNK);
                let id = format!("{chat}:{}:{}:{idx}", part.mid, part.file);
                if stream {
                    let p = self.player.lock().unwrap();
                    if let Some((_, block)) = p.hot.iter().rev().find(|(k, _)| k == &id) {
                        let stop = (off + n).min(b);
                        out.extend_from_slice(
                            block
                                .get((pos - off) as usize..(stop - off) as usize)
                                .context("Invalid memory range")?,
                        );
                        pos = stop;
                        continue;
                    }
                }
                if warm && self.cache.lock().unwrap().contains(&id)? {
                    pos = off + n;
                    continue;
                }
                let hit = self.cache.lock().unwrap().get(&id)?;
                let data = if let Some(block) = hit {
                    block
                } else {
                    ensure!(mode != ReadMode::Cached, "Preview no longer cached");
                    let _guard = self.lanes[(part.file as usize) % 16].lock().unwrap();
                    check_cancelled(cancel)?;
                    let again = self.cache.lock().unwrap().get(&id)?;
                    if let Some(block) = again {
                        block
                    } else {
                        let (file_id, _, _) = self.td.document(
                            chat,
                            part,
                            (mode != ReadMode::Regular).then_some(cancel),
                        )?;
                        check_cancelled(cancel)?;
                        // One TDLib round trip per contiguous missing span. Keep
                        // the existing 1 MiB cache keys and encrypted frame layout.
                        let mut stop = off + n;
                        if video {
                            let limit = b
                                .next_multiple_of(CHUNK)
                                .min(part.size)
                                .min(off + VIDEO_BATCH);
                            while stop < limit {
                                let next =
                                    format!("{chat}:{}:{}:{}", part.mid, part.file, stop / CHUNK);
                                if self.cache.lock().unwrap().contains(&next)? {
                                    break;
                                }
                                stop = (stop + CHUNK).min(limit);
                            }
                        }
                        let bytes = if let Some(s) = e.scope {
                            let d = self.drive.read().unwrap();
                            ensure!(d.chat == chat, "Drive changed");
                            let k = d.keys[s].context("Locked file")?;
                            drop(d);
                            let header_id = format!("{chat}:{}:{}:header", part.mid, part.file);
                            let hit = self.cache.lock().unwrap().get(&header_id)?;
                            let head = if let Some(h) = hit {
                                h
                            } else {
                                let h = fetch(file_id, 0, 13)?;
                                self.cache.lock().unwrap().put(&header_id, &h, false)?;
                                h
                            };
                            check_cancelled(cancel)?;
                            let frames = (stop - off).div_ceil(CHUNK);
                            let raw =
                                fetch(file_id, 13 + idx * (CHUNK + 20), stop - off + frames * 20)?;
                            let mut plain = Vec::with_capacity((stop - off) as usize);
                            for (i, block) in raw.chunks((CHUNK + 20) as usize).enumerate() {
                                let index = idx + i as u64;
                                plain.extend_from_slice(&frame(
                                    &k,
                                    &head,
                                    index as u32,
                                    (index + 1) * CHUNK >= part.size,
                                    block,
                                )?);
                            }
                            plain
                        } else {
                            fetch(file_id, off, stop - off)?
                        };
                        ensure!(
                            bytes.len() == (stop - off) as usize,
                            "Truncated Telegram document"
                        );
                        for (i, block) in bytes.chunks(CHUNK as usize).enumerate() {
                            let key =
                                format!("{chat}:{}:{}:{}", part.mid, part.file, idx + i as u64);
                            self.cache.lock().unwrap().put(&key, block, false)?;
                        }
                        bytes
                    }
                };
                let n = data.len() as u64;
                ensure!(n > pos - off, "Truncated cached block");
                if warm {
                    pos = off + n;
                    continue;
                }
                if stream && (pos > off || b < off + n) {
                    let mut p = self.player.lock().unwrap();
                    if std::ptr::eq(cancel, p.foreground.as_ref()) {
                        for (i, block) in data.chunks(CHUNK as usize).enumerate() {
                            p.remember(
                                format!("{chat}:{}:{}:{}", part.mid, part.file, idx + i as u64),
                                block,
                            );
                        }
                    }
                }
                if pos == off && pos == a && b - pos == n && end - start == n {
                    return Ok(data);
                }
                if out.is_empty() {
                    out.reserve_exact((end - start) as usize);
                }
                let take = (b - pos).min(n - (pos - off)) as usize;
                let i = (pos - off) as usize;
                out.extend_from_slice(data.get(i..i + take).context("Invalid cached range")?);
                pos += take as u64;
            }
        }
        ensure!(warm || out.len() == (end - start) as usize, "Missing part");
        Ok(out)
    }
    pub fn warm_photos(&self, chat: i64, ids: &Value) -> Result<Value> {
        let cancel = {
            let mut p = self.player.lock().unwrap();
            p.photos.store(true, Ordering::Relaxed);
            if p.busy() {
                return Ok(Value::Null);
            }
            p.photos = Arc::default();
            p.photos.clone()
        };
        for id in ids.as_array().into_iter().flatten().take(2) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let e = self.entry(chat, num(id))?;
            if e.size() <= 8 * CHUNK && classify(e.name(), string(&e.meta["m"])) == 0 {
                let _ = self.image(chat, &e, false, &extension(&e)?, &cancel, ReadMode::Photo);
            }
        }
        Ok(Value::Null)
    }
    pub fn cached_files(&self, chat: i64) -> Result<Value> {
        let keys = {
            let cache = self.cache.lock().unwrap();
            let mut stmt = cache.db.prepare("SELECT id FROM chunks WHERE thumb=0")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            rows.collect::<rusqlite::Result<std::collections::HashSet<_>>>()?
        };
        let d = self.drive.read().unwrap();
        ensure!(chat == d.chat && chat != 0, "Drive changed");
        let mut available = Vec::new();
        for (id, e) in &d.files {
            let Some(first) = e.parts.first() else {
                continue;
            };
            if keys.contains(&format!("image:{chat}:{}:{}:false", first.mid, first.file))
                || (e.size() > 0
                    && e.parts.iter().all(|part| {
                        (0..part.size.div_ceil(CHUNK)).all(|i| {
                            keys.contains(&format!("{chat}:{}:{}:{i}", part.mid, part.file))
                        })
                    }))
            {
                available.push(*id);
            }
        }
        Ok(json!(available))
    }
    pub fn thumbnail(&self, chat: i64, id: i64, ticket: i64) -> Result<Vec<u8>> {
        let e = self.entry(chat, id)?;
        ensure!(
            classify(e.name(), string(&e.meta["m"])) <= 1,
            "No thumbnail"
        );
        let ext = extension(&e)?;
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut jobs = self.thumbnails.active.lock().unwrap();
            ensure!(!jobs.contains_key(&ticket), "Duplicate thumbnail request");
            jobs.insert(ticket, cancel.clone());
        }
        let result = self.image(chat, &e, true, &ext, &cancel, ReadMode::Regular);
        self.thumbnails.active.lock().unwrap().remove(&ticket);
        result.map(|(bytes, _)| bytes)
    }
    fn image(
        &self,
        chat: i64,
        e: &Entry,
        thumb: bool,
        ext: &str,
        cancel: &AtomicBool,
        mode: ReadMode,
    ) -> Result<(Vec<u8>, String)> {
        let p = &e.parts[0];
        let key = format!("image:{chat}:{}:{}:{thumb}", p.mid, p.file);
        if let Some(b) = self.cache.lock().unwrap().get(&key)? {
            return Ok((b, "image/jpeg".into()));
        }
        let _lane = if thumb {
            let lane = self.thumbnails.lanes[p.file as usize % 32].lock().unwrap();
            check_cancelled(cancel)?;
            if let Some(b) = self.cache.lock().unwrap().get(&key)? {
                return Ok((b, "image/jpeg".into()));
            }
            Some(lane)
        } else {
            None
        };
        if thumb && p.has_thumbnail() {
            let (_, thumb_id, thumb_size) = self.td.document(chat, p, Some(cancel))?;
            check_cancelled(cancel)?;
            if thumb_id > 0 && (1..2 * CHUNK).contains(&thumb_size) {
                if let Ok(b) = self.td.part(thumb_id, 0, thumb_size) {
                    self.cache.lock().unwrap().put(&key, &b, true)?;
                    return Ok((b, "image/jpeg".into()));
                }
            }
        }
        let kind = classify(e.name(), string(&e.meta["m"]));
        if kind == 1 {
            let converter = ffmpeg()?;
            let b = self.read_cancelable(chat, e, 0, e.size().min(3 * CHUNK), cancel)?;
            check_cancelled(cancel)?;
            let tmp = tempfile::tempdir()?;
            let file = tmp.path().join("video.mov");
            fs::write(&file, b)?;
            let data = std::process::Command::new(converter)
                .args([
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "file,pipe",
                    "-format_whitelist",
                    "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,avi,flv,mpegts,mpeg",
                    "-i",
                ])
                .arg(file)
                .args([
                    "-vframes",
                    "1",
                    "-vf",
                    "scale=640:-1",
                    "-f",
                    "image2pipe",
                    "-vcodec",
                    "mjpeg",
                    "-",
                ])
                .output()?
                .stdout;
            ensure!(!data.is_empty(), "Missing video cover");
            self.cache.lock().unwrap().put(&key, &data, true)?;
            return Ok((data, "image/jpeg".into()));
        }
        ensure!(
            e.size() <= 256 * CHUNK,
            "Image too large for inline display"
        );
        ensure!(
            !thumb || e.size() <= 24 * CHUNK,
            "Open the original to preview large images"
        );
        let src = self.read_blocks(chat, e, 0, e.size(), cancel, mode)?;
        check_cancelled(cancel)?;
        if !thumb
            && matches!(
                ext,
                "jpg" | "jpeg" | "png" | "gif" | "webp" | "avif" | "bmp"
            )
        {
            return Ok((
                src,
                mime_guess::from_ext(ext)
                    .first_or_octet_stream()
                    .to_string(),
            ));
        }
        let data = render_image(&src, thumb, ext)?;
        self.cache.lock().unwrap().put(&key, &data, thumb)?;
        Ok((data, "image/jpeg".into()))
    }
    pub fn media(self: &Arc<Self>, r: Request<Vec<u8>>) -> Result<Response<Vec<u8>>> {
        let mut fields = r.uri().path().trim_start_matches('/').split('/');
        let chat = fields.next().context("chat")?.parse::<i64>()?;
        let mid = fields.next().context("id")?.parse::<i64>()?;
        let mode = fields.next().unwrap_or("");
        let e = self.entry(chat, mid)?;
        let ext = extension(&e)?;
        let t = classify(e.name(), string(&e.meta["m"]));
        let head = r.method() == "HEAD";
        let builder = Response::builder()
            .header("Access-Control-Allow-Origin", "tauri://localhost")
            .header("X-Content-Type-Options", "nosniff")
            .header("Cache-Control", "no-store");
        if t == 0 || mode == "thumb" {
            let (bytes, mime) = self.image(
                chat,
                &e,
                mode == "thumb",
                &ext,
                &AtomicBool::new(false),
                if mode == "cached" {
                    ReadMode::Cached
                } else {
                    ReadMode::Regular
                },
            )?;
            return Ok(builder
                .header("Content-Type", mime)
                .header("Content-Length", bytes.len())
                .body(if head { vec![] } else { bytes })?);
        }
        let len = e.size();
        let h = r.headers().get("range").and_then(|h| h.to_str().ok());
        let Ok((a, mut b)) = range(h, len) else {
            return Ok(builder
                .status(416)
                .header("Content-Range", format!("bytes */{len}"))
                .body(vec![])?);
        };
        let mime = match t {
            1 | 2 => {
                let m = mime_guess::from_ext(&ext)
                    .first_or_octet_stream()
                    .to_string();
                if m.starts_with("audio/") || m.starts_with("video/") {
                    m
                } else {
                    "application/octet-stream".into()
                }
            }
            3 if ext == "pdf" => "application/pdf".into(),
            _ => "application/octet-stream".into(),
        };
        if !head && (t == 1 || t == 2) {
            b = b.min(a + VIDEO_BATCH)
        }
        if !head && t == 3 && ext != "pdf" {
            b = b.min(a + 256000)
        }
        ensure!(
            b - a <= 128 * CHUNK || head,
            "Use Download to open very large documents"
        );
        let mut res = builder
            .header("Accept-Ranges", "bytes")
            .header("Content-Type", mime);
        if h.is_some() || b < len {
            res = res
                .status(206)
                .header("Content-Range", format!("bytes {a}-{}/{len}", b - 1))
        }
        let session = if t == 1 && mode != "cached" {
            let p = self.player.lock().unwrap();
            (p.session == Some((chat, mid))).then(|| (p.foreground.clone(), p.cancel.clone()))
        } else {
            None
        };
        let body = if head {
            vec![]
        } else if mode == "cached" {
            self.read_blocks(chat, &e, a, b, &AtomicBool::new(false), ReadMode::Cached)?
        } else if let Some((token, epoch)) = session {
            let data = self.read_blocks(chat, &e, a, b, &token, ReadMode::Stream)?;
            if b - a >= 64 * 1024 {
                self.buffer_video(chat, mid, b, len, &epoch);
            }
            data
        } else {
            self.read(chat, &e, a, b)?
        };
        Ok(res.header("Content-Length", b - a).body(body)?)
    }
}
fn extension(e: &Entry) -> Result<String> {
    let ext = e
        .name()
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .unwrap_or("")
        .to_ascii_lowercase();
    ensure!(
        ext.len() <= 16 && ext.chars().all(|c| c.is_ascii_alphanumeric()),
        "Invalid extension"
    );
    Ok(ext)
}
pub fn ffmpeg() -> Result<&'static str> {
    ["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"]
        .into_iter()
        .find(|p| Path::new(p).exists())
        .context("FFmpeg not installed")
}
fn compatible_copy(input: &Path, output: &Path, audio: bool) -> Result<()> {
    // Limit input protocols and demuxers to standalone media, never playlists.
    let mut cmd = std::process::Command::new(ffmpeg()?);
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,avi,flv,mpegts,mpeg,ogg,flac,mp3,wav,aac,asf",
        "-threads",
        "2",
        "-i",
    ])
    .arg(input);
    if audio {
        cmd.args(["-vn"]);
    } else {
        cmd.args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-threads",
            "3",
            "-crf",
            "18",
            "-pix_fmt",
            "yuv420p",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
        ]);
    }
    let r = cmd
        .args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
        .arg(output)
        .output()?;
    ensure!(
        r.status.success(),
        "Unable to convert this codec. Try the original in Quick Look."
    );
    Ok(())
}
impl Core {
    pub fn quicklook(&self, chat: i64, id: i64, convert: bool) -> Result<Value> {
        let entry = self.entry(chat, id)?;
        let ext = entry
            .name()
            .rsplit_once('.')
            .map(|(_, s)| s)
            .unwrap_or("bin");
        ensure!(
            ext.len() <= 16 && ext.chars().all(|c| c.is_ascii_alphanumeric()),
            "Unsupported extension"
        );
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join(format!("Preview.{ext}"));
        let mut out = fs::File::create(&source)?;
        ensure!(
            fs2::available_space(tmp.path())?
                > entry.size().saturating_mul(if convert { 3 } else { 2 }),
            "Insufficient space for this temporary preview"
        );
        for offset in (0..entry.size()).step_by(CHUNK as usize) {
            out.write_all(&self.read(chat, &entry, offset, (offset + CHUNK).min(entry.size()))?)?;
        }
        drop(out);
        let target = if convert {
            let audio = classify(entry.name(), string(&entry.meta["m"])) == 2;
            let path = tmp.path().join(if audio {
                "Playback.m4a"
            } else {
                "Playback.mp4"
            });
            compatible_copy(&source, &path, audio)?;
            path
        } else {
            source
        };
        let result = std::process::Command::new("/usr/bin/qlmanage")
            .arg("-p")
            .arg(target)
            .output()?;
        ensure!(
            result.status.success(),
            "Quick Look could not render this format"
        );
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges() {
        for (h, expected) in [
            ("bytes=0-1", (0, 2)),
            ("bytes=4-", (4, 10)),
            ("bytes=-3", (7, 10)),
            ("bytes=2-30", (2, 10)),
        ] {
            assert_eq!(range(Some(h), 10).unwrap(), expected)
        }
        for h in [
            "bytes=10-",
            "bytes=5-2",
            "items=0-3",
            "bytes=0-2,5-9",
            "bytes=-0",
        ] {
            assert!(range(Some(h), 10).is_err())
        }
    }
    #[test]
    fn cache_expiry_and_encryption() {
        let cache = Cache::new(Path::new(":memory:"), [22; 32]).unwrap();
        cache.put("k", b"private contents", true).unwrap();
        let raw: Vec<u8> = cache
            .db
            .query_row("SELECT data FROM chunks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(raw.len(), 44);
        assert!(open(&[21; 32], &raw).is_err());
        cache.db.execute("UPDATE chunks SET at=1", []).unwrap();
        cache.clean(CHUNK, 7).unwrap();
        assert!(cache.get("k").unwrap().is_none());
    }
    #[test]
    fn cache() {
        let c = Cache::new(Path::new(":memory:"), [4; 32]).unwrap();
        for i in ["a", "b", "c"] {
            c.put(i, &[77; 100], false).unwrap()
        }
        c.clean(130, 7).unwrap();
        assert_eq!(c.size(), 128);
        assert_eq!(c.get("c").unwrap(), Some(vec![77; 100]));
        c.clean(0, 1).unwrap();
        assert_eq!(c.size(), 0);
    }
    #[test]
    fn compatible_video() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("hd.mp4");
        compatible_copy(Path::new("../design/assets/ocean.mp4"), &file, false).unwrap();
        assert!(file.metadata().unwrap().len() > 1024);
    }
    #[test]
    fn repeated_hits_do_not_rewrite_cache() {
        let c = Cache::new(Path::new(":memory:"), [1; 32]).unwrap();
        c.put("test", b"jpeg", true).unwrap();
        let before = c.db.total_changes();
        for _ in 0..100 {
            assert_eq!(c.get("test").unwrap().unwrap(), b"jpeg");
        }
        assert_eq!(before, c.db.total_changes());
        c.db.execute("UPDATE chunks SET at=1", []).unwrap();
        c.get("test").unwrap();
        assert_eq!(before + 2, c.db.total_changes());
        c.clean(0, 1).unwrap();
        assert_eq!(c.get("test").unwrap(), None);
    }

    #[test]
    #[ignore = "local comparison of ImageIO with the previous converter"]
    fn measure_thumbnail() {
        let src = include_bytes!("../../design/assets/IMG_4821.HEIC");
        for (name, convert) in [
            (
                "sips",
                sips_image as fn(&[u8], bool, &str) -> Result<Vec<u8>>,
            ),
            ("ImageIO", render_image),
        ] {
            let mut times = Vec::new();
            let mut bytes = 0;
            for _ in 0..10 {
                let start = std::time::Instant::now();
                bytes = convert(src, true, "heic").unwrap().len();
                times.push(start.elapsed());
            }
            times.sort();
            eprintln!(
                "{name} median {:?}, {bytes} bytes",
                (times[4] + times[5]) / 2
            );
        }
    }

    #[test]
    fn heic() {
        let src = include_bytes!("../../design/assets/IMG_4821.HEIC");
        for s in [true, false] {
            let b = render_image(src, s, "heic").unwrap();
            assert_eq!(&b[..2], &[255, 216]);
            let tmp = tempfile::tempdir().unwrap();
            let path = tmp.path().join("preview.jpg");
            fs::write(&path, b).unwrap();
            let out = std::process::Command::new("/usr/bin/sips")
                .args(["-g", "pixelWidth"])
                .arg(path)
                .output()
                .unwrap();
            let width = if s {
                "pixelWidth: 800"
            } else {
                "pixelWidth: 1200"
            };
            assert!(String::from_utf8_lossy(&out.stdout).contains(width));
        }
    }
}
