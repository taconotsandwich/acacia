use super::*;

pub(super) fn analyze(
    importer: &AcaciaDataImporter,
    request: &ImportAnalyzeRequest,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let source = Path::new(request.source_path());
    let type_name = read_acaciadata_type_header(source)?;
    let selected = match type_name.as_str() {
        #[cfg(feature = "acacia-graph")]
        "Graph" => format!(
            "handler:Graph:{}",
            crate::acaciadata_graph::graph_fingerprint_salt(&importer.graph_compilers, source)?
        ),
        other => format!("type:{other}"),
    };
    let mut analysis =
        ImportAnalysis::new(format!("{ACACIADATA_IMPORTER_FINGERPRINT}|{selected}"))?;
    match type_name.as_str() {
        #[cfg(feature = "acacia-render2d")]
        "AnimationClip2D" if importer.render2d_enabled => {
            let text = fs::read_to_string(source)?;
            let document: AnimationClip2DDocument = toml::from_str(&text).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "failed to parse '{}': {error}",
                    source.display()
                ))
            })?;
            analysis = analysis.with_resolved_asset_references(
                request,
                document.frames.into_iter().map(|frame| frame.sprite),
            )?;
        }
        #[cfg(feature = "acacia-animation")]
        "AnimationClip3D" if importer.animation_enabled => {
            let text = fs::read_to_string(source)?;
            let document: AnimationClip3DDocument = toml::from_str(&text).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "failed to parse '{}': {error}",
                    source.display()
                ))
            })?;
            if let Some(skeleton) = document.skeleton.filter(|id| *id != AssetId::NIL) {
                analysis =
                    analysis.with_resolved_asset_references(request, [skeleton.to_string()])?;
            }
        }
        #[cfg(feature = "acacia-graph")]
        "Graph" => {
            analysis = analysis.with_external_asset_dependencies(
                crate::acaciadata_graph::analyze_graph_dependencies(
                    request,
                    &importer.graph_compilers,
                )?,
            )?;
        }
        _ => {}
    }
    Ok(analysis)
}
