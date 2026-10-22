use super::*;

mod shape_profile;

pub(super) fn analyze(
    importer: &AcaciaDataImporter,
    request: &ImportAnalyzeRequest,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let _ = importer;
    let source = Path::new(request.source_path());
    let type_name = read_acaciadata_type_header(source)?;
    let selected = match type_name.as_str() {
        "acacia.terrain.shapeprofile" => {
            "type:acacia.terrain.shapeprofile:references-v1".to_string()
        }
        #[cfg(feature = "acacia-graph")]
        "Graph" => format!(
            "handler:Graph:{}",
            crate::acaciadata_graph::graph_action_variant(&importer.graph_compilers, source)?
        ),
        MATERIAL_INSTANCE_TYPE_NAME => {
            format!("type:{MATERIAL_INSTANCE_TYPE_NAME}:{MATERIAL_INSTANCE_ACTION}")
        }
        MATERIAL_SHADER_TYPE_NAME => {
            format!("type:{MATERIAL_SHADER_TYPE_NAME}:{MATERIAL_SHADER_ACTION}")
        }
        TILESET_3D_TYPE_NAME => format!("type:{TILESET_3D_TYPE_NAME}:{TILESET_3D_ACTION}"),
        other => format!("type:{other}"),
    };
    let mut analysis = ImportAnalysis::new(format!("{ACACIADATA_IMPORTER_ALGORITHM}|{selected}"))?;
    match type_name.as_str() {
        "acacia.terrain.shapeprofile" => {
            analysis = analysis
                .with_resolved_asset_references(request, shape_profile::references(source)?)?;
        }
        MATERIAL_INSTANCE_TYPE_NAME => {
            let text = fs::read_to_string(source)?;
            let value = toml::from_str::<acacia_binary::Value>(&text).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "failed to parse '{}': {error}",
                    source.display()
                ))
            })?;
            let references =
                materials::material_instance_references(&value, request.source_path())?;
            analysis = analysis.with_resolved_asset_references(request, references)?;
        }
        MATERIAL_SHADER_TYPE_NAME => {
            let text = fs::read_to_string(source)?;
            let value = toml::from_str::<acacia_binary::Value>(&text).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "failed to parse '{}': {error}",
                    source.display()
                ))
            })?;
            let references = materials::material_shader_references(&value, request.source_path())?;
            analysis = analysis.with_resolved_asset_references(request, references)?;
        }
        TILESET_3D_TYPE_NAME => {
            let text = fs::read_to_string(source)?;
            let value = toml::from_str::<acacia_binary::Value>(&text).map_err(|error| {
                AssetRegistryError::Import(format!(
                    "failed to parse '{}': {error}",
                    source.display()
                ))
            })?;
            let references = tilesets3d::tileset3d_references(&value, request.source_path())?;
            analysis = analysis.with_resolved_asset_references(request, references)?;
        }
        #[cfg(feature = "acacia-animation2d")]
        "acacia.animation2d.animationclip2d" if importer.animation2d_enabled => {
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
        #[cfg(feature = "acacia-animation3d")]
        "acacia.animation3d.animationclip3d" if importer.animation3d_enabled => {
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
            analysis = analysis.with_asset_dependencies(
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
