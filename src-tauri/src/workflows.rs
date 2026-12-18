// No Telegram account, credentials, real channels or user data in these tests.
use super::*;
use tauri::http::Request;
fn fixture(root: &Path) -> Arc<Core> {
    let dir = root.to_path_buf();
    let mut messages: Vec<Value> = vec![];
    let mut attempts = 0;
    let td = td::Td::fixture(move |v| match string(&v["@type"]) {
        "getChat" => json!({"type":{"is_channel":true}}),
        "getChatHistory" => {
            if v["from_message_id"] == 0 {
                json!({"messages":messages})
            } else {
                json!({"messages":[]})
            }
        }
        "sendMessage" => {
            let body = &v["input_message_content"];
            let path = Path::new(string(&body["document"]["path"]));
            attempts += 1;
            if attempts == 1 {
                return json!({"@type":"error","message":"Test connection interrupted"});
            }
            let id = 1000 + messages.len() as u64;
            let bytes = fs::read(path).unwrap();
            fs::write(dir.join(format!("doc{id}")), &bytes).unwrap();
            let msg = json!({"id":id,"chat_id":-100,"content":{"@type":"messageDocument","caption":body["caption"],"document":{"file_name":path.file_name().unwrap().to_str(),"document":{"id":id,"size":bytes.len()}}}});
            messages.insert(0, msg.clone());
            msg
        }
        "getMessage" => messages
            .iter()
            .find(|m| m["id"] == v["message_id"])
            .unwrap()
            .clone(),
        "editMessageCaption" => {
            let msg = messages
                .iter_mut()
                .find(|m| m["id"] == v["message_id"])
                .unwrap();
            msg["content"]["caption"] = v["caption"].clone();
            msg.clone()
        }
        "downloadFile" => {
            json!({"local":{"is_downloading_completed":true,"path":dir.join(format!("doc{}",v["file_id"]))}})
        }
        "optimizeStorage" => json!({"@type":"storageStatistics"}),
        _ => json!({"@type":"error","message":"Unhandled fixture request"}),
    });
    Arc::new(Core {
        root: root.to_path_buf(),
        key: [3; 32],
        td,
        drive: Default::default(),
        cache: Mutex::new(media::Cache::new(Path::new(":memory:"), [9; 32]).unwrap()),
        change: Default::default(),
        lanes: Default::default(),
        thumbnails: Default::default(),
        player: Default::default(),
        scanned: Default::default(),
        queue: Default::default(),
        uploading: Default::default(),
        profiles: Default::default(),
        settings: Mutex::new(json!({"parallel":2})),
        dropped: Default::default(),
        _lock: fs::File::create(root.join("lock")).unwrap(),
    })
}
fn wait(core: &Arc<Core>, state: &str) {
    core.tick();
    for _ in 0..500 {
        if core.queue.lock().unwrap().last().unwrap().state == state {
            return;
        }
        std::thread::sleep(Duration::from_millis(10))
    }
    let q = core.queue.lock().unwrap();
    let j = q.last().unwrap();
    panic!("{}: {}", j.state, j.error)
}
#[test]
fn transfer_scan_edit_seek_restart_and_download() {
    for encrypted in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let c = fixture(root.path());
        let request = |name: &str, mut p: Value| {
            p["chat"] = json!(-100);
            c.api(name, p).unwrap()
        };
        let empty = request("scan", json!({}));
        assert_eq!(empty["files"], json!([]));
        if encrypted {
            let mut d = c.drive.write().unwrap();
            d.encrypted = Some(1);
            d.keys[1] = Some([41; 32])
        }
        let data: Vec<u8> = (0..2 * CHUNK + 49).map(|i| (i % 241) as u8).collect();
        let sources = tempfile::tempdir().unwrap();
        let path = sources.path().join("clip.mp4");
        fs::write(&path, &data).unwrap();
        c.dropped.lock().unwrap().push(path);
        assert_eq!(
            request("drop", json!({"folder":"Trip","paused":true}))[0]["state"],
            "Paused"
        );
        request("control", json!({"action":"resume","id":1}));
        wait(&c, "Failed");
        request("control", json!({"action":"retry","id":1}));
        wait(&c, "Completed");
        assert_eq!(request("jobs", json!({}))[0]["done"], 1.0);
        let uploaded = fs::read(root.path().join("doc1000")).unwrap();
        assert_eq!(uploaded == data, !encrypted);
        request(
            "edit",
            json!({"id":1000,"fv":true,"folder":"Travel","name":"Movie.mp4"}),
        );
        let scan = request("scan", json!({}));
        let item = &scan["files"][0];
        assert_eq!(item["path"], "Travel");
        assert_eq!(item["name"], "Movie.mp4");
        assert_eq!(item["fav"], true);
        assert_eq!(item["secure"], encrypted);
        *c.drive.write().unwrap() = Drive::default();
        assert_eq!(request("index", json!({})), scan);
        let get = || {
            Request::builder()
                .uri("media://localhost/-100/1000/preview")
                .header("Range", "bytes=1048560-1048600")
                .body(vec![])
                .unwrap()
        };
        let response = c.media(get()).unwrap();
        assert_eq!(response.status(), 206);
        assert_eq!(response.body(), &data[1048560..1048601]);
        assert!(request("stats", json!({}))["cache"].as_u64().unwrap() > 0);
        request("clear", json!({}));
        assert_eq!(request("stats", json!({}))["cache"], 0);
        let target = root.path().join("saved.mp4");
        c.queue.lock().unwrap().push(Job {
            id: 2,
            chat: -100,
            state: "Pending".into(),
            kind: "Download".into(),
            entry: c.entry(-100, 1000).unwrap(),
            size: data.len() as u64,
            local: target.clone(),
            ..Default::default()
        });
        wait(&c, "Completed");
        assert!(fs::read(target).unwrap() == data);
        request("edit", json!({"id":1000,"trash":true}));
        assert_eq!(request("scan", json!({}))["files"][0]["trash"], true);
        request("edit", json!({"id":1000,"trash":false}));
        assert_eq!(request("scan", json!({}))["files"][0]["trash"], false);
    }
}
#[test]
fn ten_thousand_files() {
    let timer = std::time::Instant::now();
    let mut d = Drive::default();
    for id in 1..=10000 {
        d.files.insert(
            id,
            Entry {
                meta: json!({"id":id.to_string(),"n":"IMG_9999.HEIC","s":1_000_000,"p":"Travel"}),
                parts: vec![Part {
                    mid: id,
                    file: id,
                    ..Default::default()
                }],
                ..Default::default()
            },
        );
    }
    let rows = d.ui();
    let bytes = serde_json::to_vec(&rows).unwrap();
    assert_eq!(rows["files"].as_array().unwrap().len(), 10000);
    eprintln!(
        "10k synthetic metadata rows + UI serialization: {:?}, {} bytes",
        timer.elapsed(),
        bytes.len()
    );
}

#[test]
fn schedule_preserves_subfolders_skips_hidden_and_can_cancel() {
    let temp = tempfile::tempdir().unwrap();
    let c = fixture(temp.path());
    let source = tempfile::tempdir().unwrap();
    let folder = source.path().join("Trips");
    fs::create_dir_all(folder.join("Bali")).unwrap();
    fs::write(folder.join(".private"), b"skip").unwrap();
    fs::write(folder.join("Bali/IMG.HEIC"), b"sample").unwrap();
    std::os::unix::fs::symlink(folder.join(".private"), folder.join("link")).unwrap();
    *c.drive.write().unwrap() = Drive {
        chat: -100,
        ..Default::default()
    };
    c.profiles.lock().unwrap().push(
        serde_json::from_value(json!({"id":12,"chat":-100,"last":0,"interval":1,"source":folder}))
            .unwrap(),
    );
    c.scheduled();
    c.scheduled();
    let args = json!({"chat":-100});
    let jobs = c.api("jobs", args.clone()).unwrap();
    assert_eq!(jobs.as_array().unwrap().len(), 1);
    assert_eq!(jobs[0]["file"]["path"], "Trips/Bali");
    for (act, expected) in [("pause", "Paused"), ("resume", "Pending")] {
        assert_eq!(
            c.api("control", json!({"chat":-100,"action":act})).unwrap()[0]["state"],
            expected
        );
    }
    assert_eq!(
        c.api("control", json!({"chat":-100,"action":"remove","id":1}))
            .unwrap(),
        json!([])
    );
    assert_eq!(
        c.api("removeBackup", json!({"chat":-100,"id":12})).unwrap(),
        json!([])
    );
}
#[test]
fn reject_app_directory_and_wrong_drive() {
    let tmp = tempfile::tempdir().unwrap();
    let c = fixture(tmp.path());
    c.drive.write().unwrap().chat = -100;
    c.dropped.lock().unwrap().push(tmp.path().into());
    assert!(c.api("drop", json!({"chat":-100})).is_err());
    assert!(c.api("jobs", json!({"chat":-200})).is_err());
    assert!(c.api("library", json!({"chat":-200})).is_err());
    assert_eq!(
        c.api("library", json!({"chat":-100})).unwrap()["chat"],
        -100
    );
}
#[test]
#[ignore]
fn app_startup() {
    let cmd = std::process::Command::new(
        "target/release/bundle/macos/TeleDrive.app/Contents/MacOS/teledrive",
    )
    .args([
        "--smoke-test",
        "--window-test",
        "--configured-test",
        "--thumbnail-test",
    ])
    .output()
    .unwrap();
    assert!(
        cmd.status.success()
            && String::from_utf8_lossy(&cmd.stdout).contains("Telegram client stopped")
            && String::from_utf8_lossy(&cmd.stdout).contains("Native shell ready")
            && String::from_utf8_lossy(&cmd.stdout).contains("Native thumbnail decoded")
            && String::from_utf8_lossy(&cmd.stdout).contains("Window maximize and restore passed"),
        "{}",
        String::from_utf8_lossy(&cmd.stderr)
    );
}
#[test]
fn reads_across_parts_without_fetching_the_original_again() {
    let tmp = tempfile::tempdir().unwrap();
    let c = fixture(tmp.path());
    let mut e = Entry {
        meta: json!({"s":8,"pc":2,"n":"two.mp4"}),
        ..Default::default()
    };
    for (i, bytes) in [b"abcd", b"efgh"].into_iter().enumerate() {
        let mid = 1 + i as i64;
        e.parts.push(Part {
            mid,
            file: mid,
            offset: i as u64 * 4,
            size: 4,
            index: i as u64,
            ..Default::default()
        });
        c.cache
            .lock()
            .unwrap()
            .put(&format!("-100:{mid}:{mid}:0"), bytes, false)
            .unwrap();
    }
    assert!(e.check());
    assert_eq!(c.read(-100, &e, 3, 6).unwrap(), b"def");
    assert!(c.read(-100, &e, 0, 9).is_err());
}

fn sample_image(c: &Core, size: u64, has_thumb: bool) {
    let mut d = c.drive.write().unwrap();
    d.chat = -100;
    d.files.insert(
        42,
        Entry {
            meta: json!({"n":"sample.HEIC","s":size}),
            parts: vec![Part {
                mid: 42,
                file: 17,
                size,
                thumbnail: if has_thumb { 77 } else { 0 },
                thumb_size: if has_thumb { 3 } else { 0 },
                ..Default::default()
            }],
            ..Default::default()
        },
    );
}

#[test]
fn thumbnail_prefers_telegram_and_coalesces_concurrent_reads() {
    let root = tempfile::tempdir().unwrap();
    let mut c = fixture(root.path());
    sample_image(&c, 32 * CHUNK, true);
    let requests = Arc::new(AtomicU64::new(0));
    let counter = requests.clone();
    let file = root.path().join("thumbnail");
    fs::write(&file, [0xff, 0xd8, 0xff]).unwrap();
    Arc::get_mut(&mut c).unwrap().td = td::Td::fixture(move |request| {
        match string(&request["@type"]) {
            "getMessage" => {
                json!({"content":{"document":{"document":{"id":17},"thumbnail":{"file":{"id":77,"size":3}}}}})
            }
            "downloadFile" => {
                assert_eq!(request["file_id"], 77);
                assert_eq!(request["limit"], 3);
                counter.fetch_add(1, Ordering::Relaxed);
                json!({"local":{"is_downloading_completed":true,"path":file}})
            }
            _ => json!({"@type":"error","message":"unexpected request"}),
        }
    });
    std::thread::scope(|s| {
        for ticket in 1..=6 {
            let app = c.clone();
            s.spawn(move || {
                assert_eq!(app.thumbnail(-100, 42, ticket).unwrap(), [0xff, 0xd8, 0xff]);
            });
        }
    });
    assert_eq!(requests.load(Ordering::Relaxed), 1);
    assert!(c.thumbnail(-200, 42, 7).is_err());
}

#[test]
fn cancelled_thumbnail_stops_before_next_chunk() {
    let root = tempfile::tempdir().unwrap();
    let mut c = fixture(root.path());
    sample_image(&c, 4 * CHUNK, false);
    let file = root.path().join("chunk");
    fs::write(&file, vec![17; CHUNK as usize]).unwrap();
    let (start, wait) = std::sync::mpsc::channel();
    let (resume, paused) = std::sync::mpsc::channel();
    Arc::get_mut(&mut c).unwrap().td =
        td::Td::fixture(move |request| match string(&request["@type"]) {
            "getMessage" => json!({"content":{"document":{"document":{"id":17}}}}),
            "downloadFile" => {
                if request["offset"] != 0 {
                    return json!({"@type":"error","message":"Read beyond cancellation"});
                }
                start.send(()).unwrap();
                paused.recv_timeout(Duration::from_secs(5)).unwrap();
                json!({"local":{"is_downloading_completed":true,"path":file}})
            }
            _ => json!({"@type":"error","message":"unexpected request"}),
        });
    let app = c.clone();
    let task = std::thread::spawn(move || app.thumbnail(-100, 42, 9));
    wait.recv_timeout(Duration::from_secs(5)).unwrap();
    c.api("cancelThumbnail", json!({"ticket":9})).unwrap();
    resume.send(()).unwrap();
    assert!(task
        .join()
        .unwrap()
        .unwrap_err()
        .to_string()
        .contains("no longer needed"));
    // The completed block is still usable by the full preview.
    assert_eq!(
        c.read(-100, &c.entry(-100, 42).unwrap(), 0, 2).unwrap(),
        [17, 17]
    );
}

#[test]
fn cached_heic_thumbnail_and_full_preview_are_independent() {
    let root = tempfile::tempdir().unwrap();
    let c = fixture(root.path());
    let src = include_bytes!("../../design/assets/IMG_4821.HEIC");
    sample_image(&c, src.len() as u64, false);
    c.cache
        .lock()
        .unwrap()
        .put("-100:42:17:0", src, false)
        .unwrap();
    let thumb = c.thumbnail(-100, 42, 1).unwrap();
    assert_eq!(&thumb[..2], &[0xff, 0xd8]);
    let original = c
        .media(
            Request::builder()
                .uri("media://localhost/-100/42/preview")
                .body(vec![])
                .unwrap(),
        )
        .unwrap();
    assert_ne!(original.body(), &thumb);
    assert_eq!(c.thumbnail(-100, 42, 2).unwrap(), thumb);
    assert_eq!(
        c.read(-100, &c.entry(-100, 42).unwrap(), 0, src.len() as u64)
            .unwrap(),
        src
    );
    c.api("clear", json!({})).unwrap();
    assert_eq!(c.cache.lock().unwrap().size(), 0);
}

#[test]
fn video_reads_a_bounded_window_and_reuses_it_after_pause() {
    use std::os::unix::fs::FileExt;
    let root = tempfile::tempdir().unwrap();
    let mut c = fixture(root.path());
    let size = 239 * CHUNK;
    sample_image(&c, size, false);
    c.drive.write().unwrap().files.get_mut(&42).unwrap().meta["n"] = json!("movie.MOV");
    let path = root.path().join("movie");
    let file = fs::File::create(&path).unwrap();
    file.set_len(size).unwrap();
    file.write_all_at(b"last", 28 * CHUNK - 4).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    Arc::get_mut(&mut c).unwrap().td = td::Td::fixture(move |r| match string(&r["@type"]) {
        "getMessage" => json!({"content":{"document":{"document":{"id":17}}}}),
        "downloadFile" => {
            tx.send((num(&r["offset"]) as u64, num(&r["limit"]) as u64))
                .unwrap();
            json!({"local":{"is_downloading_completed":true,"path":path}})
        }
        _ => panic!("Unexpected request"),
    });
    let get = |method: &str, range: &str| {
        c.media(
            Request::builder()
                .method(method)
                .uri("media://localhost/-100/42/preview")
                .header("Range", range)
                .body(vec![])
                .unwrap(),
        )
        .unwrap()
    };
    let play = |enabled| {
        c.api("playback", json!({"chat":-100,"id":42,"enabled":enabled}))
            .unwrap()
    };
    play(true);
    assert!(get("HEAD", "bytes=0-").body().is_empty());
    assert!(rx.try_recv().is_err());
    let result = get("GET", "bytes=0-");
    assert_eq!(result.status(), 206);
    assert_eq!(result.body().len(), 4 * CHUNK as usize);
    for n in 0..7 {
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            (n * 4 * CHUNK, 4 * CHUNK)
        );
    }
    // Wait for the final cache write before pausing or issuing another read.
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while c
        .cache
        .lock()
        .unwrap()
        .get("-100:42:17:27")
        .unwrap()
        .is_none()
    {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    play(false);
    assert_eq!(
        get(
            "GET",
            &format!("bytes={}-{}", 28 * CHUNK - 4, 28 * CHUNK - 1)
        )
        .body(),
        b"last"
    );
    assert!(rx.try_recv().is_err());
    assert_eq!(get("GET", &format!("bytes={}-", 120 * CHUNK)).status(), 206);
    assert_eq!(rx.try_recv().unwrap(), (120 * CHUNK, 4 * CHUNK));
    play(true);
    assert_eq!(get("GET", "bytes=0-1").body().len(), 2);
    assert!(rx.recv_timeout(Duration::from_millis(75)).is_err());
    play(false);
}

#[test]
#[ignore = "requires the release bundle and ffmpeg with libx264"]
fn native_video_playback() {
    let temp = tempfile::tempdir().unwrap();
    let status = std::process::Command::new("ffmpeg")
        .current_dir(temp.path())
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1080x1920:rate=30:duration=8",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-b:v",
            "60M",
            "-minrate",
            "60M",
            "-maxrate",
            "60M",
            "-bufsize",
            "60M",
            "-x264-params",
            "nal-hrd=cbr:force-cfr=1",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "VideoTest.mov",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let exe =
        fs::canonicalize("target/release/bundle/macos/TeleDrive.app/Contents/MacOS/teledrive")
            .unwrap();
    for seek in [false, true] {
        let mut cmd = std::process::Command::new(&exe);
        cmd.current_dir(temp.path())
            .args(["--smoke-test", "--video-test"]);
        if seek {
            cmd.arg("--seek-test");
        }
        let output = cmd.output().unwrap();
        let out = String::from_utf8_lossy(&output.stdout);
        let metrics = out
            .lines()
            .find_map(|line| line.strip_prefix("Native video decoded "));
        assert!(
            output.status.success() && metrics.is_some(),
            "{out}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let metrics: Value = serde_json::from_str(metrics.unwrap()).unwrap();
        eprintln!("MOV {metrics}");
        assert_eq!(metrics["sought"], seek);
        // WebKit can report zero totalVideoFrames even when frame callbacks fired.
        assert!(
            num(&metrics["presented"]) > 0 || num(&metrics["frames"]) > 0,
            "No video frames were observed"
        );
        assert_eq!(metrics["stalls"], 0);
    }
}

#[test]
fn offline_requires_complete_cache_and_does_not_fetch_missing_ranges() {
    let root = tempfile::tempdir().unwrap();
    let mut c = fixture(root.path());
    sample_image(&c, CHUNK + 3, false);
    c.drive.write().unwrap().files.get_mut(&42).unwrap().meta["n"] = json!("offline.MOV");
    let requests = Arc::new(AtomicU64::new(0));
    let counter = requests.clone();
    Arc::get_mut(&mut c).unwrap().td = td::Td::fixture(move |_| {
        counter.fetch_add(1, Ordering::Relaxed);
        json!({"@type":"error","message":"offline"})
    });
    let ids = || c.api("cachedFiles", json!({"chat":-100})).unwrap();
    c.cache
        .lock()
        .unwrap()
        .put("-100:42:17:0", &vec![5; CHUNK as usize], false)
        .unwrap();
    assert_eq!(ids(), json!([]));
    let read = || {
        c.media(
            Request::builder()
                .uri("media://localhost/-100/42/cached")
                .header("Range", "bytes=1048575-")
                .body(vec![])
                .unwrap(),
        )
    };
    assert!(read().is_err());
    c.cache
        .lock()
        .unwrap()
        .put("-100:42:17:1", b"end", false)
        .unwrap();
    assert_eq!(ids(), json!([42]));
    assert_eq!(read().unwrap().body(), b"\x05end");
    assert_eq!(requests.load(Ordering::Relaxed), 0);
    assert!(c.cached_files(-200).is_err());
}

#[test]
fn stream_retries_transient_reads_and_limits_memory() {
    let root = tempfile::tempdir().unwrap();
    let mut c = fixture(root.path());
    sample_image(&c, 10 * CHUNK, false);
    c.drive.write().unwrap().files.get_mut(&42).unwrap().meta["n"] = json!("ram.MOV");
    let file = root.path().join("ram");
    fs::File::create(&file)
        .unwrap()
        .set_len(10 * CHUNK)
        .unwrap();
    let calls = Arc::new(AtomicU64::new(0));
    let counter = calls.clone();
    Arc::get_mut(&mut c).unwrap().td = td::Td::fixture(move |r| match string(&r["@type"]) {
        "getMessage" => json!({"content":{"document":{"document":{"id":17}}}}),
        "downloadFile" if counter.fetch_add(1, Ordering::Relaxed) == 0 => {
            json!({"@type":"error","message":"connection interrupted"})
        }
        "downloadFile" => json!({"local":{"is_downloading_completed":true,"path":file}}),
        _ => panic!("Unexpected operation"),
    });
    let read = |offset: u64| {
        c.media(
            Request::builder()
                .uri("media://localhost/-100/42/preview")
                .header("Range", format!("bytes={offset}-{}", offset + 15))
                .body(vec![])
                .unwrap(),
        )
        .unwrap()
    };
    c.playback(-100, 42, true, false).unwrap();
    for i in 0..10 {
        assert_eq!(read(i * CHUNK).body().len(), 16);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 11);
    let stats = c.stream_stats(-100, 42, 9000).unwrap();
    assert_eq!(stats["ahead"], 64 * CHUNK);
    assert_eq!(stats["memory"], 8 * CHUNK);
    assert_eq!(stats["bytes"], 10 * CHUNK);
    c.cache.lock().unwrap().clean(0, 1).unwrap();
    read(9 * CHUNK + 128);
    assert_eq!(calls.load(Ordering::Relaxed), 11);
    c.playback(-100, 42, false, true).unwrap();
    c.playback(-100, 42, true, false).unwrap();
    assert_eq!(c.stream_stats(-100, 42, 1).unwrap()["memory"], 0);
    read(9 * CHUNK + 128);
    assert_eq!(calls.load(Ordering::Relaxed), 12);
}

#[test]
fn closing_video_releases_the_waiter_while_the_network_is_slow() {
    let root = tempfile::tempdir().unwrap();
    let mut c = fixture(root.path());
    sample_image(&c, CHUNK, false);
    c.drive.write().unwrap().files.get_mut(&42).unwrap().meta["n"] = json!("slow.MOV");
    let (notify, await_start) = std::sync::mpsc::channel();
    let (resume, paused) = std::sync::mpsc::channel();
    Arc::get_mut(&mut c).unwrap().td = td::Td::fixture(move |_| {
        notify.send(()).unwrap();
        let _ = paused.recv_timeout(Duration::from_secs(4));
        json!({"@type":"error","message":"stopped"})
    });
    c.playback(-100, 42, true, false).unwrap();
    let worker = c.clone();
    let task = std::thread::spawn(move || {
        worker.media(
            Request::builder()
                .uri("media://localhost/-100/42/preview")
                .body(vec![])
                .unwrap(),
        )
    });
    await_start.recv_timeout(Duration::from_secs(2)).unwrap();
    let start = std::time::Instant::now();
    c.playback(-100, 42, false, true).unwrap();
    let err = task.join().unwrap().unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(1));
    assert!(err.to_string().contains("superseded"));
    resume.send(()).unwrap();
}

#[test]
fn simultaneous_matching_uploads_send_one_document() {
    let dir = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let mut core = fixture(dir.path());
    core.drive.write().unwrap().chat = -100;
    let sends = Arc::new(AtomicU64::new(0));
    let counter = sends.clone();
    let (begun, wait_for_send) = std::sync::mpsc::channel();
    let (release, hold) = std::sync::mpsc::channel();
    Arc::get_mut(&mut core).unwrap().td = td::Td::fixture(move |r| {
        assert_eq!(r["@type"], "sendMessage");
        let offset = counter.fetch_add(1, Ordering::Relaxed);
        if offset == 0 {
            begun.send(()).unwrap();
            hold.recv_timeout(Duration::from_secs(4)).unwrap();
        }
        json!({"id":2000+offset,"content":{"document":{"document":{"id":2000+offset}}}})
    });
    for name in ["first.mov", "second.mov"] {
        let path = source.path().join(name);
        fs::write(&path, b"identical upload").unwrap();
        core.dropped.lock().unwrap().push(path);
    }
    core.api("drop", json!({"chat":-100})).unwrap();
    core.tick();
    wait_for_send.recv_timeout(Duration::from_secs(2)).unwrap();
    for _ in 0..100 {
        if core
            .queue
            .lock()
            .unwrap()
            .iter()
            .any(|j| j.state == "Failed")
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    release.send(()).unwrap();
    for _ in 0..300 {
        if !core.busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(sends.load(Ordering::Relaxed), 1);
    let q = core.queue.lock().unwrap();
    assert_eq!(q.iter().filter(|j| j.state == "Completed").count(), 1);
    assert_eq!(
        q.iter()
            .filter(|j| j.error.contains("matching SHA-256"))
            .count(),
        1
    );
}

#[test]
fn seek_beyond_four_gib_across_document_boundaries() {
    use std::os::unix::fs::FileExt;
    let dir = tempfile::tempdir().unwrap();
    let mut core = fixture(dir.path());
    let mut parts = vec![];
    for index in 0..10_u64 {
        let id = 100 + index as i64;
        let f = fs::File::create(dir.path().join(id.to_string())).unwrap();
        f.set_len(PART).unwrap();
        f.write_all_at(&[index as u8; 16], 0).unwrap();
        f.write_all_at(&[index as u8; 16], PART - 16).unwrap();
        parts.push(Part {
            file: id,
            mid: id,
            index,
            size: PART,
            offset: index * PART,
            ..Default::default()
        });
    }
    let root = dir.path().to_owned();
    Arc::get_mut(&mut core).unwrap().td = td::Td::fixture(move |r| match string(&r["@type"]) {
        "getMessage" => json!({"content":{"document":{"document":{"id":r["message_id"]}}}}),
        "downloadFile" => {
            json!({"local":{"is_downloading_completed":true,"path":root.join(r["file_id"].to_string())}})
        }
        _ => panic!("Unexpected request"),
    });
    let mut e = Entry {
        meta: json!({"s":10*PART,"n":"5 GiB.MOV","pc":10}),
        parts,
        ..Default::default()
    };
    assert!(e.check());
    {
        let mut d = core.drive.write().unwrap();
        d.chat = -100;
        d.files.insert(100, e);
    }
    core.playback(-100, 100, true, false).unwrap();
    let get = |range: &str| {
        core.media(
            Request::builder()
                .uri("media://localhost/-100/100/preview")
                .header("Range", range)
                .body(vec![])
                .unwrap(),
        )
        .unwrap()
    };
    for i in [8, 9, 1, 6, 7, 5, 2, 4, 3, 8] {
        let pos = PART * i;
        let response = get(&format!("bytes={}-{}", pos - 16, pos + 15));
        assert_eq!(response.status(), 206);
        assert_eq!(&response.body()[..16], &[i as u8 - 1; 16]);
        assert_eq!(&response.body()[16..], &[i as u8; 16]);
    }
    assert_eq!(get("bytes=-16").body(), &[9; 16]);
    assert_eq!(get(&format!("bytes={}-", 10 * PART)).status(), 416);
    assert_eq!(get("bytes=9-4").status(), 416);
    core.playback(-100, 100, false, true).unwrap();
}

#[test]
fn streaming_with_parallel_transfers_preserves_bytes() {
    let root = tempfile::tempdir().unwrap();
    let source = tempfile::tempdir().unwrap();
    let mut core = fixture(root.path());
    let block = vec![179; CHUNK as usize];
    let original = root.path().join("original");
    fs::write(&original, &block).unwrap();
    let upload = source.path().join("upload.bin");
    fs::write(&upload, b"sent during playback").unwrap();
    let download = source.path().join("download.bin");
    let (started, waiting) = std::sync::mpsc::channel();
    let (resume, hold) = std::sync::mpsc::channel();
    let mut first = true;
    Arc::get_mut(&mut core).unwrap().td = td::Td::fixture(move |req| {
        if first {
            first = false;
            started.send(()).unwrap();
            hold.recv_timeout(Duration::from_secs(4)).unwrap();
        }
        match string(&req["@type"]) {
            "getMessage" => json!({"content":{"document":{"document":{"id":17}}}}),
            "downloadFile" => json!({"local":{"is_downloading_completed":true,"path":original}}),
            "sendMessage" => json!({"id":8000,"content":{"document":{"document":{"id":8000}}}}),
            _ => panic!("Unexpected request"),
        }
    });
    sample_image(&core, CHUNK, false);
    core.drive.write().unwrap().files.get_mut(&42).unwrap().meta["n"] = json!("stream.mov");
    core.dropped.lock().unwrap().push(upload);
    core.api("drop", json!({"chat":-100})).unwrap();
    core.queue.lock().unwrap().push(Job {
        chat: -100,
        id: 2,
        state: "Pending".into(),
        kind: "Download".into(),
        local: download.clone(),
        size: CHUNK,
        entry: core.entry(-100, 42).unwrap(),
        ..Default::default()
    });
    core.tick();
    waiting.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(core
        .queue
        .lock()
        .unwrap()
        .iter()
        .all(|j| j.state == "Running"));
    core.playback(-100, 42, true, false).unwrap();
    let reader = core.clone();
    let preview = std::thread::spawn(move || {
        for n in 0..2000 {
            let at = (n * 250003) % (CHUNK - 2048);
            let response = reader
                .media(
                    Request::builder()
                        .uri("media://localhost/-100/42/preview")
                        .header("Range", format!("bytes={at}-{}", at + 2047))
                        .body(vec![])
                        .unwrap(),
                )
                .unwrap();
            assert_eq!(response.body(), &[179; 2048]);
        }
    });
    resume.send(()).unwrap();
    preview.join().unwrap();
    for _ in 0..300 {
        if !core.busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read(download).unwrap(), block);
    assert!(core
        .queue
        .lock()
        .unwrap()
        .iter()
        .all(|j| j.state == "Completed"));
    assert!(core.uploading.lock().unwrap().is_empty());
    core.playback(-100, 42, false, true).unwrap();
}
