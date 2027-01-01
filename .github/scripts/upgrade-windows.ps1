# This script installs real packages. It must never run against a developer profile.
param([Parameter(Mandatory)][ValidateSet('nsis','msi')][string]$Kind)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:RUNNER_OS -ne 'Windows' -or $env:GITHUB_ACTIONS -ne 'true') {
    throw 'A disposable Windows runner is required.'
}
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
if ($version -notmatch '^\d+\.\d+\.\d+$' -or [version]$version -le [version]'0.5.0') {
    throw 'Invalid upgrade version.'
}
$profileRoot = Join-Path $env:LOCALAPPDATA 'app.yomiri.reader'
if (Test-Path -LiteralPath $profileRoot) { throw 'The test profile is not empty.' }
$dir = Join-Path $env:RUNNER_TEMP "reader-$Kind"
New-Item -ItemType Directory -Path $dir | Out-Null
if ($Kind -eq 'nsis') {
    $suffix = '_x64-setup.exe'
    $expected = '8b35b6dafb9c123149da129afcadb9fc303c854af02ad1ed63129f2dc2599835'
    $pattern = "*_" + $version + "_x64-setup.exe"
    $install = Join-Path $env:LOCALAPPDATA 'Yomiri'
} else {
    $suffix = '_x64.msi'
    $expected = '8990843578df593511e2cf2e3c04212f2ed14219639046b36fa40bb1d39d9329'
    $pattern = "*_" + $version + "_x64*.msi"
    $install = Join-Path $env:ProgramFiles 'Yomiri'
}
if (Test-Path -LiteralPath $install) { throw 'A preexisting install was found.' }
$previous = "Yomiri_0.5.0$suffix"
$old = Join-Path $dir $previous
Invoke-WebRequest "https://github.com/harycp/Yomiri/releases/download/v0.5.0/$previous" -OutFile $old -MaximumRetryCount 3
if ((Get-FileHash -LiteralPath $old -Algorithm SHA256).Hash -ne $expected) { throw 'Baseline digest mismatch.' }
$files = @(Get-ChildItem -LiteralPath "$env:CARGO_TARGET_DIR\release\bundle\$Kind" -File -Filter $pattern)
if ($files.Count -ne 1) { throw 'Expected exactly one candidate package.' }

function Install-ReaderPackage([string]$Package, [string]$RequiredVersion) {
    if ($Kind -eq 'msi') {
        $program = 'msiexec.exe'
        $arguments = '/i "' + $Package + '" /qn /norestart INSTALLDIR="' + $install + '"'
    } else {
        $program = $Package
        $arguments = '/S /D=' + $install
    }
    $process = Start-Process -FilePath $program -ArgumentList $arguments -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -ne 0) { throw "$Kind install failed with $($process.ExitCode)" }
    $apps = @(Get-ChildItem -LiteralPath $install -File -Filter '*.exe' |
        Where-Object { $_.BaseName -in 'Yomiri','yomiri-desktop' })
    if ($apps.Count -ne 1) { throw 'Installed executable missing or ambiguous.' }
    $actual = $apps[0].VersionInfo.ProductVersion
    if ($actual -notmatch ('^' + [regex]::Escape($RequiredVersion) + '(\.0)?$')) { throw "Unexpected installed version $actual" }
    Write-Host "Installed $Kind $actual"
    return $apps[0].FullName
}

function Test-ReaderStart([string]$Program) {
    $reader = Start-Process -FilePath $Program -WorkingDirectory (Split-Path $Program) -PassThru -WindowStyle Hidden
    try {
        for ($i=0; $i -lt 60; $i++) {
            Start-Sleep -Seconds 1
            if ($reader.HasExited) { throw "Startup failed: $($reader.ExitCode)" }
            if ($i -ge 5 -and (Test-Path -LiteralPath "$profileRoot\vault\yomiri.db")) { return }
        }
        throw 'Reader failed to create its vault.'
    } finally {
        if (!$reader.HasExited) {
            if (!$reader.CloseMainWindow() -or !$reader.WaitForExit(10000)) {
                $reader.Kill()
                $reader.WaitForExit()
            }
        }
    }
}

function Test-ReaderData([string]$Step) {
    $env:YOMIRI_UPGRADE_STEP = $Step
    $output = cargo test --locked -p yomiri-storage --lib installed_reader_upgrade -- --ignored
    $output | Write-Host
    if ($LASTEXITCODE -or !($output -match 'test result: ok\. 1 passed')) { throw "Fixture check failed at $Step" }
}

$program = Install-ReaderPackage $old '0.5.0'
Test-ReaderStart $program
Test-ReaderData seed
Test-ReaderStart $program
$program = Install-ReaderPackage $files[0].FullName $version
1..2 | ForEach-Object {
    Test-ReaderStart $program
    Test-ReaderData verify
}
Write-Host "Verified $Kind upgrade and restart on $env:GITHUB_SHA"
