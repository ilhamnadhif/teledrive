use super::*;
use semver::Version;
use std::process::Command;
// Set only after a signed package has replaced the running bundle.
static INSTALLED: Mutex<Option<String>> = Mutex::new(None);

pub fn pending() -> Option<String> {
    INSTALLED.try_lock().ok().and_then(|v| v.clone())
}
const REPO: &str = "ilhamnadhif/teledrive";
// Public releases must work on a fresh Mac without GitHub CLI or an account.
fn github(url: &str, destination: Option<&Path>) -> Result<Vec<u8>> {
    let mut curl = Command::new("/usr/bin/curl");
    curl.args([
        "-q",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--max-time",
        if destination.is_some() { "300" } else { "30" },
        "--retry",
        "1",
        "--user-agent",
        concat!("TeleDrive/", env!("CARGO_PKG_VERSION")),
    ]);
    if let Some(path) = destination {
        curl.arg("--output").arg(path);
    }
    let out = curl.arg(url).output()?;
    ensure!(
        out.status.success(),
        "Could not fetch the GitHub release. Check your connection and try again. {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(out.stdout)
}
pub fn check() -> Result<Value> {
    let releases: Value = serde_json::from_slice(&github(
        &format!("https://api.github.com/repos/{REPO}/releases?per_page=50"),
        None,
    )?)?;
    available(&releases, Version::parse(env!("CARGO_PKG_VERSION"))?)
}
fn available(releases: &Value, now: Version) -> Result<Value> {
    let next = releases
        .as_array()
        .context("Invalid release response")?
        .iter()
        .filter(|r| r["draft"] == false && r["prerelease"] == false)
        .filter_map(|r| Version::parse(string(&r["tag_name"]).strip_prefix('v')?).ok())
        .filter(|v| v.pre.is_empty() && *v > now)
        .max();
    Ok(json!({"current":now.to_string(),"next":next.map(|v|v.to_string())}))
}
fn verify(bytes: &[u8], signature: &str) -> Result<()> {
    use minisign_verify::{PublicKey, Signature};
    let key = PublicKey::decode(&String::from_utf8(
        STANDARD.decode(include_str!("../updater.pub").trim())?,
    )?)?;
    let sig = Signature::decode(&String::from_utf8(STANDARD.decode(signature.trim())?)?)?;
    key.verify(bytes, &sig, false)
        .map_err(|_| anyhow!("Invalid release signature"))
}
pub fn install(version: &str) -> Result<()> {
    let mut installed = INSTALLED
        .try_lock()
        .map_err(|_| anyhow!("Update already in progress"))?;
    ensure!(installed.is_none(), "Restart TeleDrive to finish updating");
    ensure!(check()?["next"] == version, "Release changed. Check again.");
    let exe = std::env::current_exe()?;
    let app = exe
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|v| v == "app"))
        .context("Install the .app bundle before updating")?;
    let folder = tempfile::Builder::new()
        .prefix(".teledrive-update-")
        .tempdir_in(app.parent().unwrap())?;
    let tmp = folder.path();
    download_package(tmp, version)?;
    apply_package(app, tmp, version)?;
    *installed = Some(version.to_owned());
    Ok(())
}
fn download_package(tmp: &Path, version: &str) -> Result<()> {
    let version = Version::parse(version)?;
    for name in ["TeleDrive.app.tar.gz.sig", "TeleDrive.app.tar.gz"] {
        github(
            &format!("https://github.com/{REPO}/releases/download/v{version}/{name}"),
            Some(&tmp.join(name)),
        )?;
    }
    Ok(())
}
fn apply_package(app: &Path, tmp: &Path, version: &str) -> Result<()> {
    let name = "TeleDrive.app.tar.gz";
    verify(
        &fs::read(tmp.join(name))?,
        &fs::read_to_string(tmp.join("TeleDrive.app.tar.gz.sig"))?,
    )?;
    ensure!(
        Command::new("/usr/bin/tar")
            .current_dir(tmp)
            .args(["-xzf", name])
            .status()?
            .success(),
        "Cannot extract update"
    );
    let new = tmp.join("TeleDrive.app");
    validate_bundle(&new, version)?;
    // Both paths are on the same volume. After the atomic exchange the old
    // bundle belongs to the temporary directory and is removed on drop.
    rename_bundle(app, &new, libc::RENAME_SWAP).context("Cannot replace TeleDrive in place")
}

fn validate_bundle(new: &Path, version: &str) -> Result<()> {
    let plist = new.join("Contents/Info.plist");
    for (k, v) in [
        ("CFBundleShortVersionString", version),
        ("CFBundleIdentifier", "id.ilham.teledrive.mac"),
    ] {
        let out = Command::new("/usr/bin/plutil")
            .args(["-extract", k, "raw"])
            .arg(&plist)
            .output()?;
        ensure!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == v,
            "Wrong package or signed version"
        );
    }
    ensure!(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(new)
            .status()?
            .success(),
        "Invalid macOS app signature"
    );
    Ok(())
}

fn rename_bundle(from: &Path, to: &Path, flags: u32) -> Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: both C strings live through the call and are NUL terminated.
    if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), flags) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

// Older updaters leave a launchable copy beside the installation. Preserve
// those exact bundles as hidden backups, without overwriting an existing file.
pub fn migrate_legacy_backups(app: &Path) {
    if app.file_name().is_none_or(|name| name != "TeleDrive.app") {
        return;
    }
    for version in ["0.1.0", "0.1.1"] {
        let old = app.with_file_name(format!("TeleDrive.{version}.previous.app"));
        if !old.symlink_metadata().is_ok_and(|m| m.is_dir())
            || validate_bundle(&old, version).is_err()
        {
            continue;
        }
        let backup = app.with_file_name(format!(".TeleDrive.{version}.previous.backup"));
        if rename_bundle(&old, &backup, libc::RENAME_EXCL).is_ok() {
            // Remove only the previous app's cached Launch Services entry.
            let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
                .arg("-u").arg(&old).output();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exchange_preserves_install_on_failure_and_leaves_one_app() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("TeleDrive.app");
        fs::create_dir(&app).unwrap();
        fs::write(app.join("version"), "old").unwrap();
        let stage = tempfile::tempdir_in(root.path()).unwrap();
        let new = stage.path().join("TeleDrive.app");
        assert!(rename_bundle(&app, &new, libc::RENAME_SWAP).is_err());
        assert_eq!(fs::read(app.join("version")).unwrap(), b"old");
        fs::create_dir(&new).unwrap();
        fs::write(new.join("version"), "new").unwrap();
        rename_bundle(&app, &new, libc::RENAME_SWAP).unwrap();
        assert_eq!(fs::read(new.join("version")).unwrap(), b"old");
        drop(stage);
        assert_eq!(fs::read(app.join("version")).unwrap(), b"new");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }
    #[test]
    fn skips_unrelated_legacy_paths() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("TeleDrive.app");
        let old = root.path().join("TeleDrive.0.1.1.previous.app");
        fs::create_dir(&old).unwrap();
        migrate_legacy_backups(&app);
        assert!(old.is_dir());
    }
    #[test]
    fn stable_updates_only() {
        let releases = json!([
            {"tag_name":"v0.1.10","draft":false,"prerelease":false},
            {"tag_name":"v1.0.0","draft":true,"prerelease":false},
            {"tag_name":"v0.2.0","draft":false,"prerelease":true},
            {"tag_name":"v2.0.0-beta","draft":false,"prerelease":false},
            {"tag_name":"v0.1.9","draft":false,"prerelease":false}
        ]);
        assert_eq!(
            available(&releases, Version::new(0, 1, 8)).unwrap()["next"],
            "0.1.10"
        );
        assert!(available(&releases, Version::new(0, 1, 10)).unwrap()["next"].is_null());
        assert!(available(&Value::Null, Version::new(0, 1, 8)).is_err());
    }
    #[test]
    #[ignore = "requires GitHub release assets"]
    fn public_package() {
        let tmp = tempfile::tempdir().unwrap();
        let version = std::env::var("TELEDRIVE_RELEASE_VERSION")
            .unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_owned());
        download_package(tmp.path(), &version).unwrap();
        let app = tmp.path().join("Installed.app");
        fs::create_dir(&app).unwrap();
        apply_package(&app, tmp.path(), &version).unwrap();
        validate_bundle(&app, &version).unwrap();
    }
    #[test]
    fn reject_forgery() {
        assert!(verify(b"fake", "forged").is_err())
    }
    #[test]
    #[ignore]
    fn live_check() {
        let result = check().unwrap();
        assert!(result["current"].is_string())
    }
    #[test]
    #[ignore]
    fn signed_bundle() {
        let p = Path::new("target/release/bundle/macos/TeleDrive.app.tar.gz");
        let mut data = fs::read(p).unwrap();
        let sig = fs::read_to_string(p.with_extension("gz.sig")).unwrap();
        verify(&data, &sig).unwrap();
        let stage = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let app = dst.path().join("TeleDrive.app");
        let session = dst.path().join("session.fixture");
        fs::write(&session, b"unchanged").unwrap();
        fs::create_dir(&app).unwrap();
        fs::write(stage.path().join("TeleDrive.app.tar.gz"), &data).unwrap();
        fs::write(stage.path().join("TeleDrive.app.tar.gz.sig"), &sig).unwrap();
        apply_package(&app, stage.path(), env!("CARGO_PKG_VERSION")).unwrap();
        drop(stage);
        assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 2);
        assert!(app.join("Contents/MacOS/teledrive").exists());
        assert_eq!(fs::read(&session).unwrap(), b"unchanged");
        data[0] ^= 1;
        assert!(verify(&data, &sig).is_err());
    }
}
