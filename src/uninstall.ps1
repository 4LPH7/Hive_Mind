$ErrorActionPreference = 'Stop'
$dest = [IO.Path]::GetFullPath($env:HIVE_SETUP_DEST)
$shortcut = [IO.Path]::Combine([Environment]::GetFolderPath('Programs'), 'Hive Mind.lnk')
if ([IO.File]::Exists($shortcut)) {
    $link = (New-Object -ComObject WScript.Shell).CreateShortcut($shortcut)
    if ($link.TargetPath -eq $dest -and $link.Arguments -in 'ui', 'setup') {
        [IO.File]::Delete($shortcut)
    }
}
if (![IO.File]::Exists($dest)) { return }
# Both in full: Windows may have started this program by a short path such as C:\Users\RUNNER~1
if ([IO.Path]::GetFullPath($env:HIVE_SETUP_EXE) -ne $dest) {
    [IO.File]::Delete($dest)
    return
}
# Windows locks the running image. Retire it under a unique name so a fresh install is never deleted.
$env:HIVE_RETIRED = $dest + '.' + [Guid]::NewGuid().ToString() + '.old'
[IO.File]::Move($dest, $env:HIVE_RETIRED)
$cleanup = 'for ($i=0; $i -lt 60; $i++) { try { [IO.File]::Delete($env:HIVE_RETIRED); break } catch { Start-Sleep -Milliseconds 500 } }'
Start-Process -WindowStyle Hidden -FilePath (Join-Path $PSHOME 'powershell.exe') -ArgumentList '-NoProfile','-Command',$cleanup
Write-Output 'Windows will finish cleanup after Hive exits. Close all running clients.'
