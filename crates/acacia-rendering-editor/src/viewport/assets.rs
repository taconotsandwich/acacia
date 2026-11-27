use acacia_core::AssetId;
use acacia_editor_host::world_view::extensions::WorldViewImportStore;

pub(super) fn read_imported_output(
    store: &WorldViewImportStore,
    id: AssetId,
) -> Result<Option<Vec<u8>>, acacia_asset::AssetRegistryError> {
    store.read(id)
}
