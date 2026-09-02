use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_video::{
    default_registry, DecodeRequest, FileSource, VideoCodec, VideoContainer, VideoSource,
};
use acacia_video_fixtures::conformance::record_rav1d_reference;

use crate::generate::{GeneratedFixtures, GeneratedReference};

const REFERENCE_DIRECTORY: &str = "references";
const REFERENCE_EXTENSION: &str = "acvr";

/// Decode and store every reference-bearing fixture through forced rav1d selection.
pub(super) fn generate_all(generated: &mut GeneratedFixtures) -> Result<(), String> {
    let registry = default_registry().map_err(|error| format!("build decode registry: {error}"))?;
    for fixture in &mut generated.fixtures {
        if !fixture.spec.has_decoded_reference() {
            continue;
        }
        let output = fixture
            .path
            .parent()
            .ok_or_else(|| format!("{} has no output directory", fixture.path.display()))?;
        let relative = reference_file(fixture.spec.file)?;
        let path = output.join(&relative);
        let parent = path
            .parent()
            .ok_or_else(|| format!("{} has no reference directory", path.display()))?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("create reference directory {}: {error}", parent.display()))?;
        let source = FileSource::open(&fixture.path).map_err(|error| {
            format!(
                "open {} for rav1d reference: {error}",
                fixture.path.display()
            )
        })?;
        let source: Arc<dyn VideoSource> = source;
        let request = DecodeRequest::new(
            VideoCodec::Av1,
            VideoContainer::WebM,
            fixture.spec.video.width,
            fixture.spec.video.height,
        );
        let bytes = record_rav1d_reference(registry, fixture.spec.file, source, request)
            .map_err(|error| format!("record {} reference: {error}", fixture.spec.file))?;
        fs::write(&path, bytes)
            .map_err(|error| format!("write rav1d reference {}: {error}", path.display()))?;
        fixture.reference = Some(GeneratedReference {
            file: path_string(&relative),
            path,
        });
    }
    Ok(())
}

fn reference_file(fixture: &str) -> Result<PathBuf, String> {
    let stem = Path::new(fixture)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| format!("fixture name {fixture:?} has no UTF-8 stem"))?;
    Ok(Path::new(REFERENCE_DIRECTORY).join(format!("{stem}.{REFERENCE_EXTENSION}")))
}

fn path_string(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}
