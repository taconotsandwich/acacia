use acacia_audio_mixer::command_capture::host::Rehost;

pub struct SourceGraphLoader;
impl acacia_loader::AssetLoader for SourceGraphLoader {
    type Asset = super::SourceGraphDefinition;
    fn load(
        &self,
        bytes: &[u8],
        context: &mut acacia_loader::LoadContext,
    ) -> Result<Self::Asset, acacia_loader::AssetError> {
        acacia_loader::AssetLoader::load(
            &acacia_audio_mixer::source_graph::SourceGraphLoader,
            bytes,
            context,
        )
        .map(|definition| definition.rehost::<crate::control_host::DeviceHost>())
    }
    fn extensions(&self) -> &[&str] {
        acacia_loader::AssetLoader::extensions(&acacia_audio_mixer::source_graph::SourceGraphLoader)
    }
}
