//! An `ArtifactReader` over a closure, recording the ids it hears do not
//! decode.

use std::cell::RefCell;

use acacia_core::AssetId;
use acacia_loader::ArtifactReader;

pub(crate) struct Artifacts<F> {
    read: F,
    undecodable: RefCell<Vec<AssetId>>,
}

impl<F: Fn(AssetId) -> Option<Vec<u8>>> Artifacts<F> {
    pub(crate) fn new(read: F) -> Self {
        Self {
            read,
            undecodable: RefCell::new(Vec::new()),
        }
    }

    /// The ids handed back as undecodable, in the order they were.
    pub(crate) fn undecodable(&self) -> Vec<AssetId> {
        self.undecodable.borrow().clone()
    }
}

impl<F: Fn(AssetId) -> Option<Vec<u8>>> ArtifactReader for Artifacts<F> {
    fn read(&self, id: AssetId) -> Option<Vec<u8>> {
        (self.read)(id)
    }

    fn undecodable(&self, id: AssetId, message: String) {
        assert!(!message.is_empty(), "an undecodable artifact names its error");
        self.undecodable.borrow_mut().push(id);
    }
}
