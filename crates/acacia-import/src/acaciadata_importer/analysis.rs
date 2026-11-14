use super::*;

mod shape_profile;

pub(super) fn analyze(
    importer: &AcaciaDataImporter,
    request: &ImportAnalyzeRequest,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let _ = importer;
    let text = fs::read_to_string(request.source_path())?;
    let source = AcaciaDataSource::parse(request.source_path(), &text)?;
    let type_name = source.type_name()?;
    #[cfg(feature = "acacia-graph")]
    if type_name == crate::acaciadata_graph::GRAPH_SOURCE_TYPE_NAME {
        return analyze_graph(importer, request, &text);
    }
    let selected = match type_name.as_str() {
        "acacia.terrain.shapeprofile" => {
            "type:acacia.terrain.shapeprofile:references-v1".to_string()
        }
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
            let references = shape_profile::references(
                &source.deserialize()?,
                Path::new(request.source_path()),
            )?;
            analysis = analysis.with_resolved_asset_references(request, references)?;
        }
        MATERIAL_INSTANCE_TYPE_NAME => {
            let references = materials::material_instance_references(
                &source.deserialize()?,
                request.source_path(),
            )?;
            analysis = analysis.with_resolved_asset_references(request, references)?;
        }
        MATERIAL_SHADER_TYPE_NAME => {
            let references = materials::material_shader_references(
                &source.deserialize()?,
                request.source_path(),
            )?;
            analysis = analysis.with_resolved_asset_references(request, references)?;
        }
        TILESET_3D_TYPE_NAME => {
            let references =
                tilesets3d::tileset3d_references(&source.deserialize()?, request.source_path())?;
            analysis = analysis.with_resolved_asset_references(request, references)?;
        }
        #[cfg(feature = "acacia-animation2d")]
        "acacia.animation2d.animationclip2d" if importer.animation2d_enabled => {
            let document: AnimationClip2DDocument = source.deserialize()?;
            analysis = analysis.with_resolved_asset_references(
                request,
                document.frames.into_iter().map(|frame| frame.sprite),
            )?;
        }
        #[cfg(feature = "acacia-animation3d")]
        "acacia.animation3d.animationclip3d" if importer.animation3d_enabled => {
            let document: AnimationClip3DDocument = source.deserialize()?;
            if let Some(skeleton) = document.skeleton.filter(|id| *id != AssetId::NIL) {
                analysis =
                    analysis.with_resolved_asset_references(request, [skeleton.to_string()])?;
            }
        }
        _ => {}
    }
    Ok(analysis)
}

#[cfg(feature = "acacia-graph")]
fn analyze_graph(
    importer: &AcaciaDataImporter,
    request: &ImportAnalyzeRequest,
    text: &str,
) -> Result<ImportAnalysis, AssetRegistryError> {
    use crate::acaciadata_graph::{
        analyze_graph_dependencies, graph_action_variant, parse_graph_source,
    };
    let compilers = &importer.graph_compilers;
    let graph = parse_graph_source(request.source_path(), text)?;
    let variant = graph_action_variant(compilers, request.source_path(), &graph)?;
    let analysis = ImportAnalysis::new(format!(
        "{ACACIADATA_IMPORTER_ALGORITHM}|handler:Graph:{variant}"
    ))?;
    Ok(
        analysis
            .with_asset_dependencies(analyze_graph_dependencies(request, compilers, &graph)?)?,
    )
}
