[Español](CONTRIBUTING.es.md)

# Contributing to Anotio

Issues and pull requests are welcome, in English or Spanish.

## What we care about

- **A recording is never lost.** Closing the save window, in any way, keeps the recording. A crash leaves
  a playable MP3, which is uploaded at the next start. Only **Descartar**, after asking, throws one away.
- **It stays small.** Few dependencies, no framework in the page and no bundled browser. The window is one
  file, `src/ui.html`, shown by the system's WebView, and the tray icons are drawn in code.
- **Every button works.** If another app already has the shortcut you pick, Anotio says so and keeps the
  old one. The tray menu records even without a shortcut.
- **The audio belongs to the user.** It goes to their server and there is no telemetry. HTTP redirects are
  off, so the password and the token go only to the address they typed.
- **Plain words, readable by anyone.** The app says "No se oye a los demás desde hace 40 s" (the others
  have not been heard for 40 seconds), not an audio error code.

## Ways to help

- **Try the Windows build on a real PC.** Nobody has done it yet. This is the most useful help today.
- **Translate the interface.** Texts are in `src/ui.html`, in the Rust files and, for the macOS permission
  prompts, in `scripts/package-macos.sh`. There is no translation system yet, so open an issue first.
- **Report devices that do not record.**

## Reporting a bug

Include:

- System and version, the Anotio version or commit, and your Speakr version.
- The audio devices: microphone, speakers or headphones.
- The steps, what you expected and what happened.
- The result of a probe. It records 10 seconds from the default devices and writes `test.txt`.

```bash
# macOS
/Applications/Anotio.app/Contents/MacOS/Anotio --probe 10 test.mp3
# Windows, in the folder of the app. The file appears after about 10 seconds.
.\Anotio.exe --probe 10 test.mp3
```

Attach `test.txt`, not `test.mp3`. **Never attach real meeting audio, tokens or server addresses.** Check
your screenshots too.

## Security problems

Do not open a public issue. Use **Report a vulnerability** on the
[Security tab](https://github.com/marioser/anotio/security) to tell us privately.

## Proposing a change

[Open an issue](https://github.com/marioser/anotio/issues) first for anything big, and for any new
dependency. Small fixes can go straight to a pull request.

## Setup and checks

You need [Rust](https://rustup.rs) (current stable), and on macOS the Xcode Command Line Tools.

```bash
cargo test                     # unit tests
cargo run                      # run from the terminal
./scripts/package-macos.sh     # dist/Anotio.app
./scripts/package-windows.sh   # dist/Anotio-windows-x64.zip, needs Docker on macOS or Linux
python3 -m unittest discover -s scripts   # the release decision
```

Quit the installed Anotio before running your build: only one runs at a time, and both use the same
settings and recordings. To check recording and permissions on macOS, use the packaged app.

## Code map

| File | What it does |
|---|---|
| `src/main.rs` | Starts the app, runs the event loop and the `--probe` mode. |
| `src/app.rs` | Reacts to the tray, the shortcut, the windows and the uploader. |
| `src/audio.rs` | Captures the microphone and the computer audio and writes the mono MP3. |
| `src/speakr.rs` | The calls to the Speakr server: sign in, check a token, sign out, upload. |
| `src/store.rs` | Settings, the access, recordings waiting to be uploaded and local copies. |
| `src/upload.rs` | Uploads in the background and retries every minute. |
| `src/update.rs` | Looks once a day for a newer version and tells about it. |
| `src/window.rs` | Creates and places the windows. |
| `src/shortcut.rs` | The global keyboard shortcut. |
| `src/icon.rs` | Draws the tray icons. |
| `src/ui.html` | All the screens: home, setup, save window, bar and notice. |
| `scripts/` | Packaging for macOS and the Docker build for Windows, the release version and the third-party license list. |
| `packaging/` | The Windows installers, the release notes and the guide to releasing and deploying. |
| `.github/workflows/` | The checks on each pull request, and the releases. |
| `assets/` | Icons. |

## Releases

Changes add up on `main`. Every 10 of them by default (a merged pull request or a direct commit is one) the
release workflow builds and publishes a new version. A maintainer can also release earlier by hand, and the
first release is always by hand. The version comes from the Conventional Commits since the last one, so do
not raise it yourself. Details in [packaging/README.md](packaging/README.md).

## Style

- Compact Rust. Follow the code around your change.
- Code and comments in English. Comments explain why.
- Interface text in Spanish, with correct accents.
- [Conventional Commits](https://www.conventionalcommits.org/), for example `fix: keep the notes`.
- New logic comes with a test.

## Pull request checklist

- [ ] `cargo test` passes.
- [ ] New logic has a test.
- [ ] I tried it in the app, and said on which system.
- [ ] README or this guide updated if behavior changed.
- [ ] A new or updated dependency has a license that allows distribution with an MIT app, and I ran
      `python3 scripts/third-party-licenses.py`.

## License of contributions

By contributing you agree that your contribution is released under the [MIT license](LICENSE).

## Be kind

Assume good faith. Moderators may remove abuse.
