use super::*;
use semver::Version;
use std::process::Command;
// Set only after a signed package has replaced the running bundle.
static INSTALLED: Mutex<Option<String>> = Mutex::new(None);

pub fn pending() -> Option<String> {
    INSTALLED.try_lock().ok().and_then(|v| v.clone())
}
const REPO: &str = "ilhamnadhif/teledrive";
fn gh(args: &[&str]) -> Result<Vec<u8>> {
    let path = ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"]
        .into_iter()
        .find(|v| Path::new(v).exists())
        .context("Install GitHub CLI and run gh auth login to access private releases.")?;
    let out = Command::new(path)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_HOST", "github.com")
        .output()?;
    ensure!(out.status.success(),"GitHub request failed. Check your connection, gh auth status and access to the private repository.");
    Ok(out.stdout)
}
pub fn check() -> Result<Value> {
    let releases: Value = serde_json::from_slice(&gh(&[
        "api",
        &format!("repos/{REPO}/releases?per_page=50"),
    ])?)?;
    let now = Version::parse(env!("CARGO_PKG_VERSION"))?;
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
    let name = "TeleDrive.app.tar.gz";
    gh(&[
        "release",
        "download",
        &format!("v{version}"),
        "-R",
        REPO,
        "-p",
        name,
        "-p",
        "TeleDrive.app.tar.gz.sig",
        "-D",
        tmp.to_str().context("Invalid path")?,
    ])?;
    apply_package(app, tmp, version)?;
    *installed = Some(version.to_owned());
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
