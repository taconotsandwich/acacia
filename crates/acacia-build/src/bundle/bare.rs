use std::path::Path;

use acacia_fs::copy_dir_recursive;

use super::replace_bundle_dir;

pub fn bundle_bare(
    output_dir: &Path,
    product_name: &str,
    linked_dir: &Path,
) -> Result<(), std::io::Error> {
    for artifact in [
        "libacacia_host.a",
        "acacia-runtime-linkcheck",
        "acacia_host.h",
        "data/content.image",
    ] {
        if !linked_dir.join(artifact).is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("missing bare bundle artifact: {artifact}"),
            ));
        }
    }

    replace_bundle_dir(output_dir, product_name, |bundle_dir| {
        copy_dir_recursive(linked_dir, bundle_dir)
    })
}
