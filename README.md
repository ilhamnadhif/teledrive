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

1. [Download TeleDrive v0.2.0 (.dmg)](https://github.com/ilhamnadhif/teledrive/releases/download/v0.2.0/TeleDrive-0.2.0-macOS-arm64.dmg).
2. Open the `.dmg` and drag **TeleDrive** into **Applications**.
3. Eject the disk image and open **TeleDrive** from **Applications**.

This build is not notarized by Apple, so macOS may display a warning on first launch.

## Connect your drive

1. On **Connect Telegram**, click **How do I get my API ID and hash?** for instructions in English or Bahasa Indonesia. Copy both values from [Telegram’s API development tools](https://my.telegram.org/apps) into TeleDrive.
2. Choose your country and enter your phone number, or sign in by QR. Check the delivery method shown on the verification screen. Use **Back** to change your number. **Resend** is available only when Telegram offers another delivery method and the countdown ends.
3. Select your existing private channel and click **Scan existing drive**. If your files are encrypted, enter your recovery passphrase when prompted.

The first scan is read-only. Check your files and folders before enabling changes.

## Browse files

Scroll through files and folders in grid or list view. TeleDrive loads rows automatically. For large file lists it keeps only nearby rows on screen. Collapse **Folders** to jump straight to your files.

Visible thumbnails load first. TeleDrive reuses recent thumbnails in memory and stores an encrypted preview cache on this Mac. When Telegram has no thumbnail, generating one may require downloading the full photo. This can take longer on the first visit.

The sidebar shows your Telegram name and profile photo, or your initials if the photo is unavailable. Choose **Profile → Sync now** to refresh it.

## Offline previews and disk use

Choose **Filter → Available offline** to show files with a complete cached original or image preview. These previews use only cached data. The filter does not disconnect Telegram or pause transfers. Cache expiry and cleanup can remove these files. Use **Download** for a permanent copy.

**Storage** shows the preview database and temporary Telegram files separately. **Clear cache** also clears saved playback positions.

## Video playback

TeleDrive streams the original video. It adjusts read-ahead between 4 and 64 MiB using video bitrate and recent read speed, and keeps up to 8 MiB of recently read video blocks in memory. The footer shows the approximate TDLib read rate and the playable buffer in seconds. TDLib can also read from its local files, so this rate can differ from network throughput.

Playback may take a few seconds to start. Pausing or closing the preview stops new read-ahead requests. High-bitrate video still needs a fast connection. TeleDrive remembers up to 150 playback positions on this Mac. Clips restart from the beginning if you left within three seconds of either end.

| Control | Action |
| --- | --- |
| Space | Play or pause |
| ← / → | Seek 5 seconds, or 30 with Shift |
| ↑ / ↓ | Adjust volume |
| M | Mute or unmute |
| F or double-click | Toggle full screen |

## Photo gallery

Click a photo to browse nearby images. After a short pause, TeleDrive preloads up to two adjacent photos of 8 MiB or less each. Use the thumbnail strip or the left and right arrow keys. Zoom with **+** and **−**, the scroll wheel, or a trackpad pinch. Drag the image to pan. Press **0** to fit, **1** for actual size, **R** to rotate the preview, and **F** for full screen. Press **Esc** to leave full screen or close the viewer.

Double-click the title bar or click the diagonal arrows in the toolbar to maximize or restore the window.

## Update

Click the refresh icon on the setup screen or choose **Profile → Check for updates**. Select **Install update**, then **Restart now** or **Later**. Starting with v0.1.6, TeleDrive downloads and verifies public releases without a GitHub account. Earlier versions require [GitHub CLI](https://cli.github.com/) signed in for in-app updates.

To update manually, download the latest `.dmg` from [Releases](https://github.com/ilhamnadhif/teledrive/releases/latest), quit TeleDrive, and replace the existing app in its original folder. The Terminal installer uses `~/Applications`. Your local session stays in place.

## Design

The [interactive prototype](design/) uses sample files. See the [preview instructions](design/README.md) to run it locally.
