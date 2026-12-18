# Installs (or updates) Spine on Windows, for the current user:
#   irm @BASE_URL@/install.ps1 -Headers @{Authorization='Bearer <token>'} | iex
# The server fills in the latest release when it sends this script.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'   # Invoke-WebRequest is far faster without it
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$Base = '@BASE_URL@'
$Token = '@TOKEN@'
$Version = '@VERSION@'
$File = '@WIN_FILE@'
$Sum = '@WIN_SHA256@'

if (-not $Version -or -not $File) { throw 'Spine installer: no Windows release has been published yet.' }

$dir = Join-Path $env:LOCALAPPDATA 'Programs\Spine'
$exe = Join-Path $dir 'spine.exe'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('spine-' + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Write-Host "Downloading Spine $Version..."
    $zip = Join-Path $tmp 'spine.zip'
    Invoke-WebRequest -UseBasicParsing -Headers @{ Authorization = "Bearer $Token" } -Uri "$Base/$File" -OutFile $zip
    $got = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $Sum) { throw 'Spine installer: the download is damaged (checksum mismatch). Try again.' }
    Expand-Archive -Path $zip -DestinationPath $tmp -Force

    # Ask a running Spine to close, so it saves its work first.
    $running = Get-Process -Name spine -ErrorAction SilentlyContinue
    foreach ($p in $running) {
        Write-Host 'Closing Spine...'
        [void]$p.CloseMainWindow()
        if (-not $p.WaitForExit(10000)) { throw 'Spine is still open. Close it, then run this again.' }
    }

    New-Item -ItemType Directory -Force -Path $dir | Out-Null
    Copy-Item (Join-Path $tmp 'Spine\spine.exe') $exe -Force
    Remove-Item (Join-Path $dir 'spine.exe.old') -Force -ErrorAction SilentlyContinue

    # Start menu entry.
    $lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'Spine.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $s = $shell.CreateShortcut($lnk)
    $s.TargetPath = $exe
    $s.WorkingDirectory = $dir
    $s.Description = 'Write, compile and organise a LaTeX thesis'
    $s.Save()

    # Uninstaller, listed in Settings > Apps.
    $uninstall = Join-Path $dir 'uninstall.ps1'
    @"
`$ErrorActionPreference = 'SilentlyContinue'
Get-Process -Name spine | ForEach-Object { [void]`$_.CloseMainWindow(); [void]`$_.WaitForExit(10000) }
Remove-Item '$lnk' -Force
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Spine' -Recurse -Force
Start-Process cmd -ArgumentList '/c timeout /t 2 >nul & rmdir /s /q "$dir"' -WindowStyle Hidden
"@ | Set-Content -Path $uninstall -Encoding UTF8
    $key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Spine'
    New-Item -Path $key -Force | Out-Null
    $props = @{
        DisplayName     = 'Spine'
        DisplayVersion  = $Version
        Publisher       = 'Spine'
        DisplayIcon     = "$exe,0"
        InstallLocation = $dir
        UninstallString = "powershell -NoProfile -ExecutionPolicy Bypass -File `"$uninstall`""
    }
    foreach ($k in $props.Keys) { Set-ItemProperty -Path $key -Name $k -Value $props[$k] }
    Set-ItemProperty -Path $key -Name NoModify -Value 1 -Type DWord
    Set-ItemProperty -Path $key -Name NoRepair -Value 1 -Type DWord

    Write-Host "Installed Spine $Version in $dir."
    Start-Process $exe
}
finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
