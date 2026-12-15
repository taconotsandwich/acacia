use acacia_editor_rs::{
    AssetPreviewAnswer, AssetPreviewProvider, AssetPreviewRequest, asset_preview_provider,
};

#[derive(Default)]
struct Waves;
#[asset_preview_provider("fixture.wave", data_types = [" Wave"])]
impl AssetPreviewProvider for Waves {
    fn open(
        &mut self,
        request: &AssetPreviewRequest,
    ) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        Ok(AssetPreviewAnswer::pending(request.request))
    }
    fn poll(&mut self, request: u64) -> Result<AssetPreviewAnswer, Box<dyn std::error::Error + Send + Sync>> {
        Ok(AssetPreviewAnswer::pending(request))
    }
    fn release(&mut self, _request: u64) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
}
fn main() {}
