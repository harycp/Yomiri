fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/icon.png");
    // Tauri recreates gen/android on fresh checkouts. Install the activity
    // before Gradle compiles Kotlin, including local Android builds.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        println!("cargo:rerun-if-changed=android/MainActivity.kt");
        println!("cargo:rerun-if-env-changed=TAURI_ANDROID_PROJECT_PATH");
        if let Some(root) = std::env::var_os("TAURI_ANDROID_PROJECT_PATH") {
            let activity = std::path::PathBuf::from(root)
                .join("app/src/main/java/app/yomiri/reader/MainActivity.kt");
            let source = include_bytes!("android/MainActivity.kt");
            if std::fs::read(&activity).as_deref().ok() != Some(source.as_slice()) {
                std::fs::write(activity, source).expect("install Android reader activity");
            }
        }
    }
    tauri_build::build();
}
