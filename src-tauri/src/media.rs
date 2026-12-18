use super::*;
use rusqlite::{params, Connection, OptionalExtension};
use tauri::http::{Request, Response};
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
        let val: Option<Vec<u8>> = self
            .db
            .query_row("SELECT data FROM chunks WHERE id=?", [id], |r| r.get(0))
            .optional()?;
        if let Some(b) = val {
            if let Ok(plain) = open(&self.key, &b) {
                self.db
                    .execute("UPDATE chunks SET at=? WHERE id=?", params![now(), id])?;
                return Ok(Some(plain));
            }
        }
        Ok(None)
    }
    pub fn put(&self, id: &str, data: &[u8], thumb: bool) -> Result<()> {
        self.db.execute(
            "INSERT OR REPLACE INTO chunks VALUES(?,?,?,?)",
            params![id, thumb, now(), seal(&self.key, data)],
        )?;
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
fn render_image(src: &[u8], small: bool, ext: &str) -> Result<Vec<u8>> {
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
impl Core {
    pub fn read(&self, chat: i64, e: &Entry, start: u64, end: u64) -> Result<Vec<u8>> {
        ensure!(start <= end && end <= e.size(), "Invalid range");
        let mut out = Vec::with_capacity((end - start) as usize);
        for part in e
            .parts
            .iter()
            .filter(|p| p.offset < end && p.offset + p.size > start)
        {
            let a = start.saturating_sub(part.offset);
            let b = (end - part.offset).min(part.size);
            let mut pos = a;
            while pos < b {
                let idx = pos / CHUNK;
                let off = idx * CHUNK;
                let n = (part.size - off).min(CHUNK);
                let id = format!("{chat}:{}:{}:{idx}", part.mid, part.file);
                let hit = self.cache.lock().unwrap().get(&id)?;
                let data = if let Some(block) = hit {
                    block
                } else {
                    let _guard = self.lanes[(part.file as usize) % 16].lock().unwrap();
                    let again = self.cache.lock().unwrap().get(&id)?;
                    if let Some(block) = again {
                        block
                    } else {
                        let (file_id, _, _) = self.td.document(chat, part)?;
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
                                let h = self.td.part(file_id, 0, 13)?;
                                self.cache.lock().unwrap().put(&header_id, &h, false)?;
                                h
                            };
                            let frame_bytes =
                                self.td.part(file_id, 13 + idx * (CHUNK + 20), n + 20)?;
                            frame(&k, &head, idx as u32, off + n == part.size, &frame_bytes)?
                        } else {
                            self.td.part(file_id, off, n)?
                        };
                        ensure!(bytes.len() == n as usize, "Truncated Telegram document");
                        self.cache.lock().unwrap().put(&id, &bytes, false)?;
                        bytes
                    }
                };
                let take = (b - pos).min(n - (pos - off)) as usize;
                let i = (pos - off) as usize;
                out.extend_from_slice(data.get(i..i + take).context("Invalid cached range")?);
                pos += take as u64;
            }
        }
        ensure!(out.len() == (end - start) as usize, "Missing part");
        Ok(out)
    }
    fn image(&self, chat: i64, e: &Entry, thumb: bool, ext: &str) -> Result<(Vec<u8>, String)> {
        let p = &e.parts[0];
        let key = format!("image:{chat}:{}:{}:{thumb}", p.mid, p.file);
        if let Some(b) = self.cache.lock().unwrap().get(&key)? {
            return Ok((b, "image/jpeg".into()));
        }
        if thumb && p.thumbnail > 0 && p.thumb_size > 0 && p.thumb_size < 2 * CHUNK {
            let (_, thumb_id, thumb_size) = self.td.document(chat, p)?;
            if let Ok(b) = self.td.part(thumb_id, 0, thumb_size.min(2 * CHUNK)) {
                self.cache.lock().unwrap().put(&key, &b, true)?;
                return Ok((b, "image/jpeg".into()));
            }
        }
        let kind = classify(e.name(), string(&e.meta["m"]));
        if kind == 1 {
            let b = self.read(chat, e, 0, e.size().min(3 * CHUNK))?;
            let tmp = tempfile::tempdir()?;
            let file = tmp.path().join("video.mov");
            fs::write(&file, b)?;
            let data = std::process::Command::new(ffmpeg()?)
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
        let src = self.read(chat, e, 0, e.size())?;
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
    pub fn media(&self, r: Request<Vec<u8>>) -> Result<Response<Vec<u8>>> {
        let mut fields = r.uri().path().trim_start_matches('/').split('/');
        let chat = fields.next().context("chat")?.parse::<i64>()?;
        let mid = fields.next().context("id")?.parse::<i64>()?;
        let mode = fields.next().unwrap_or("");
        let e = self.entry(chat, mid)?;
        let ext = e.name().rsplit('.').next().unwrap_or("").to_lowercase();
        ensure!(
            ext.len() <= 16 && ext.chars().all(|c| c.is_ascii_alphanumeric()),
            "Invalid extension"
        );
        let t = classify(e.name(), string(&e.meta["m"]));
        let head = r.method() == "HEAD";
        let builder = Response::builder()
            .header("Access-Control-Allow-Origin", "tauri://localhost")
            .header("X-Content-Type-Options", "nosniff")
            .header("Cache-Control", "no-store");
        if t == 0 || mode == "thumb" {
            let (bytes, mime) = self.image(chat, &e, mode == "thumb", &ext)?;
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
            b = b.min(a + 4 * CHUNK)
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
        let body = if head {
            vec![]
        } else {
            self.read(chat, &e, a, b)?
        };
        Ok(res.header("Content-Length", b - a).body(body)?)
    }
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
    fn heic() {
        let src = include_bytes!("../../design/assets/IMG_4821.HEIC");
        for s in [true, false] {
            let b = render_image(src, s, "heic").unwrap();
            assert_eq!(&b[..2], &[255, 216]);
        }
    }
}
