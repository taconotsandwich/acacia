use super::AssetDocument;
use crate::EditorTransactionId;
use crate::project::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, committed_generation, import_project_file,
    write_project_file_atomically,
};
use crate::state::EditorState;
use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;

pub struct AssetDocumentEdit {
    pub transaction_id: EditorTransactionId,
    pub label: String,
    pub source: &'static str,
}

impl AssetDocument {
    pub fn rewrite_in_transaction<E: From<EditorProjectError>>(
        self,
        service: &ProjectImportService,
        state: &mut EditorState,
        edit: AssetDocumentEdit,
        rewrite: impl FnOnce(&std::path::Path, &[u8]) -> Result<Vec<u8>, E>,
    ) -> Result<(AssetFilesystemOperation, Option<String>), E> {
        let Self {
            project_dir,
            write,
            before_generation_sha256,
            id: asset_id,
            source_file,
        } = self;
        let current_bytes = std::fs::read(&source_file).map_err(EditorProjectError::from)?;
        let after_bytes = rewrite(&source_file, &current_bytes)?;
        write_project_file_atomically(&source_file, &after_bytes)?;
        drop(write);
        let import_error =
            import_project_file(service, &source_file, ProjectImportOptions::new(true))
                .err()
                .map(|error| error.to_string());
        let store = match ProjectImportStore::open(&project_dir) {
            Ok(store) => store,
            Err(error) => {
                rollback_source(
                    service,
                    &source_file,
                    &current_bytes,
                    &before_generation_sha256,
                    &before_generation_sha256,
                )?;
                return Err(EditorProjectError::from(error).into());
            }
        };
        let after_generation_sha256 = committed_generation(&store)?;
        let assets =
            match asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)
            {
                Ok(assets) => assets,
                Err(error) => {
                    rollback_source(
                        service,
                        &source_file,
                        &current_bytes,
                        &after_generation_sha256,
                        &before_generation_sha256,
                    )?;
                    return Err(error.into());
                }
            };
        state.record_asset_filesystem_edit_in_transaction(
            edit.transaction_id,
            edit.label.clone(),
            assets,
        );
        state.report_info(format!("{}.", edit.label), edit.source);
        Ok((
            AssetFilesystemOperation {
                transaction_id: edit.transaction_id,
                label: edit.label,
                project_dir,
                before_generation_sha256,
                after_generation_sha256,
                moves: Vec::new(),
                rewrites: vec![AssetFileRewrite {
                    file: source_file.clone(),
                    reimport_file: source_file,
                    asset_id,
                    before_bytes: Some(current_bytes),
                    after_bytes,
                }],
            },
            import_error,
        ))
    }
}

fn rollback_source(
    service: &ProjectImportService,
    source_file: &std::path::Path,
    bytes: &[u8],
    expected_generation_sha256: &acacia_asset::Sha256Digest,
    generation_sha256: &acacia_asset::Sha256Digest,
) -> Result<(), EditorProjectError> {
    let activation =
        service.prepare_generation_activation(expected_generation_sha256, generation_sha256)?;
    write_project_file_atomically(source_file, bytes)?;
    activation.commit()?;
    Ok(())
}
