[Español](README.es.md)

<img src="assets/anotio.svg" width="96" alt="Anotio icon: green and blue level bars">

# Anotio

A small tray app for macOS and Windows that records a meeting and sends it to your own
[Speakr](https://github.com/murtaza-nasir/speakr) server, which writes the transcript and the notes.

<img src="docs/images/bar-grabando.png" width="600" alt="Recording bar with the time, the levels of both voices and the buttons to mark a moment, pause and finish">

<img src="docs/images/home-audio.png" width="600" alt="Audio settings with the microphone, the computer audio and a level meter for each">

<img src="docs/images/save-marcas.png" width="360" alt="Window shown after recording, with the marked moments, the title, the notes and the save button">

## What it does

- **Ctrl+Alt+R** (Control+Option+R on a Mac) starts recording. The same keys stop it. You can choose
  other keys. You can also record from the tray menu.
- It records your microphone and what the computer plays into one track, each brought to a similar
  level, so both sides of a call are kept. When people talk over each other, the transcript may lose
  some of it.
- A floating bar shows the time and both voices. From it you can mark a moment, pause and finish. It
  warns you when a side has not been heard for 40 seconds.
- When you finish, you can change the title and add notes. The marked moments are added to the notes.
  If you do not touch the window for 30 seconds, or you close it, the recording is saved as it is.
  **Descartar** deletes it, after asking.
- Once a day it looks for a newer version and tells you, with a button to the download page. It does not
  download or install anything.
- A notice in the corner follows the upload. Without a connection, recordings wait on this computer and
  are uploaded later. A recording that Speakr refuses stays on disk.
- **Abrir Anotio…** in the tray menu shows the account, the audio
  devices, the shortcut and the bar, the language of the transcript and what happens to the audio after
  it is uploaded: deleted (the default), kept for a week, or always kept. The week applies to every copy
  Anotio has made, including older ones.
- Only one Anotio runs at a time. Opening it again shows the one that is running.

## Status

Early version, 0.2.0.

- It is used on macOS with Apple silicon.
- Windows is tested only by automatic checks. Nobody has used it on a real PC yet.
- There are installers, but they are not signed. Because of that, a new version on macOS can lose its
  audio permissions without any message. If the **Los demás** (the others) level stays flat, run the
  command below, open the app again and accept the prompt.

```bash
tccutil reset AudioCapture io.github.marioser.anotio
```

## What you need

- A [Speakr](https://github.com/murtaza-nasir/speakr) server, version 0.12.8 or later, and an account on it.
- macOS 14.6 or later, or Windows 10 or 11 with WebView2.
- The interface is in Spanish only for now.

## Install

Download from [Releases](https://github.com/marioser/anotio/releases):

| You have | Download |
|---|---|
| A Mac, with an Apple or Intel processor | `Anotio-<version>-macos-universal.dmg` |
| Windows, for one person | `Anotio-<version>-windows-x64-setup.exe` (no administrator rights needed) |
| Windows, many PCs on a network | `Anotio-<version>-windows-x64.msi`, see the [guide for administrators](packaging/README.md#for-administrators-deploying-on-a-network) |
| Windows, without installing | `Anotio-<version>-windows-x64-portable.zip` (needs the WebView2 Runtime, part of Windows 11) |

On a Mac, move Anotio to Applications before you turn on start at login, because that setting remembers
where the app is.

The installers are not signed by Apple or Microsoft yet:

- **macOS**: the first time you open Anotio, the system says it cannot verify it. Go to System Settings >
  Privacy & Security and choose "Open Anyway".
- **Windows**: SmartScreen shows "Windows protected your PC". Choose "More info", then "Run anyway".

Each release has a `SHA256SUMS.txt` to check the download.

## Build from source

You need [Rust](https://rustup.rs) (current stable).

```bash
git clone https://github.com/marioser/anotio.git
cd anotio
cargo test
./scripts/package-macos.sh           # macOS: dist/Anotio.app, needs the Xcode Command Line Tools
pwsh packaging/windows/package.ps1   # Windows: installers and .zip in dist/
./scripts/package-windows.sh         # macOS or Linux: a Windows .zip in dist/, needs Docker
```

The Windows script lists what it needs in [packaging/README.md](packaging/README.md#testing-the-packages-locally).
In the Docker `.zip`, keep `WebView2Loader.dll` next to `Anotio.exe`.

`Anotio --probe 10 test.mp3` records 10 seconds without the interface and writes what was heard to
`test.txt`. `Anotio --background` starts with only the tray icon, as when it starts at login.

## First use and permissions

Opening Anotio shows the setup: the server address, then your user and password, or an API token created
in Speakr. If password sign-in is turned off on your server, use a token. After that you can test both
audio levels.

macOS asks for two permissions the first time: the microphone and the system audio.

Use headphones when you can. Without them the microphone also hears the other people, a second time.

## Privacy

- The audio, with its title, date, notes and language, goes only to the server you set up.
- Anotio has no telemetry. Once a day it asks GitHub whether there is a newer version. The request carries
  only the app's name and version, but GitHub sees your internet address. You can turn it off with
  **Avisar cuando haya una versión nueva**, and copies installed and managed by your company do not ask.
- The server address must use `https`. Plain `http` is accepted only for `localhost` and private network
  addresses.
- Your password is not stored. It is exchanged for an access that can only upload recordings. That
  access, or your token, is kept in the macOS Keychain or the Windows Credential Manager.
- Signing out revokes the access made from your password, if there is a connection. A pasted token is
  only forgotten.
- Recordings that wait on this computer are plain MP3 files, not encrypted.
- Tell the participants that the meeting is being recorded, and follow the law of your country.

## Where files are kept

| | macOS | Windows |
|---|---|---|
| Settings (`ajustes.json`), waiting recordings (`grabaciones`) and kept copies (`copias`) | `~/Library/Application Support/Anotio` | `%LOCALAPPDATA%\Anotio` |
| Access to Speakr | Keychain | Credential Manager |

## Contributing

Help is welcome, in English or Spanish. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Anotio's own code is [MIT](LICENSE). The libraries it uses keep their own copyrights and licenses, listed
in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

Anotio links the LAME MP3 encoder through `mp3lame-encoder` and `mp3lame-sys`, which are LGPL-3.0 crates,
and LAME's own source is under the GNU Library General Public License, version 2 or later. Whoever
distributes a built app must keep these notices and offer the source, so that it can be rebuilt with a
modified LAME.

Speakr is a separate project by its own authors, with its own license. Anotio is not affiliated with it.
