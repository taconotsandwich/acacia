use super::BuildError;

pub(super) fn check_import_store_available(project_root: &std::path::Path) -> Result<(), BuildError> {
    acacia_asset::ProjectImportStore::open(project_root)
        .map(|_| ())
        .map_err(import_store_error)
}

pub(super) fn import_store_error(source: acacia_asset::AssetRegistryError) -> BuildError {
    let write_fence_busy = matches!(source, acacia_asset::AssetRegistryError::ImportWriteFenceBusy { .. });
    crate::error::AssetBuildError::ImportStore {
        source,
        write_fence_busy,
    }
    .into()
}

pub(super) fn finish_import_service<T>(
    service: &acacia_import::ProjectImportService,
    result: Result<T, BuildError>,
) -> Result<T, BuildError> {
    finish(result, service.shutdown().map_err(Into::into))
}

fn finish<T>(result: Result<T, BuildError>, shutdown: Result<(), BuildError>) -> Result<T, BuildError> {
    match (result, shutdown) {
        (result, Ok(())) => result,
        (Ok(_), Err(error)) => Err(error),
        (Err(primary), Err(BuildError::Process(mut cleanup))) => {
            if cleanup.cleanup_complete {
                return Err(primary);
            }
            match primary {
                BuildError::Process(mut primary) => {
                    primary.cleanup_complete = false;
                    primary
                        .stderr
                        .extend_from_slice(format!("\nimporter shutdown: {cleanup}").as_bytes());
                    Err(BuildError::Process(primary))
                }
                primary => {
                    cleanup
                        .stderr
                        .extend_from_slice(format!("\noriginal build failure: {primary}").as_bytes());
                    Err(BuildError::Process(cleanup))
                }
            }
        }
        (Err(primary), Err(cleanup)) => Err(BuildError::ImportShutdown {
            primary: Box::new(primary),
            cleanup: Box::new(cleanup),
        }),
    }
}

#[cfg(test)]
#[path = "../tests/build/import_lifetime/mod.rs"]
mod tests;
