use super::*;
use semver::Version;
use std::process::Command;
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
    apply_package(app, tmp, version)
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
            .arg(&new)
            .status()?
            .success(),
        "Invalid macOS app signature"
    );
    let old = app.with_extension(format!("{}.previous.app", env!("CARGO_PKG_VERSION")));
    ensure!(
        !old.exists(),
        "Move the previous backup app before updating again."
    );
    fs::rename(app, &old)?;
    if let Err(e) = fs::rename(new, app) {
        fs::rename(old, app)?;
        return Err(e.into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(app.join("Contents/MacOS/teledrive").exists());
        assert_eq!(fs::read(&session).unwrap(), b"unchanged");
        data[0] ^= 1;
        assert!(verify(&data, &sig).is_err());
    }
}
