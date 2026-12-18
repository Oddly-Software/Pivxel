//! Named agent documents. The main window canvas stays the unnamed document;
//! every other document is its own `SharedStudioState`, so agents that pass a
//! `doc` argument never touch each other's pixels.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::canvas::SharedStudioState;

/// Longest accepted document name.
pub const MAX_DOC_NAME_LEN: usize = 64;
/// Name that means "allocate a unique name for me" in `create_canvas`.
pub const AUTO_DOC: &str = "auto";
/// Alias for the main window canvas.
pub const MAIN_DOC: &str = "main";

pub struct DocRegistry {
    main: SharedStudioState,
    docs: Mutex<HashMap<String, SharedStudioState>>,
    next_auto: AtomicU64,
}

impl DocRegistry {
    pub fn new(main: SharedStudioState) -> Self {
        Self {
            main,
            docs: Mutex::new(HashMap::new()),
            next_auto: AtomicU64::new(1),
        }
    }

    pub fn new_shared(main: SharedStudioState) -> Arc<Self> {
        Arc::new(Self::new(main))
    }

    pub fn main(&self) -> &SharedStudioState {
        &self.main
    }

    fn map(&self) -> MutexGuard<'_, HashMap<String, SharedStudioState>> {
        self.docs.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Check a user-supplied name: 1..=64 chars of letters, digits, `_`, `-`, `.`.
    pub fn validate_name(name: &str) -> Result<(), String> {
        if name.is_empty() || name.len() > MAX_DOC_NAME_LEN {
            return Err(format!(
                "Document name must be 1 to {} characters",
                MAX_DOC_NAME_LEN
            ));
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        {
            return Err(
                "Document name may only use letters, digits, '_', '-' and '.'".to_string(),
            );
        }
        Ok(())
    }

    /// The state for `doc`: the main canvas when absent (or "main"), else the
    /// named document. The registry lock is held only to clone the Arc.
    pub fn resolve(&self, doc: Option<&str>) -> Result<SharedStudioState, String> {
        match doc {
            None | Some(MAIN_DOC) => Ok(self.main.clone()),
            Some(name) => self.get(name).ok_or_else(|| {
                format!(
                    "Unknown document '{}'. Create it with create_canvas (doc: \"{}\" or an explicit name); list_documents shows the open ones.",
                    name, AUTO_DOC
                )
            }),
        }
    }

    pub fn get(&self, name: &str) -> Option<SharedStudioState> {
        self.map().get(name).cloned()
    }

    /// Existing document with that name, or a fresh one. The flag is true when new.
    pub fn get_or_create(&self, name: &str) -> Result<(SharedStudioState, bool), String> {
        Self::validate_name(name)?;
        if name == MAIN_DOC {
            return Err("'main' is the main window canvas; omit doc to use it".to_string());
        }
        let mut map = self.map();
        if let Some(s) = map.get(name) {
            return Ok((s.clone(), false));
        }
        let state = crate::canvas::StudioState::new_shared();
        map.insert(name.to_string(), state.clone());
        Ok((state, true))
    }

    /// A fresh document under a unique name like "doc-1".
    pub fn create_auto(&self) -> (String, SharedStudioState) {
        let mut map = self.map();
        loop {
            let id = self.next_auto.fetch_add(1, Ordering::Relaxed);
            let name = format!("doc-{}", id);
            if !map.contains_key(&name) {
                let state = crate::canvas::StudioState::new_shared();
                map.insert(name.clone(), state.clone());
                return (name, state);
            }
        }
    }

    /// Remove a document; true when it existed.
    pub fn close(&self, name: &str) -> bool {
        self.map().remove(name).is_some()
    }

    /// All named documents, ordered by name (numbered names in numeric order).
    pub fn snapshot(&self) -> Vec<(String, SharedStudioState)> {
        let mut v: Vec<(String, SharedStudioState)> =
            self.map().iter().map(|(k, s)| (k.clone(), s.clone())).collect();
        v.sort_by(|a, b| natural_key(&a.0).cmp(&natural_key(&b.0)));
        v
    }

    pub fn len(&self) -> usize {
        self.map().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Sort key that puts "doc-2" before "doc-10".
fn natural_key(name: &str) -> (String, u64, String) {
    let digits_at = name.rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + 1);
    let (head, tail) = name.split_at(digits_at);
    (head.to_string(), tail.parse().unwrap_or(0), name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::StudioState;

    #[test]
    fn create_lookup_close() {
        let reg = DocRegistry::new(StudioState::new_shared());
        assert!(reg.is_empty());
        let (a, created) = reg.get_or_create("sprite_a").unwrap();
        assert!(created);
        let (a2, created2) = reg.get_or_create("sprite_a").unwrap();
        assert!(!created2);
        assert!(Arc::ptr_eq(&a, &a2));
        assert!(Arc::ptr_eq(&reg.resolve(Some("sprite_a")).unwrap(), &a));
        assert!(Arc::ptr_eq(&reg.resolve(None).unwrap(), reg.main()));
        assert!(Arc::ptr_eq(&reg.resolve(Some("main")).unwrap(), reg.main()));
        assert!(reg.resolve(Some("nope")).is_err());
        assert!(reg.close("sprite_a"));
        assert!(!reg.close("sprite_a"));
        assert!(reg.resolve(Some("sprite_a")).is_err());
    }

    #[test]
    fn names_are_validated_and_auto_names_are_unique() {
        let reg = DocRegistry::new(StudioState::new_shared());
        assert!(reg.get_or_create("").is_err());
        assert!(reg.get_or_create("bad name").is_err());
        assert!(reg.get_or_create("main").is_err());
        reg.get_or_create("doc-1").unwrap();
        let (n1, _) = reg.create_auto();
        let (n2, _) = reg.create_auto();
        assert_ne!(n1, "doc-1");
        assert_ne!(n1, n2);
        reg.get_or_create("doc-10").unwrap();
        let names: Vec<String> = reg.snapshot().into_iter().map(|(n, _)| n).collect();
        let pos = |n: &str| names.iter().position(|x| x == n).unwrap();
        assert!(pos("doc-2") < pos("doc-10"));
    }
}
