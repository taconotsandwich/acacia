//! The asset preview provider of the host's preview tests: the provider its
//! C# twin `provider_fixture.cs` declares. Each call it is asked logs to
//! `previews.txt`.

use std::collections::VecDeque;

use acacia_editor_rs::{
    AssetPreviewAnswer, AssetPreviewProvider, AssetPreviewRequest, asset_preview_provider, on_code_unloading,
};

use crate::record::append;

fn log(line: String) {
    append("previews.txt", &line);
}

#[on_code_unloading]
fn unloading() {
    log("unloading".to_owned());
}

/// Finishes in the order it opened, on the next poll of any preview: a slow
/// load that does not hear about a release, as a real background load does not.
#[derive(Default)]
struct SwatchPreview {
    opened: VecDeque<(u64, String)>,
}

#[asset_preview_provider(
    "fixture.preview",
    name = "Swatch Preview",
    data_types = ["PaletteSwatch"],
    extensions = [".wavefixture", ".acaciadata"]
)]
impl AssetPreviewProvider for SwatchPreview {
    fn open(
        &mut self,
        request: &AssetPreviewRequest,
    ) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        let data_type = request.asset.data_type.as_deref().unwrap_or("none");
        log(format!("open:{}:{}:{data_type}", request.request, request.asset.id));
        if request.asset.path.contains("broken") {
            return Err("no decoder".into());
        }
        self.opened.push_back((request.request, request.asset.id.clone()));
        Ok(AssetPreviewAnswer::pending(request.request))
    }

    fn poll(&mut self, request: u64) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        log(format!("poll:{request}"));
        Ok(match self.opened.pop_front() {
            Some((opened, asset)) => AssetPreviewAnswer::ready(opened, format!("preview of {asset}"), ""),
            None => AssetPreviewAnswer::pending(request),
        })
    }

    fn release(&mut self, request: u64) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(format!("release:{request}"));
        Ok(())
    }
}
