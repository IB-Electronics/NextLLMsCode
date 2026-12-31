[CmdletBinding()]
param([switch]$TestInstall)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$manifest = Join-Path $root 'src-tauri\Cargo.toml'
$installerManifest = Join-Path $PSScriptRoot 'setup\Cargo.toml'
$version = [regex]::Match((Get-Content -LiteralPath $manifest -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
foreach ($name in 'package.json','package-lock.json') {
    $raw = Get-Content -LiteralPath (Join-Path $root $name) -Raw
    $pkgVersion = [regex]::Match($raw, '(?m)^\s*"version"\s*:\s*"([^"]+)"').Groups[1].Value
    if ($pkgVersion -ne $version) { throw "Version mismatch in $name ($pkgVersion != $version)" }
}
$instVer = [regex]::Match((Get-Content -LiteralPath $installerManifest -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if ($instVer -ne $version) { throw "Version mismatch in installer/setup/Cargo.toml ($instVer != $version)" }
if (!$version) { throw 'Cargo package version missing' }
if (!$env:NEXTLLMS_UPDATE_PUBLIC_KEY) {
    $env:NEXTLLMS_UPDATE_PUBLIC_KEY = (Get-Content -LiteralPath "$env:LOCALAPPDATA\NextLLMsRelease\desktop-update-key.pub" -Raw).Trim()
}
if ([Convert]::FromBase64String($env:NEXTLLMS_UPDATE_PUBLIC_KEY).Length -ne 32) { throw 'Expected an Ed25519 public key' }

Push-Location (Split-Path $manifest -Parent)
try {
    cargo test --release
    if ($LASTEXITCODE) { throw 'Rust tests failed' }
    cargo build --release
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    $target = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    $binary = Join-Path $target 'release\nextllms-code.exe'
    if ((Get-Item -LiteralPath $binary).VersionInfo.ProductVersion -notlike "$version*") { throw 'Unexpected file version' }
    $deps = cargo tree -e normal
    if ($LASTEXITCODE -or ($deps -match '\b(tauri|wry|webview2-com)\s+v')) { throw 'Unexpected WebView dependency' }
} finally { Pop-Location }

Push-Location (Split-Path $installerManifest -Parent)
try {
    cargo test --release
    if ($LASTEXITCODE) { throw 'Installer tests failed' }
    cargo build --release
    if ($LASTEXITCODE) { throw 'Installer build failed' }
    $instTarget = (cargo metadata --format-version 1 --no-deps | ConvertFrom-Json).target_directory
    $setupExe = Join-Path $instTarget 'release\nextllms-installer.exe'
    if (!(Test-Path -LiteralPath $setupExe)) { throw 'Custom installer binary missing' }
} finally { Pop-Location }

if ($TestInstall) {
    $name = 'NLC-InstallTest-' + [guid]::NewGuid().ToString('N')
    $folder = Join-Path $env:LOCALAPPDATA "Programs\$name"
    $key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
    $link = Join-Path ([Environment]::GetFolderPath('Programs')) "$name.lnk"
    if ((Test-Path -LiteralPath $folder) -or (Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $link)) { throw 'Test sandbox already exists' }

    # 1. Fresh install
    $p = Start-Process -FilePath $setupExe -WindowStyle Hidden -ArgumentList @('/S','/NOLAUNCH',"/PAYLOAD=`"$binary`"","/VERSION=$version","/PRODUCT=$name") -Wait -PassThru
    if ($p.ExitCode -ne 0) { throw "Fresh install failed ($($p.ExitCode))" }
    if ((Get-FileHash -LiteralPath "$folder\nextllms-code.exe").Hash -ne (Get-FileHash -LiteralPath $binary).Hash) { throw 'Installed binary mismatch' }
    if (!(Test-Path -LiteralPath "$folder\Uninstaller.exe") -or !(Test-Path -LiteralPath $link)) { throw 'Uninstaller or Start menu shortcut missing' }
    if ((Get-ItemProperty -LiteralPath $key).DisplayVersion -ne $version) { throw 'Windows Uninstall registration missing' }

    # 2. Downgrade guard
    Set-ItemProperty -LiteralPath $key -Name DisplayVersion -Value '99.0.0'
    $older = Start-Process -FilePath $setupExe -WindowStyle Hidden -ArgumentList @('/S','/NOLAUNCH',"/PAYLOAD=`"$binary`"","/VERSION=$version","/PRODUCT=$name") -Wait -PassThru
    if ($older.ExitCode -ne 3 -or (Get-ItemProperty -LiteralPath $key).DisplayVersion -ne '99.0.0') { throw "Downgrade guard failed ($($older.ExitCode))" }

    # 3. Update waiting for prior PID
    Set-ItemProperty -LiteralPath $key -Name DisplayVersion -Value '0.4.30'
    $psExe = if (Get-Command pwsh -ErrorAction SilentlyContinue) { 'pwsh' } else { 'powershell' }
    $prior = Start-Process -FilePath $psExe -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 2' -PassThru
    $upd = Start-Process -FilePath $setupExe -WindowStyle Hidden -ArgumentList @('/S','/UPDATE','/NOLAUNCH',"/WAITPID=$($prior.Id)","/PAYLOAD=`"$binary`"","/VERSION=$version","/PRODUCT=$name") -Wait -PassThru
    if (!$prior.HasExited) { throw 'Installer did not wait for previous process' }
    if ($upd.ExitCode -ne 0 -or (Get-ItemProperty -LiteralPath $key).DisplayVersion -ne $version) { throw "Update failed ($($upd.ExitCode))" }

    # 4. Locked-file retry
    $lock = [IO.File]::Open("$folder\nextllms-code.exe", [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::None)
    try {
        $locked = Start-Process -FilePath $setupExe -WindowStyle Hidden -ArgumentList @('/S','/NOLAUNCH',"/PAYLOAD=`"$binary`"","/VERSION=$version","/PRODUCT=$name") -PassThru
        Start-Sleep -Milliseconds 900
        if ($locked.HasExited) { throw 'Installer did not wait for locked file' }
    } finally {
        $lock.Dispose()
    }
    if (!$locked.WaitForExit(30000) -or $locked.ExitCode -ne 0) { throw "Locked reinstall failed ($($locked.ExitCode))" }

    # 5. Shortcut target check
    $target = (New-Object -ComObject WScript.Shell).CreateShortcut($link).TargetPath
    if ($target -ne "$folder\nextllms-code.exe") { throw "Incorrect Start menu target: $target" }

    # 6. Silent uninstall
    $uninst = Start-Process -FilePath "$folder\Uninstaller.exe" -WindowStyle Hidden -ArgumentList @('/UNINSTALL','/S',"/PRODUCT=$name") -Wait -PassThru
    Start-Sleep -Milliseconds 1200
    if ($uninst.ExitCode -ne 0 -or (Test-Path -LiteralPath $key) -or (Test-Path -LiteralPath $link) -or (Test-Path -LiteralPath $folder)) { throw "Uninstall failed ($($uninst.ExitCode))" }

    Write-Output 'Custom installer passed: fresh install, downgrade guard, WAITPID update, locked retry, shortcut, and uninstall.'
}

$outSetup = Join-Path $root "NextLLMs-Code-$version-Setup.exe"
$outWeb = Join-Path $root 'NextLLMs-Code-Installer.exe'
Copy-Item -LiteralPath $setupExe -Destination $outSetup -Force
Copy-Item -LiteralPath $setupExe -Destination $outWeb -Force
$sizeKb = [Math]::Round((Get-Item -LiteralPath $outSetup).Length / 1KB, 1)
Write-Output "Custom Web-Installer size: $sizeKb KB"
Get-FileHash -LiteralPath $outSetup, $outWeb
