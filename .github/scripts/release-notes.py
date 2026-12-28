"""Validate the tag against all version sources and render one changelog entry."""

import json
import re
import sys
import tomllib
from pathlib import Path


def version_of(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))["version"]


def notes(tag):
    if not re.fullmatch(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", tag):
        raise ValueError("Expected vMAJOR.MINOR.PATCH")
    version = tag[1:]
    workspace = tomllib.loads(Path("Cargo.toml").read_text(encoding="utf-8"))
    versions = {
        workspace["workspace"]["package"]["version"],
        version_of("apps/desktop/tauri.conf.json"),
        version_of("apps/ui/package.json"),
        version_of("package.json"),
    }
    if versions != {version}:
        raise ValueError(f"{tag} does not match the workspace versions {versions}")

    changelog = Path("CHANGELOG.md").read_text(encoding="utf-8")
    entries = [
        entry.split("\n", 1)[1].strip()
        for entry in re.split(r"^## ", changelog, flags=re.MULTILINE)
        if entry.startswith(f"{version}\n")
    ]
    if len(entries) != 1 or not entries[0]:
        raise ValueError(f"Add exactly one non-empty '## {version}' section to CHANGELOG.md")
    root = f"https://github.com/harycp/Yomiri/blob/{tag}/"
    changes = entries[0].replace("](docs/", f"]({root}docs/")
    advisory = (
        " Dependency advisories remain under review for PDF, XML, archive handling and SQLite."
        if tag == "v0.1.0"
        else ""
    )
    return f"""**Your books. Your quiet place.**

Read and annotate your own books offline on Windows and Android. No account or hosted server is required.

## Install on Windows x64

Choose one installer under **Assets**.

| File | Use |
| --- | --- |
| `Yomiri_{version}_x64-setup.exe` | Standard setup for a personal computer |
| `Yomiri_{version}_x64.msi` | Windows Installer package for managed installations |
| `SHA256SUMS.txt` | SHA-256 checksums for the Windows and Android packages |

The `.sig` files let Yomiri verify in-app updates. For a manual installation, choose the EXE or MSI.
**Windows Authenticode signing is not available.** Windows may show a warning or block the installer.
Keep your device's security protections enabled. To check the download for corruption,
run this in PowerShell in the download folder and compare the result with `SHA256SUMS.txt`.

```powershell
Get-FileHash .\\Yomiri_{version}_x64-setup.exe -Algorithm SHA256
```

## Install on Android ARM64

Download `Yomiri_{version}_arm64.apk` for Android 7.0 or newer on ARM64 devices.
The APK is signed with the Yomiri release key. If switching from a debug build,
export and verify a full ZIP outside the app before uninstalling the debug build.
Install the signed APK and restore the ZIP. Keep the backup until you verify your library.

## Before you start

- Use books and backups from trusted sources.{advisory} [Report a security issue privately]({root}SECURITY.md).
- Back up an existing library before upgrading. The source archives are for developers.

## What's in {tag}

{changes}

[Privacy and permissions]({root}PRIVACY.md) · [Backup guide]({root}docs/OFFLINE_GUIDE.md) · [View screenshots]({root}README.md#screenshots) · [Report a bug](https://github.com/harycp/Yomiri/issues/new?template=bug_report.yml)
"""


if __name__ == "__main__":
    print(notes(sys.argv[1]))
