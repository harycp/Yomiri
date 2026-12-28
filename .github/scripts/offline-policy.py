"""Check the packaged default policy without calling any provider."""
import json
from pathlib import Path

def read(path):
    return Path(path).read_text(encoding="utf-8")

host = read("apps/desktop/src/lib.rs")
app = read("apps/ui/src/App.tsx")
policy = json.loads(read("apps/desktop/tauri.conf.json"))["app"]["security"]["csp"]
for forbidden in ("auth_login", "auth_register", "schedule_startup_sync",
                  "spawn_periodic_loop", "schedule_book_close_sync", "auth/callback"):
    assert forbidden not in host, forbidden
assert "checkAppUpdates(" not in app
assert "auto_check_updates: true" not in read("apps/ui/src/lib/tauri.ts")
assert "auto_check_updates: true" not in read("crates/yomiri-models/src/config.rs")
updates = read("apps/desktop/src/updates.rs")
assert "Feature::Updates" in updates.split("async fn stage_update(", 1)[1].split("\n}", 1)[0]
assert "updater:" not in read("apps/desktop/capabilities/default.json")
assert json.loads(read("apps/desktop/tauri.conf.json"))["plugins"]["updater"]["requireSignedVersion"]
assert "opener:default" not in read("apps/desktop/capabilities/default.json")
for token in policy.replace(";", " ").split():
    if token.startswith(("http:", "https:", "ws:", "wss:")):
        assert token in {"http://yomiri.localhost", "https://yomiri.localhost",
                         "http://ipc.localhost", "https://ipc.localhost"}, token

for permission, commands in {
    "Catalog": ["browse_opds_feed", "search_opds_catalog", "download_opds_book"],
    "Metadata": ["lookup_book_metadata"],
    "Cover": ["apply_book_metadata", "preview_cover"],
    "Mail": ["send_to_kindle"],
    "Updates": ["check_app_updates", "download_update"],
    "Progress": ["sync_koreader_progress", "register_koreader_account", "test_koreader_connection"],
    "Anki": ["test_anki_connection", "export_notes_to_anki", "export_vocab_to_anki"],
    "Web": ["open_web_search"],
}.items():
    for command in commands:
        body = host.split(f"async fn {command}(", 1)[1].split("\n}", 1)[0]
        assert f"Feature::{permission}" in body, command
assert "Feature::Sync" in read("apps/desktop/src/sync_manager.rs")
assert "Feature::Sync" in host
print("Offline startup and network boundary checks passed")
