use acacia_core::AssetId;

/// The operation an asset change describes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetChangeKind {
    Imported,
    Moved,
    Deleted,
}

/// One changed asset; a move includes its previous path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssetChangeEvent<'a> {
    pub kind: AssetChangeKind,
    pub asset: AssetId,
    pub path: &'a str,
    pub old_path: Option<&'a str>,
}

/// The typed changes passed to asset postprocessors and editor events.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssetChanges<'a> {
    pub changes: &'a [AssetChangeEvent<'a>],
}
