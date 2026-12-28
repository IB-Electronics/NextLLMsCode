$ErrorActionPreference = 'Stop'
$source = $env:NL_UPDATE_SRC
$target = $env:NL_UPDATE_DST
$expected = $env:NL_UPDATE_HASH
$backup = $source + '.bak'
$directory = [IO.Path]::GetDirectoryName($target)
$installed = $false
try {
    $previous = Get-Process -Id $env:NL_UPDATE_PID -ErrorAction SilentlyContinue
    if ($previous -and !$previous.WaitForExit(30000)) {
        throw 'Die vorherige Version konnte nicht beendet werden.'
    }
    if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $expected) {
        throw 'Die heruntergeladene Datei hat eine falsche Pruefsumme.'
    }
    for ($attempt = 0; $attempt -lt 40; $attempt++) {
        try {
            [IO.File]::Replace($source, $target, $backup)
            $installed = $true
            break
        } catch {
            if ($attempt -eq 39 -or ![IO.File]::Exists($source)) { throw }
            Start-Sleep -Milliseconds 350
        }
    }
    if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $expected) {
        throw 'Die installierte Datei hat eine falsche Pruefsumme.'
    }
    Start-Process -FilePath $target -WorkingDirectory $directory
    Remove-Item -LiteralPath $backup -ErrorAction SilentlyContinue
} catch {
    $reason = $_.Exception.Message
    if ($installed -and [IO.File]::Exists($backup)) {
        try { [IO.File]::Replace($backup, $target, $null) }
        catch { $reason += [Environment]::NewLine + "Sicherung: $backup" }
    }
    Remove-Item -LiteralPath $source -ErrorAction SilentlyContinue
    Add-Type -AssemblyName System.Windows.Forms
    [void][Windows.Forms.MessageBox]::Show("Update fehlgeschlagen: $reason" + [Environment]::NewLine + $target, 'NextLLMs Code')
    exit 1
}
