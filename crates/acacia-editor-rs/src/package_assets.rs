use crate::PACKAGE_SCHEME;

/// One asset an engine package editor crate embeds, prepared by its build
/// script and named `package://<package>/<path>`.
#[doc(hidden)]
pub struct PackageAsset {
    pub plugin: &'static str,
    pub package: &'static str,
    pub path: &'static str,
    pub bytes: &'static [u8],
}

#[acacia_script_rs::editor::linkme::distributed_slice]
#[linkme(crate = acacia_script_rs::editor::linkme)]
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
            #[::acacia_script_rs::editor::linkme::distributed_slice(::acacia_editor_rs::__private::EDITOR_PACKAGE_ASSETS)]
            #[linkme(crate = ::acacia_script_rs::editor::linkme)]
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

/// A path relative to a project or a package: '/'-separated, with no empty,
/// `.` or `..` segment.
pub(crate) fn is_relative_path(path: &str) -> bool {
    !path.trim().is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.split('/').any(|part| matches!(part, "" | "." | ".."))
}

/// The package and the path within it that `uri` names, when it is a
/// `package://<package>/<path>` asset.
pub(crate) fn package_path(uri: &str) -> Option<(&str, &str)> {
    let (package, path) = uri.strip_prefix(PACKAGE_SCHEME)?.split_once('/')?;
    let package_id = !package.is_empty()
        && package
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    (package_id && is_relative_path(path)).then_some((package, path))
}

/// The embedded asset `uri` names among the assets of the admitted plugins.
pub(crate) fn find(
    plugins: &crate::plugins::PluginScope,
    uri: &str,
) -> Result<&'static [u8], String> {
    let (package, path) = package_path(uri)
        .ok_or_else(|| format!("'{uri}' does not name a package://<package>/<path> asset"))?;
    EDITOR_PACKAGE_ASSETS
        .iter()
        .find(|asset| {
            plugins.admits(asset.plugin) && asset.package == package && asset.path == path
        })
        .map(|asset| asset.bytes)
        .ok_or_else(|| format!("No package editor this project runs embeds '{uri}'"))
}
