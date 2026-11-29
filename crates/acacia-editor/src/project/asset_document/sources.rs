use super::AssetDocument;
use crate::project::{
    AssetFileRewrite, AssetFilesystemOperation, AssetLifecycleScan, EditorProjectError,
    ProjectImportOptions, asset_entries_from_store, committed_generation, import_project_file,
    write_project_file_atomically,
};
use crate::state::EditorState;
use acacia_asset::ProjectImportStore;
use acacia_import::ProjectImportService;
use std::path::{Path, PathBuf};

pub struct AssetSourceRewrite {
    pub file: PathBuf,
    pub before_bytes: Vec<u8>,
    pub after_bytes: Vec<u8>,
}

pub struct AssetSourceDescription {
    pub label: String,
    pub report: String,
}
impl AssetDocument {
    pub fn rewrite_sources<T, E: From<EditorProjectError>>(
        self,
        service: &ProjectImportService,
        state: &mut EditorState,
        source: &'static str,
        describe: impl FnOnce(&T) -> AssetSourceDescription,
        rewrite: impl FnOnce(&Path, &Path) -> Result<(Vec<AssetSourceRewrite>, T), E>,
    ) -> Result<(AssetFilesystemOperation, T), E> {
        let Self {
            project_dir,
            write,
            before_generation_sha256,
            id,
            source_file,
        } = self;
        let (candidates, result) = rewrite(&project_dir, &source_file)?;
        let AssetSourceDescription { label, report } = describe(&result);
        let mut rewrites = Vec::new();
        for candidate in candidates {
            if candidate.before_bytes == candidate.after_bytes {
                continue;
            }
            write_project_file_atomically(&candidate.file, &candidate.after_bytes)?;
            rewrites.push(AssetFileRewrite {
                file: candidate.file,
                reimport_file: source_file.clone(),
                asset_id: id,
                before_bytes: Some(candidate.before_bytes),
                after_bytes: candidate.after_bytes,
            });
        }
        if rewrites.is_empty() {
            return Ok((
                AssetFilesystemOperation::unchanged(label, project_dir, before_generation_sha256),
                result,
            ));
        }
        drop(write);
        let _ = import_project_file(service, &source_file, ProjectImportOptions::new(true));
        let store = ProjectImportStore::open(&project_dir).map_err(EditorProjectError::from)?;
        let after_generation_sha256 = committed_generation(&store)?;
        let transaction_id = state.record_asset_filesystem_edit(
            label.clone(),
            asset_entries_from_store(service, &project_dir, &store, AssetLifecycleScan::Fast)?,
        );
        state.report_info(report, source);
        Ok((
            AssetFilesystemOperation {
                transaction_id,
                label,
                project_dir,
                before_generation_sha256,
                after_generation_sha256,
                moves: Vec::new(),
                rewrites,
            },
            result,
        ))
    }
}
