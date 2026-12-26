$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Only run installer checks on an isolated GitHub-hosted Windows runner.'
}
if ($env:TAG -notmatch '^v\d+\.\d+\.\d+$') { throw 'A release tag is required.' }
$version = $env:TAG.Substring(1)
$release = Join-Path $env:CARGO_TARGET_DIR 'release'
$bundle = Join-Path $release 'bundle'
$assets = (New-Item -ItemType Directory -Path 'release-assets').FullName
$setup = "Yomiri_$($version)_x64-setup.exe"
$msi = "Yomiri_$($version)_x64.msi"
$work = Join-Path $env:RUNNER_TEMP 'yomiri-installer-check'
$binary = [IO.File]::ReadAllBytes("$release\yomiri-desktop.exe")
# Latin-1 maps each byte to one character, preserving binary offsets.
$marker = '__TAURI_BUNDLE_TYPE_VAR_UNK'
$image = [Text.Encoding]::GetEncoding(28591).GetString($binary)
$offset = $image.IndexOf($marker, [StringComparison]::Ordinal)
if ($offset -lt 0 -or $offset -ne $image.LastIndexOf($marker, [StringComparison]::Ordinal)) {
    throw 'Expected one Tauri bundle marker in the release binary.'
}

function Get-Installer([string]$Pattern) {
    $files = @(Get-ChildItem -Path $Pattern -File)
    if ($files.Count -ne 1) { throw "Expected one installer matching $Pattern" }
    return $files[0].FullName
}

function Test-Payload([string]$Directory, [ValidateSet('MSI', 'NSS')][string]$Kind) {
    # Tauri patches the final three bytes of the marker in each packaged copy.
    [Text.Encoding]::ASCII.GetBytes($Kind).CopyTo($binary, $offset + $marker.Length - 3)
    $sha = [Security.Cryptography.SHA256]::Create()
    try {
        $expected = [BitConverter]::ToString($sha.ComputeHash($binary)).Replace('-', '')
    } finally {
        $sha.Dispose()
    }
    $executables = Get-ChildItem -LiteralPath $Directory -Filter '*.exe' -File -Recurse
    foreach ($file in $executables) {
        if ((Get-FileHash -LiteralPath $file.FullName).Hash -eq $expected) {
            Write-Output "Verified $($file.Name) against the release binary."
            return
        }
    }
    throw "The release binary was not found in $Directory"
}

Copy-Item -LiteralPath (Get-Installer "$bundle\nsis\*_$($version)_x64-setup.exe") -Destination "$assets\$setup"
Copy-Item -LiteralPath (Get-Installer "$bundle\msi\*_$($version)_x64*.msi") -Destination "$assets\$msi"
New-Item -ItemType Directory -Path $work | Out-Null

# Run only on a fresh, disposable Windows runner. Extract the MSI administratively.
$proc = Start-Process msiexec.exe -ArgumentList "/a `"$assets\$msi`" /qn TARGETDIR=`"$work\msi`"" -Wait -PassThru -WindowStyle Hidden
if ($proc.ExitCode -ne 0) { throw "MSI extraction failed with $($proc.ExitCode)" }
Test-Payload "$work\msi" 'MSI'

# NSIS requires /D to be the final argument, without quotes.
$proc = Start-Process -FilePath "$assets\$setup" -ArgumentList "/S /D=$work\nsis" -Wait -PassThru -WindowStyle Hidden
if ($proc.ExitCode -ne 0) { throw "NSIS setup failed with $($proc.ExitCode)" }
Test-Payload "$work\nsis" 'NSS'

$lines = foreach ($name in @($setup, $msi)) {
    $hash = (Get-FileHash -LiteralPath "$assets\$name" -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name"
}
[IO.File]::WriteAllText("$assets\SHA256SUMS.txt", ($lines -join "`n") + "`n", [Text.Encoding]::ASCII)
