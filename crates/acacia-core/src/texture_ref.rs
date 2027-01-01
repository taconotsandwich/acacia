//! `TextureRef`: one value for every whole texture a script can name.

use crate::asset_id::AssetRef;
use crate::engine::{TextureAssetType, TextureRefParts};

/// A whole texture a script uses: an imported texture asset, an authored
/// render texture asset, a runtime texture or a render texture. Copy and
/// non-owning: an asset stays resident and a runtime or render texture stays
/// alive only while something else holds it.
///
/// It has no `serde` impl, so it never lands in saved data: a saved runtime
/// handle would mean nothing next session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TextureRef {
    parts: TextureRefParts,
}

/// Which kind of texture a [`TextureRef`] names.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureKind {
    /// An imported texture asset, named by its asset id.
    Texture,
    /// An authored render texture asset, named by its asset id.
    RenderTexture,
    /// A runtime texture a script created and fills.
    RuntimeTexture,
    /// A runtime render texture a script created and renders into.
    RuntimeRenderTexture,
}

impl TextureRef {
    /// The reference that names no texture.
    #[inline]
    pub const fn nil() -> Self {
        Self {
            parts: TextureRefParts::Nil,
        }
    }

    /// Whether this reference names no texture.
    #[inline]
    pub const fn is_nil(self) -> bool {
        matches!(self.parts, TextureRefParts::Nil)
    }

    /// The kind of texture named, or `None` for the nil reference.
    #[inline]
    pub const fn kind(self) -> Option<TextureKind> {
        match self.parts {
            TextureRefParts::Nil => None,
            TextureRefParts::Texture(_) => Some(TextureKind::Texture),
            TextureRefParts::RenderTexture(_) => Some(TextureKind::RenderTexture),
            TextureRefParts::RuntimeTexture(_) => Some(TextureKind::RuntimeTexture),
            TextureRefParts::RuntimeRenderTexture(_) => Some(TextureKind::RuntimeRenderTexture),
        }
    }

    #[inline]
    pub(crate) const fn from_parts(parts: TextureRefParts) -> Self {
        Self { parts }
    }

    #[inline]
    pub(crate) const fn parts(self) -> TextureRefParts {
        self.parts
    }
}

/// A typed texture asset reference names that asset; a nil one gives the
/// nil reference. The seal admits only texture asset types, so a mesh id
/// cannot become a texture.
impl<T: TextureAssetType> From<AssetRef<T>> for TextureRef {
    fn from(asset: AssetRef<T>) -> Self {
        const {
            assert!(
                matches!(T::KIND, TextureKind::Texture | TextureKind::RenderTexture),
                "a texture asset type names an asset kind"
            );
        }
        if asset.is_nil() {
            return Self::nil();
        }
        let id = asset.id();
        Self::from_parts(match T::KIND {
            TextureKind::RenderTexture => TextureRefParts::RenderTexture(id),
            _ => TextureRefParts::Texture(id),
        })
    }
}

#[cfg(test)]
#[path = "tests/texture_ref.rs"]
mod tests;
