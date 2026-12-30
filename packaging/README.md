# Releasing Anotio

## When a release happens

Merges add up on `main`. On every push, `.github/workflows/release.yml` counts the changes since the last
`vX.Y.Z` tag: one merged pull request or one direct commit is one change; release commits do not count.
When there are `RELEASE_EVERY` of them (10 unless set) it releases; below that, the run's summary says
how many there are.

- Change the number: repository Settings > Secrets and variables > Actions > Variables, `RELEASE_EVERY`
  (a positive integer).
- Release early (an urgent fix, or the **first version**, which is never automatic): Actions > Release >
  Run workflow, on `main`. The version may be left empty.

The version comes from the [Conventional Commits](https://www.conventionalcommits.org) since the last tag:
a breaking change raises the minor while the major is 0 (the major afterwards), a `feat` raises the minor,
anything else the patch. The first release takes the version in `Cargo.toml`. Do not raise it by hand.

## What the workflow does

1. Tests and packages on macOS and Windows (the Windows installers are installed and removed on the runner), with the new version written into `Cargo.toml` and `Cargo.lock`:
   - `Anotio-<version>-macos-universal.dmg`
   - `Anotio-<version>-windows-x64.msi` (per machine, for central deployment)
   - `Anotio-<version>-windows-x64-setup.exe` (per user, no administrator rights)
   - `Anotio-<version>-windows-x64-portable.zip` (needs the WebView2 Runtime, part of Windows 11)
2. Only when both passed, pushes `chore(release): vX.Y.Z` and its tag to `main` in one atomic push.
3. Publishes the GitHub Release with the packages and `SHA256SUMS.txt`, as a pre-release while the major is 0.

## When it fails

- `main` moved during the build: nothing is published, and the next push tries again.
- The release could not be created after the push: use **Re-run failed jobs**. Not "Re-run all jobs",
  which finds the tag and nothing new to release.

## Repository settings

The workflow pushes to `main` with its own `GITHUB_TOKEN`. Branch protection or a ruleset that requires pull
requests or status checks on `main` rejects that push. To protect `main`, the ruleset needs a bypass for the
identity that pushes (a GitHub App or a deploy key, which the workflow would then have to use).

## Testing the packages locally

```bash
./scripts/package-macos.sh && ./scripts/dmg-macos.sh   # for this Mac's processor
TARGETS="aarch64-apple-darwin x86_64-apple-darwin" ./scripts/package-macos.sh   # universal, needs rustup
python3 -m unittest discover -s scripts                # the release decision
```

On Windows, with Rust (MSVC), the Windows SDK, the .NET SDK and Inno Setup 6:
`pwsh packaging/windows/package.ps1`. `test-installers.ps1` installs and removes them: use a disposable machine.

Pull requests and pushes to `main` only test and build. To build and try the Windows installers without
releasing: Actions > CI > Run workflow.

## For administrators: deploying on a network

Use the `.msi`. It installs for all users in `Program Files\Anotio`, with a Start menu entry. Do not mix it with
the per-user `.exe` on the same computer.

```bat
msiexec /i Anotio-<version>-windows-x64.msi /qn /norestart SERVER=https://speakr.example.com
```

The `.msi` writes `anotio.ini` next to the program, with `managed=1` in its `[Anotio]` section: Anotio then
offers no updates, because an administrator deploys them. The per-user `.exe` and the `.zip` write no such file.

`SERVER` is optional: an `https` address Anotio suggests on first use, added to that file as `server`.
Upgrades keep it. It is not a secret. To change it, uninstall and install again, or pass it with the next upgrade.

- **Group policy**: put the `.msi` on a share the computers can read and assign it under Computer Configuration >
  Policies > Software Settings > Software installation. Group policy passes no properties, so for `SERVER`
  either make a transform (open the `.msi` in Orca, from the Windows SDK; Transform > New Transform; add `SERVER`
  to the Property table; Transform > Generate Transform) and add it under Modifications when you create the
  package (Advanced), or run the `msiexec` line above from a computer startup script instead.
- **Intune**: add it as a line-of-business app and put `SERVER=https://speakr.example.com` in the command-line
  arguments.
- **Update**: install the newer `.msi` the same way (in group policy, add it as an upgrade of the old package).
  It replaces the old version; an older one is refused.
- **Uninstall**: `msiexec /x Anotio-<version>-windows-x64.msi /qn /norestart`, with the `.msi` of the installed
  version, or remove the package from the policy. Recordings and settings (`%LOCALAPPDATA%\Anotio`) stay.
- A running Anotio is closed first. If one cannot be closed, `msiexec` returns 3010 and finishes at the next
  restart; it never restarts the computer itself.
- **WebView2 Runtime**: Windows 11 has it, and so do most Windows 10 computers. The `.msi` installs without it,
  but Anotio's windows need it. Deploy Microsoft's
  [Evergreen Standalone Installer](https://developer.microsoft.com/microsoft-edge/webview2/) with
  `MicrosoftEdgeWebview2RuntimeInstallerX64.exe /silent /install`, run as administrator.

## Signing, later

- **macOS**: an Apple Developer ID. Sign with the hardened runtime, a timestamp and a microphone
  entitlement (`com.apple.security.device.audio-input`), notarize the `.dmg` with `notarytool` and staple it.
  Until then each new version may ask again for the permissions and the Keychain.
- **Windows**: a code signing certificate (or Azure Artifact Signing). Sign `Anotio.exe` before packing it,
  and the installer and uninstaller through Inno Setup's `SignTool`.

Either needs secrets in the repository; keep them in a protected environment used only by the release.
