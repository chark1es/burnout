use crate::{Manifest, Version};
use serde::{Deserialize, Serialize};

// The single atomically replaced index is the commit point. A failed candidate
// remains below the high-water mark, even after a successful rollback.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Index {
    pub active: Option<Manifest>,
    pub previous: Option<Manifest>,
    highest: Option<Version>,
    pub attempts: Option<u8>,
}

impl Index {
    /// A late acknowledgement from the old UI must never confirm a staged update.
    pub fn confirm(&mut self, running: &Version) -> bool {
        if self.attempts.is_some_and(|n| n > 0)
            && self
                .active
                .as_ref()
                .is_some_and(|m| m.fields.ui_version == *running)
        {
            self.attempts = None;
            true
        } else {
            false
        }
    }

    pub fn accepts(&self, version: &Version, built_in: &Version) -> bool {
        version > built_in
            && self
                .highest
                .as_ref()
                .is_none_or(|highest| version > highest)
    }

    pub fn install(&mut self, manifest: Manifest) {
        self.highest = Some(manifest.fields.ui_version.clone());
        self.previous = self.active.replace(manifest);
        self.attempts = Some(0);
    }

    pub fn rollback(&mut self) {
        self.active = self.previous.take();
        self.attempts = None;
    }

    pub fn launch(&mut self, built_in: &Version) {
        if self.attempts.is_some_and(|n| n >= 2) {
            self.rollback();
        }
        let older = |m: &Manifest| m.fields.ui_version <= *built_in;
        if self.previous.as_ref().is_some_and(older) {
            self.previous = None;
        }
        if self.active.as_ref().is_some_and(older) {
            self.active = None;
            self.previous = None;
            self.attempts = None;
        }
        if let Some(count) = &mut self.attempts {
            *count += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fields;
    fn version(n: u64) -> Version {
        Version::new(1, n, 0)
    }
    fn release(n: u64) -> Manifest {
        Manifest {
            signature: String::new(),
            fields: Fields {
                ui_version: version(n),
                min_host_api: 1,
                schema_version: 1,
                notes: String::new(),
                bundle_url: String::new(),
                sha256: String::new(),
            },
        }
    }

    #[test]
    fn rollback_blocks_bad_release_and_downgrades() {
        let mut index = Index::default();
        index.install(release(1));
        index.attempts = None;
        index.install(release(2));
        for _ in 0..2 {
            index.launch(&version(0));
            assert_eq!(index.active.as_ref().unwrap().fields.ui_version, version(2));
        }
        index.launch(&version(0));
        assert_eq!(index.active.as_ref().unwrap().fields.ui_version, version(1));
        assert!(!index.accepts(&version(2), &version(0)));
        assert!(!index.accepts(&version(1), &version(0)));
        assert!(index.accepts(&version(3), &version(0)));
    }

    #[test]
    fn only_the_running_release_can_confirm_itself() {
        let mut index = Index::default();
        index.install(release(1));
        assert!(!index.confirm(&version(1)));
        index.launch(&version(0));
        assert!(!index.confirm(&version(0)));
        assert!(index.confirm(&version(1)));
        for _ in 0..3 {
            index.launch(&version(0));
        }
        assert_eq!(index.active.unwrap().fields.ui_version, version(1));
    }

    #[test]
    fn newer_embedded_discards_older_bundles() {
        let mut index = Index::default();
        index.install(release(1));
        index.install(release(2));
        index.launch(&version(3));
        assert!(index.active.is_none() && index.previous.is_none());
        assert!(!index.accepts(&version(2), &version(3)));
    }
}
