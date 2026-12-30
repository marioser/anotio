#Requires -Version 7.4
# Builds the Windows .msi, per-user installer and portable .zip into dist\.
# Needs Rust (MSVC), the Windows SDK, the .NET SDK (for WiX) and Inno Setup.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..\..')
$root = $PWD.Path

foreach ($file in 'LICENSE', 'THIRD-PARTY-LICENSES.md') {
    if (-not (Test-Path $file)) { throw "$file is missing from the repository root" }
}
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches[0].Groups[1].Value
if (-not $version) { throw 'Cargo.toml needs a version of the form X.Y.Z' }

# The icon (resource 1, also used by the windows) and the version shown in the file's properties.
$work = Join-Path $root 'target\windows'
New-Item -ItemType Directory -Force $work | Out-Null
$numbers = $version.Replace('.', ',') + ',0'
$icon = "$root\assets\anotio.ico".Replace('\', '/')
Set-Content "$work\anotio.rc" -Encoding ascii @"
1 ICON "$icon"
1 VERSIONINFO
FILEVERSION $numbers
PRODUCTVERSION $numbers
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Mario Serrano"
      VALUE "FileDescription", "Anotio"
      VALUE "FileVersion", "$version"
      VALUE "InternalName", "Anotio"
      VALUE "LegalCopyright", "Copyright Mario Serrano. MIT License."
      VALUE "OriginalFilename", "Anotio.exe"
      VALUE "ProductName", "Anotio"
      VALUE "ProductVersion", "$version"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"@
$rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\rc.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $rc) { throw 'rc.exe not found: install the Windows SDK' }
& $rc.FullName /nologo /fo "$work\anotio.res" "$work\anotio.rc"

# Static C runtime: the app must start on a Windows without the Visual C++ Redistributable.
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$target = 'x86_64-pc-windows-msvc'
cargo rustc --release --locked --target $target --bin anotio -- -C "link-arg=$work\anotio.res"

$stage = Join-Path $work 'Anotio'
Remove-Item -Recurse -Force $stage -ErrorAction Ignore
New-Item -ItemType Directory -Force $stage, dist | Out-Null
Copy-Item "target\$target\release\anotio.exe" "$stage\Anotio.exe"
Copy-Item LICENSE, THIRD-PARTY-LICENSES.md $stage
Compress-Archive -Force -Path $stage -DestinationPath "dist\Anotio-$version-windows-x64-portable.zip"

$iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) {
    if (-not $env:CI) { throw "Inno Setup 6 not found at $iscc" }
    $setup = Join-Path $work 'innosetup.exe'
    Invoke-WebRequest 'https://github.com/jrsoftware/issrc/releases/download/is-6_7_1/innosetup-6.7.1.exe' -OutFile $setup
    if ((Get-FileHash $setup -Algorithm SHA256).Hash -ne '4d11e8050b6185e0d49bd9e8cc661a7a59f44959a621d31d11033124c4e8a7b0') {
        throw 'The downloaded Inno Setup does not have the expected checksum'
    }
    Start-Process $setup -Wait -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-'
}
& $iscc "/DAppVersion=$version" "/DSourceDir=$stage" packaging\windows\anotio.iss

# WiX 5 is MS-RL; from 6.0 its binaries carry a maintenance fee agreement. Read it before raising the version.
$wix = Join-Path $work 'wix'
if (-not (Test-Path "$wix\wix.exe")) { dotnet tool install wix --version 5.0.2 --tool-path $wix }
$env:DOTNET_ROLL_FORWARD = 'Major'
& "$wix\wix.exe" build packaging\windows\anotio.wxs -arch x64 -d "Version=$version" -d "SourceDir=$stage" `
    -pdbtype none -o "dist\Anotio-$version-windows-x64.msi"
