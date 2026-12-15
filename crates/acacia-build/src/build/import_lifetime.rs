use super::CliError;

pub(super) fn check_import_store_available(project_root: &std::path::Path) -> Result<(), CliError> {
    acacia_asset::ProjectImportStore::open(project_root)
        .map(|_| ())
        .map_err(import_store_error)
}

pub(super) fn import_store_error(source: acacia_asset::AssetRegistryError) -> CliError {
    let write_fence_busy = matches!(source, acacia_asset::AssetRegistryError::ImportWriteFenceBusy { .. });
    crate::error::AssetBuildError::ImportStore {
        source,
        write_fence_busy,
    }
    .into()
}

pub(super) fn finish_import_service<T>(
    service: &acacia_import::ProjectImportService,
    result: Result<T, CliError>,
) -> Result<T, CliError> {
    finish(result, service.shutdown().map_err(Into::into))
}

fn finish<T>(result: Result<T, CliError>, shutdown: Result<(), CliError>) -> Result<T, CliError> {
    match (result, shutdown) {
        (result, Ok(())) => result,
        (Ok(_), Err(error)) => Err(error),
        (Err(primary), Err(CliError::Process(mut cleanup))) => {
            if cleanup.cleanup_complete {
                return Err(primary);
            }
            match primary {
                CliError::Process(mut primary) => {
                    primary.cleanup_complete = false;
                    primary
                        .stderr
                        .extend_from_slice(format!("\nimporter shutdown: {cleanup}").as_bytes());
                    Err(CliError::Process(primary))
                }
                primary => {
                    cleanup
                        .stderr
                        .extend_from_slice(format!("\noriginal build failure: {primary}").as_bytes());
                    Err(CliError::Process(cleanup))
                }
            }
        }
        (Err(primary), Err(cleanup)) => Err(CliError::ImportShutdown {
            primary: Box::new(primary),
            cleanup: Box::new(cleanup),
        }),
    }
}

#[cfg(test)]
#[path = "../tests/build/import_lifetime/mod.rs"]
mod tests;
