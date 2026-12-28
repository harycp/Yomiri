//! Preflight temporary and permanent writes on the actual destination volume.
use std::path::Path;
use yomiri_models::{YomiriError, YomiriResult};

pub const RESERVE: u64 = 64 * 1024 * 1024;

#[cfg(windows)]
pub fn available(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: path is NUL terminated; the output pointer is valid for the call.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(unix)]
pub fn available(dir: &Path) -> Option<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut buf = MaybeUninit::uninit();
    // SAFETY: statvfs initializes the entire result on success.
    let info = unsafe {
        if libc::statvfs(path.as_ptr(), buf.as_mut_ptr()) != 0 {
            return None;
        }
        buf.assume_init()
    };
    u64::try_from(u128::from(info.f_bavail) * u128::from(info.f_frsize)).ok()
}

pub fn ensure(dir: &Path, bytes: u64) -> YomiriResult<()> {
    if available(dir).is_some_and(|free| free.saturating_sub(bytes) < RESERVE) {
        return Err(YomiriError::StorageError(
            "Ruang tidak cukup. Sisakan setidaknya 64 MB setelah operasi.".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn cleaning_stale_transfers_preserves_other_files() {
        use std::fs::{self, File};
        let root = tempfile::tempdir().unwrap();
        let vault = crate::LocalVault::open(root.path()).unwrap();
        let cache = vault.cache_dir();
        let old = cache.join(format!("saf-{}.bin", uuid::Uuid::new_v4()));
        let new = cache.join(format!("opds-{}.epub", uuid::Uuid::new_v4()));
        let other = cache.join("custom.epub");
        for file in [&old, &new, &other] {
            fs::write(file, b"1234").unwrap();
        }
        for file in [&old, &other] {
            File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(std::time::SystemTime::UNIX_EPOCH)
                .unwrap();
        }
        assert_eq!(vault.clean_stale_transfers().unwrap(), 4);
        assert!(!old.exists() && new.exists() && other.exists());
    }

    #[test]
    fn rejects_oversized_write() {
        let dir = tempfile::tempdir().unwrap();
        assert!(super::available(dir.path()).is_some());
        assert!(super::ensure(dir.path(), u64::MAX).is_err());
    }
}
