//! The registries and manifests this process read from generations and found
//! canonical, by the hash of their text. Equal text parses to an equal value,
//! so a text that was read before is hashed but not parsed and written out to
//! compare again.

use alloc::collections::VecDeque;
use alloc::sync::Arc;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::Sha256Digest;

/// The text whose values one list keeps, above which it drops those not used
/// for longest: a few generations of a large project.
const KEPT_TEXT_BYTES: usize = 32 * 1024 * 1024;

pub(super) struct CheckedDocuments<T> {
    /// The value used last is at the back.
    documents: Mutex<VecDeque<CheckedDocument<T>>>,
}

struct CheckedDocument<T> {
    sha256: Sha256Digest,
    text_bytes: usize,
    value: Arc<T>,
}

impl<T: Clone> CheckedDocuments<T> {
    pub(super) const fn new() -> Self {
        Self {
            documents: Mutex::new(VecDeque::new()),
        }
    }

    /// The value of `source`, a text the caller found to hash to `sha256`:
    /// the one kept for that hash, or what `check` makes of the text. An error
    /// is not kept.
    pub(super) fn value<E>(
        &self,
        sha256: &Sha256Digest,
        source: &str,
        check: impl FnOnce(&str) -> Result<T, E>,
    ) -> Result<T, E> {
        if let Some(value) = self.kept(sha256) {
            return Ok(T::clone(&value));
        }
        let value = check(source)?;
        self.keep(sha256, source.len(), &value);
        Ok(value)
    }

    fn kept(&self, sha256: &Sha256Digest) -> Option<Arc<T>> {
        let mut documents = self.documents();
        let index = documents.iter().position(|document| &document.sha256 == sha256)?;
        let document = documents.remove(index)?;
        let value = Arc::clone(&document.value);
        documents.push_back(document);
        Some(value)
    }

    fn keep(&self, sha256: &Sha256Digest, text_bytes: usize, value: &T) {
        let document = CheckedDocument {
            sha256: sha256.clone(),
            text_bytes,
            value: Arc::new(value.clone()),
        };
        let mut documents = self.documents();
        documents.retain(|kept| kept.sha256 != document.sha256);
        documents.push_back(document);
        let mut kept_bytes = documents.iter().map(|document| document.text_bytes).sum::<usize>();
        while kept_bytes > KEPT_TEXT_BYTES
            && let Some(dropped) = documents.pop_front()
        {
            kept_bytes -= dropped.text_bytes;
        }
    }

    fn documents(&self) -> MutexGuard<'_, VecDeque<CheckedDocument<T>>> {
        self.documents.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "../tests/project_import_store/checked_documents/mod.rs"]
mod tests;
