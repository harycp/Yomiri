//! Device-local session permissions. Nothing here is serialized into the library or backups.
use serde::{Deserialize, Serialize};
use std::future::Future;
use tokio::sync::watch;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Feature {
    Catalog,
    Metadata,
    Cover,
    Sync,
    Mail,
    Progress,
    Anki,
    Web,
    Updates,
}

impl Default for Permissions {
    fn default() -> Self {
        Self(watch::channel(vec![]).0)
    }
}
pub struct Permissions(watch::Sender<Vec<Feature>>);

impl Permissions {
    pub fn clear(&self) {
        self.0.send_replace(Vec::new());
    }
    pub async fn run<T>(
        &self,
        feature: Feature,
        task: impl Future<Output = Result<T, String>>,
    ) -> Result<T, String> {
        let mut grants = self.0.subscribe();
        let denied = || "Akses dinonaktifkan. Buka Pengaturan → Akses jaringan.".to_owned();
        tokio::pin!(task);
        loop {
            if !grants.borrow_and_update().contains(&feature) {
                return Err(denied());
            }
            tokio::select! {
                biased;
                _ = grants.changed() => continue,
                result = &mut task => return result,
            }
        }
    }
}

#[tauri::command]
pub fn network_permissions(policy: tauri::State<'_, Permissions>) -> Vec<Feature> {
    policy.0.borrow().clone()
}

#[tauri::command]
pub fn set_network_permission(
    policy: tauri::State<'_, Permissions>,
    feature: Option<Feature>,
    enabled: bool,
) -> Vec<Feature> {
    policy.0.send_modify(|list| {
        if let Some(f) = feature {
            list.retain(|old| *old != f);
            if enabled {
                list.push(f);
            }
        } else if !enabled {
            list.clear();
        }
    });
    policy.0.borrow().clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn grants_are_scoped_and_revocable() {
        let policy = Permissions::default();
        let job = || async { Ok(42) };
        assert!(policy.run(Feature::Catalog, job()).await.is_err());
        policy.0.send_replace(vec![Feature::Catalog]);
        assert_eq!(policy.run(Feature::Catalog, job()).await, Ok(42));
        assert!(policy.run(Feature::Mail, job()).await.is_err());
        let task = policy.run::<()>(Feature::Catalog, std::future::pending());
        tokio::pin!(task);
        tokio::select! {biased; _ = &mut task => panic!(), _ = tokio::task::yield_now()=>{}}
        policy.0.send_replace(vec![]);
        assert!(task.await.is_err());
    }
}
