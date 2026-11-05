use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_style::{Stylesheet, parse_stylesheet_with_diagnostics};

/// A parsed external stylesheet, loaded from a `.css` file referenced by a
/// `<link rel="stylesheet" href="...">` tag.
pub struct CascadingStyleSheets {
    pub stylesheet: Stylesheet,
}

impl Resource for CascadingStyleSheets {}
impl Asset for CascadingStyleSheets {
    const TYPE_NAME: &'static str = "acacia.uicore.cascadingstylesheets";
}

/// Asset loader for `.css` files. Parses the UTF-8 bytes into a `Stylesheet`
/// using the same parser used for inline `<style>` blocks.
pub struct CssLoader;

impl AssetLoader for CssLoader {
    type Asset = CascadingStyleSheets;

    fn load(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<CascadingStyleSheets, AssetError> {
        let css = String::from_utf8(bytes.to_vec())
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let (stylesheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        // The runtime drops CSS it cannot honor exactly as before; surface why
        // so authors are not left staring at a silently-ignored rule. The asset
        // id identifies which `.css` file the diagnostics belong to.
        for diagnostic in &diagnostics {
            tracing::warn!(
                target: "acacia_ui::css",
                asset = %ctx.asset_id,
                "dropped CSS in stylesheet: {diagnostic}"
            );
        }
        Ok(CascadingStyleSheets { stylesheet })
    }

    fn extensions(&self) -> &[&str] {
        &["css"]
    }
}

#[cfg(test)]
#[path = "tests/css_loader/mod.rs"]
mod tests;
