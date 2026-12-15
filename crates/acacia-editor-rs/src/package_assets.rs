use acacia_script_manifest::editor::package_asset_path;

/// One asset an engine package editor crate embeds, prepared by its build
/// script and named `package://<package>/<path>`.
#[doc(hidden)]
pub struct PackageAsset {
    pub plugin: &'static str,
    pub package: &'static str,
    pub path: &'static str,
    pub bytes: &'static [u8],
}

#[acacia_script_rs::__private::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::__private::linkme)]
#[doc(hidden)]
pub static EDITOR_PACKAGE_ASSETS: [PackageAsset] = [..];

/// Embeds the asset at `$path` under the crate's editor assets, as its build
/// script prepared it with `acacia_editor_build::compile_package_editor_assets`,
/// so the crate's windows can load it as `package://<package>/<path>`. A UI
/// document embeds compiled.
#[macro_export]
macro_rules! package_asset {
    ($path:literal) => {
        const _: () = {
            #[::acacia_script_rs::__private::linkme::distributed_slice(
                ::acacia_editor_rs::__private::EDITOR_PACKAGE_ASSETS
            )]
            #[linkme(crate = ::acacia_script_rs::__private::linkme)]
            static ASSET: ::acacia_editor_rs::__private::PackageAsset = ::acacia_editor_rs::__private::PackageAsset {
                plugin: ::core::env!("CARGO_CRATE_NAME"),
                package: ::core::env!(
                    "ACACIA_EDITOR_PACKAGE",
                    "call acacia_editor_build::compile_package_editor_assets from this crate's build script"
                ),
                path: $path,
                bytes: ::core::include_bytes!(::core::concat!(
                    ::core::env!("OUT_DIR"),
                    "/package-editor-assets/",
                    $path
                )),
            };
        };
    };
}

/// The embedded asset `uri` names among the assets of the admitted plugins.
pub(crate) fn find(
    plugins: &crate::plugins::PluginScope,
    uri: &str,
) -> Result<&'static [u8], crate::PackageAssetError> {
    let (package, path) =
        package_asset_path(uri).ok_or_else(|| crate::PackageAssetError::InvalidUri { uri: uri.to_owned() })?;
    EDITOR_PACKAGE_ASSETS
        .iter()
        .find(|asset| plugins.admits(asset.plugin) && asset.package == package && asset.path == path)
        .map(|asset| asset.bytes)
        .ok_or_else(|| crate::PackageAssetError::NotEmbedded { uri: uri.to_owned() })
}
