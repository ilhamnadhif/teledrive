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

1. [Download TeleDrive v0.1.3 (.dmg)](https://github.com/ilhamnadhif/teledrive/releases/download/v0.1.3/TeleDrive-0.1.3-macOS-arm64.dmg).
2. Open the `.dmg` and drag **TeleDrive** into **Applications**.
3. Eject the disk image and open **TeleDrive** from **Applications**.

This build is not notarized by Apple, so macOS may display a warning on first launch.

## Connect your drive

1. On **Connect Telegram**, click **How do I get my API ID and hash?** for instructions in English or Bahasa Indonesia. Copy both values from [Telegram’s API development tools](https://my.telegram.org/apps) into TeleDrive.
2. Choose your country and enter your phone number, or sign in by QR. Check the delivery method shown on the verification screen. Use **Back** to change your number. **Resend** is available only when Telegram offers another delivery method and the countdown ends.
3. Select your existing private channel and click **Scan existing drive**. If your files are encrypted, enter your recovery passphrase when prompted.

The first scan is read-only. Check your files and folders before enabling changes.

## Update

With [GitHub CLI](https://cli.github.com/) signed in, click the refresh icon on the setup screen or choose **Profile → Check for updates**. Select **Install update**, then **Restart now** or **Later**. If you are updating from v0.1.0 or v0.1.1, quit and reopen TeleDrive once. Starting with v0.1.2, updates replace the app in place.

To update manually, download the latest `.dmg` from [Releases](https://github.com/ilhamnadhif/teledrive/releases/latest), quit TeleDrive, and replace the existing app in its original folder. The Terminal installer uses `~/Applications`. Your local session stays in place.

## Design

The [interactive prototype](design/) uses sample files. See the [preview instructions](design/README.md) to run it locally.
