#!/usr/bin/env python3
"""Writes THIRD-PARTY-LICENSES.md from Cargo.lock and the licence files of each crate."""

import hashlib
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGETS = [
    # The universal macOS app.
    "aarch64-apple-darwin", "x86_64-apple-darwin",
    # The released Windows packages, and the container build of scripts/package-windows.sh.
    "x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu",
]
NAMES = ("license", "licence", "copying", "copyright", "notice", "unlicense")

# The crate that carries Microsoft's WebView2 loader has no licence file for it. This text is LICENSE.txt
# of Microsoft's NuGet package of the same SDK version, whose x64 files are the same. When a hash
# changes, take the text again from the package of the new version.
WEBVIEW2_VERSION = "1.0.3800.47"
WEBVIEW2_FILES = {
    "WebView2Loader.dll": "86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5",
    "WebView2LoaderStatic.lib": "89c6b872783b8f6c3cedbff618adb42082d455c615453ae10cfc753f1e8f25d8",
}
WEBVIEW2_LICENCE = """\
Copyright (C) Microsoft Corporation. All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * The name of Microsoft Corporation, or the names of its contributors
may not be used to endorse or promote products derived from this
software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE."""


def crates():
    """Every crate linked into the app or used to build it, on either system. Dev-only ones are left out."""
    found = {}
    for target in TARGETS:
        meta = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target], cwd=ROOT))
        nodes = {node["id"]: node for node in meta["resolve"]["nodes"]}
        seen, todo = set(), [meta["resolve"]["root"]]
        while todo:
            for dep in nodes[todo.pop()]["deps"]:
                if dep["pkg"] not in seen and any(kind["kind"] != "dev" for kind in dep["dep_kinds"]):
                    seen.add(dep["pkg"])
                    todo.append(dep["pkg"])
        for package in meta["packages"]:
            if package["id"] in seen:
                found[(package["name"], package["version"])] = package
    return [found[key] for key in sorted(found)]


def folder(crate):
    return Path(crate["manifest_path"]).parent


def read(path):
    text = path.read_text(encoding="utf-8-sig", errors="replace")
    return "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")


def licence_files(crate):
    base = folder(crate)
    files = set()
    for entry in base.iterdir():
        if entry.name.lower().startswith(NAMES):
            files.update(p for p in entry.rglob("*") if p.is_file()) if entry.is_dir() else files.add(entry)
    if crate["license_file"]:
        files.add((base / crate["license_file"]).resolve())
    return sorted(files, key=lambda p: p.name)


def label(crate):
    return f"{crate['name']} {crate['version']}"


def download(crate):
    name, version = crate["name"], crate["version"]
    return f"https://static.crates.io/crates/{name}/{name}-{version}.crate"


def cell(text):
    return text.replace("|", "\\|") if text else "not given"


def fenced(text):
    return f"~~~~text\n{text}\n~~~~"


def main():
    all_crates = crates()
    by_name = {crate["name"]: crate for crate in all_crates}
    lame, encoder, webview = by_name["mp3lame-sys"], by_name["mp3lame-encoder"], by_name["webview2-com-sys"]

    for name, sha256 in WEBVIEW2_FILES.items():
        if hashlib.sha256((folder(webview) / "x64" / name).read_bytes()).hexdigest() != sha256:
            raise SystemExit(f"{name} changed: update its version, hash and licence in this script.")

    out = [
        "# Third-party licences",
        "",
        "Generated by `scripts/third-party-licenses.py`. Do not edit by hand.",
        "",
        "Anotio is built with the libraries listed here. Each one keeps its own copyright and its own licence.",
        "Anotio's MIT licence ([LICENSE](LICENSE)) covers only Anotio's own code.",
        "",
        "## LAME (MP3 encoder)",
        "",
        "Anotio records MP3 with LAME, linked statically through two Rust crates:",
        "",
    ]
    out += [f"- {label(c)}, {c['license']}, [source]({download(c)}), {c['repository']}" for c in (encoder, lame)]
    out += [
        "",
        f"The crate {label(lame)} includes LAME's own source in its `lame/` folder, with its own licence:",
        "",
        "- `lame/COPYING` is the GNU Library General Public License, version 2, June 1991.",
        "- The headers of the source files (for example `lame/libmp3lame/lame.c`) allow version 2 of that",
        "  licence \"or (at your option) any later version\".",
        "- `lame/LICENSE` says, in full:",
        "",
        fenced(read(folder(lame) / "lame" / "LICENSE")),
        "",
        "Anotio does not modify LAME. LAME's web site is <https://lame.sourceforge.io/>.",
        f"The source used to build Anotio is in the [{lame['name']} download]({download(lame)}).",
        "",
        "The complete source of Anotio and its build scripts are at <https://github.com/marioser/anotio>,",
        "so anyone can rebuild the app with a modified LAME:",
        "",
        f"1. Extract the {lame['name']} download into a folder inside the repository, and change `lame/`.",
        "2. Add this to `Cargo.toml`:",
        "",
        fenced(f"[patch.crates-io]\nmp3lame-sys = {{ path = \"{lame['name']}-{lame['version']}\" }}"),
        "",
        "3. Run `cargo fetch`, which writes the change into `Cargo.lock`.",
        "4. Run the packaging script for your system: `scripts/package-macos.sh`,",
        "   `packaging/windows/package.ps1` or `scripts/package-windows.sh`.",
        "",
        "LGPL-3.0 adds its terms to the GNU General Public License, version 3. Its full text is in",
        "[GNU General Public License, version 3](#gnu-general-public-license-version-3), below.",
        "",
        "## MPL-2.0 libraries",
        "",
        "Used without changes. Their source code:",
        "",
    ]
    out += [f"- {label(c)}: [source]({download(c)}), {c['repository']}"
            for c in all_crates if "MPL" in (c["license"] or "")]
    out += [
        "",
        "## Microsoft code in the Windows packages",
        "",
        "**Released packages** (`.msi`, setup `.exe` and portable `.zip`, built with MSVC by",
        "`packaging/windows/package.ps1`):",
        "",
        "- `Anotio.exe` links Microsoft's WebView2 loader statically (`WebView2LoaderStatic.lib`). No DLL is",
        "  shipped.",
        "- It also links the Microsoft C runtime statically (the Visual C++ runtime and the Universal CRT). That",
        "  code is Microsoft's and is distributed under the licence terms of Visual Studio and its Build Tools:",
        "  <https://visualstudio.microsoft.com/license-terms/>.",
        "",
        "**Container build** (`scripts/package-windows.sh`, GNU toolchain):",
        "",
        "- The package ships Microsoft's `WebView2Loader.dll` next to `Anotio.exe`.",
        "- `Anotio.exe` links parts of the MinGW-w64 runtime of the Debian toolchain that builds it:",
        "  <https://www.mingw-w64.org/>. It is not a crate and is not listed below.",
        "",
        "### WebView2 loader licence",
        "",
        f"Both loader files come from the crate {label(webview)} (the crate's own code is {webview['license']}) and",
        f"are version {WEBVIEW2_VERSION} of the Microsoft.Web.WebView2 SDK. The crate has no licence file for them.",
        "This is `LICENSE.txt` of",
        f"<https://www.nuget.org/packages/Microsoft.Web.WebView2/{WEBVIEW2_VERSION}>, which follows the text of the",
        "BSD 3-Clause licence:",
        "",
        fenced(WEBVIEW2_LICENCE),
        "",
        "## Not listed below",
        "",
        "- Speakr is a separate project with its own licence (AGPL-3.0). It is not included in Anotio:",
        "  <https://github.com/murtaza-nasir/speakr>.",
        "- The Rust standard library (MIT or Apache-2.0) is linked into the app: <https://github.com/rust-lang/rust>.",
        "- The setup `.exe` is made with Inno Setup (<https://jrsoftware.org/files/is/license.txt>) and the `.msi`",
        "  with the WiX Toolset (<https://github.com/wixtoolset/wix/blob/main/LICENSE.TXT>).",
        "- The WebView itself belongs to the system (WebKit on macOS, WebView2 on Windows).",
        "",
        "## All crates",
        "",
        "The crates in the app or used to build it, for macOS (Apple silicon and Intel) and Windows (x64, MSVC and GNU).",
        "",
        "| Crate | Version | Licence | Repository | Authors |",
        "|---|---|---|---|---|",
    ]
    out += [
        f"| {c['name']} | {c['version']} | {cell(c['license'])} | {cell(c['repository'])} "
        f"| {cell(', '.join(c['authors']).replace('<', '&lt;'))} |"
        for c in all_crates
    ]

    texts, missing = {}, []
    for crate in all_crates:
        files = licence_files(crate)
        if crate is lame:
            files.append(folder(lame) / "lame" / "COPYING")
        if not files:
            missing.append(crate)
        for path in files:
            text = read(path)
            # Copies that differ only in line breaks or indentation are one text.
            _, users = texts.setdefault(" ".join(text.split()), (text, []))
            entry = f"{label(crate)} (`{path.relative_to(folder(crate).resolve()).as_posix()}`)"
            if entry not in users:
                users.append(entry)

    out += [
        "",
        "## Crates without a licence file",
        "",
        "These crates declare the licence shown but ship no licence or copyright text of their own.",
        "",
    ]
    out += [f"- {label(c)}: {c['license']}, {c['repository']}" for c in missing]
    out += ["", "## Licence and copyright texts", "", "Each different text appears once, with the crates that carry it."]
    for number, (text, users) in enumerate(sorted(texts.values(), key=lambda item: item[1]), 1):
        out += ["", f"### Text {number}", "", "Used by: " + ", ".join(users), "", fenced(text)]
        # No crate carries the GPL, and LGPL-3.0 section 4(b) asks for a copy of it next to its own text.
        if any(user.startswith(label(lame) + " (`LICENSE`)") for user in users):
            gpl = (ROOT / "licenses" / "GPL-3.0.txt").read_text(encoding="utf-8").strip("\n")
            out += ["", "### GNU General Public License, version 3", "",
                    "The LGPL-3.0 above adds its terms to this licence. Copy of",
                    "<https://www.gnu.org/licenses/gpl-3.0.txt> (`licenses/GPL-3.0.txt`).", "", fenced(gpl)]

    (ROOT / "THIRD-PARTY-LICENSES.md").write_text("\n".join(out) + "\n", encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
