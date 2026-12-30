#Requires -Version 7.4
# Installs, upgrades and uninstalls the packages in dist\, silently. It changes the machine: meant for CI runners.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location (Join-Path $PSScriptRoot '..\..')
if (-not $env:CI) { throw 'This installs and uninstalls Anotio for real. Set CI=1 to run it on a disposable machine.' }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches[0].Groups[1].Value
$msi = (Resolve-Path "dist\Anotio-$version-windows-x64.msi").Path
$setup = (Resolve-Path "dist\Anotio-$version-windows-x64-setup.exe").Path
$work = Join-Path $PWD 'target\windows'
$server = 'https://speakr.example.com'

function Assert($condition, $message) { if (-not $condition) { throw "FAILED: $message" } }

function Invoke-Installer($file, [string[]]$arguments, $expected = 0) {
    $process = Start-Process $file -ArgumentList $arguments -Wait -PassThru
    if ($process.ExitCode -ne $expected) {
        if (Test-Path "$work\msi.log") { Get-Content "$work\msi.log" -Tail 60 }
        throw "FAILED: $file $arguments exited with $($process.ExitCode), expected $expected"
    }
}

function Invoke-Msi($action, $package, [string[]]$more = @(), $expected = 0) {
    Invoke-Installer msiexec.exe (@($action, "`"$package`"", '/qn', '/l*v', "`"$work\msi.log`"") + $more) $expected
}

# A runner has no audio devices: the result may say so. It only has to start and write it.
function Test-Starts($exe) {
    $report = Join-Path $work 'probe.txt'
    Remove-Item $report -ErrorAction Ignore
    $process = Start-Process $exe -ArgumentList '--probe', '1', "`"$work\probe.mp3`"" -PassThru
    $null = $process.Handle  # without it PowerShell loses the exit code
    Assert ($process.WaitForExit(60000)) "$exe --probe did not finish"
    Assert ($process.ExitCode -eq 0) "$exe --probe exited with $($process.ExitCode)"
    Assert (Test-Path $report) "$exe --probe wrote no result"
    Get-Content $report
}

function Assert-Installed($dir) {
    foreach ($file in 'Anotio.exe', 'LICENSE', 'THIRD-PARTY-LICENSES.md') {
        Assert (Test-Path "$dir\$file") "$dir\$file is missing"
    }
    Test-Starts "$dir\Anotio.exe"
}

# Every .msi install has managed=1; server only when an administrator gave one.
function Assert-Ini($dir, $expectedServer) {
    $ini = Get-Content "$dir\anotio.ini" -Raw
    Assert ($ini -match '(?m)^\[Anotio\]\r?$' -and $ini -match '(?m)^managed=1\r?$') "anotio.ini does not say managed: $ini"
    if ($expectedServer) {
        Assert ($ini -match "(?m)^server=$([regex]::Escape($expectedServer))\r?$") "anotio.ini does not hold the server: $ini"
    } else {
        Assert ($ini -notmatch '(?m)^server=') "anotio.ini has a server nobody gave: $ini"
    }
}

# Stands for a user's recordings and settings: no uninstall may remove it.
$sentinel = Join-Path $env:LOCALAPPDATA 'Anotio\test-sentinel.txt'
New-Item -ItemType Directory -Force (Split-Path $sentinel) | Out-Null
Set-Content $sentinel 'keep'

# A second package with a higher version, from the same files, to upgrade to.
$env:DOTNET_ROLL_FORWARD = 'Major'
$newer = Join-Path $work 'newer.msi'
& "$work\wix\wix.exe" build packaging\windows\anotio.wxs -arch x64 -d Version=250.0.0 -d "SourceDir=$work\Anotio" -pdbtype none -o $newer

Write-Host '--- msi'
$dir = Join-Path $env:ProgramFiles 'Anotio'
$shortcut = Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Anotio.lnk'
Invoke-Msi /i $msi "SERVER=$server"
Assert-Installed $dir
Assert-Ini $dir $server
Assert (Test-Path $shortcut) 'No Start menu entry'
Invoke-Msi /i $newer
Assert-Installed $dir
Assert-Ini $dir $server
Invoke-Msi /i $msi @() 1603  # downgrade refused
Invoke-Msi /x $newer
Assert (-not (Test-Path $dir)) "$dir is still there"
Assert (-not (Test-Path $shortcut)) 'The Start menu entry is still there'
Assert (-not (Get-ItemProperty 'HKLM:\Software\Anotio' -Name server -ErrorAction Ignore)) 'The remembered server is still there'
Invoke-Msi /i $msi
Assert-Ini $dir ''
Invoke-Msi /x $msi

Write-Host '--- setup.exe'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Anotio'
$silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART'
Invoke-Installer $setup $silent
Assert-Installed $dir
Assert (-not (Test-Path "$dir\anotio.ini")) 'The per-user installer must not write anotio.ini'
Invoke-Installer "$dir\unins000.exe" $silent
Assert (-not (Test-Path "$dir\Anotio.exe")) "$dir\Anotio.exe is still there"

Assert (Test-Path $sentinel) 'An uninstall removed user data'
Remove-Item $sentinel
Write-Host 'All installers passed'
