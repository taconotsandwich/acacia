//! The acacia-tweening package's editor. It reads and writes tween
//! documents, edits their clips from the inspector and the Timeline panel,
//! and previews a tween in the scene, registering each with the editor
//! rather than the editor knowing tweens.

#![forbid(unsafe_code)]

pub mod project;
pub mod session;
