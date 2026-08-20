use acacia_core::{Asset, Resource};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_ui_style::{parse_stylesheet_with_diagnostics, Stylesheet};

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
mod tests {
    use super::*;
    use acacia_core::AssetId;

    #[test]
    fn css_loader_parses_stylesheet_from_bytes() {
        let loader = CssLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let asset = loader
            .load(b".x { color: red; }", &mut ctx)
            .expect("should load");
        assert!(
            !asset.stylesheet.rules.is_empty(),
            "parsed stylesheet should contain at least one rule"
        );
    }

    #[test]
    fn css_loader_rejects_invalid_utf8() {
        let loader = CssLoader;
        let mut ctx = LoadContext::new(AssetId::new());
        let result = loader.load(&[0xFF, 0xFE], &mut ctx);
        assert!(result.is_err(), "invalid UTF-8 should fail to load");
    }

    #[test]
    fn css_loader_extension() {
        let loader = CssLoader;
        assert_eq!(loader.extensions(), &["css"]);
    }
}
