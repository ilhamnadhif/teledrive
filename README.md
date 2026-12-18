# TeleDrive for Mac

Browse, preview, and manage files in your existing [TeleDrive](https://github.com/Mahmud0808/TeleDrive) channel without uploading them again.

## Install

Requires **macOS 13 or later** on an **Apple silicon Mac (M1 or newer)**.

### Terminal

For a fresh install in `~/Applications`, run the following command. The installer checks the archive checksum and leaves existing installations untouched.

```sh
curl -fsSL https://raw.githubusercontent.com/ilhamnadhif/teledrive/main/install.sh | sh
```

### Manual install

1. [Download TeleDrive v0.1.0 (.dmg)](https://github.com/ilhamnadhif/teledrive/releases/download/v0.1.0/TeleDrive-0.1.0-macOS-arm64.dmg).
2. Open the `.dmg` and drag **TeleDrive** into **Applications**.
3. Eject the disk image and open **TeleDrive** from **Applications**.

This build is not notarized by Apple, so macOS may display a warning on first launch.

## Connect your drive

1. Get your **API ID** and **API hash** from [Telegram’s API development tools](https://my.telegram.org/apps) and enter them in TeleDrive.
2. Sign in with your phone number or scan the QR code with Telegram.
3. Select your existing private channel and click **Scan existing drive**. If your files are encrypted, enter your recovery passphrase when prompted.

The first scan is read-only. Check your files and folders before enabling changes.

## Update

Download the latest `.dmg` from [Releases](https://github.com/ilhamnadhif/teledrive/releases/latest), quit TeleDrive, and replace the app in **Applications**. Your local session stays in place.

If you use [GitHub CLI](https://cli.github.com/), sign in with `gh auth login` and choose **Profile → Check for updates** in TeleDrive.

## Design

The [interactive prototype](design/) uses sample files. See the [preview instructions](design/README.md) to run it locally.
