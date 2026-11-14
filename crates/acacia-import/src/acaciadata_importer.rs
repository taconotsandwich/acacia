//! Typed `.acaciadata` importer.
//!
//! Authored TOML is read only during import. Every generic typed asset is baked
//! into the runtime binary-value format, while specialized types may use a
//! narrower baked representation.

use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata,
};
use acacia_core::AssetId;
#[cfg(feature = "acacia-graph")]
use acacia_graph::GraphCompilerRegistry;
#[cfg(any(
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "acacia-tilemap3d"
))]
use typed::write_single_output;

#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
use animation_clips::*;
use source::AcaciaDataSource;
use typed::{bake_typed_acaciadata, unsupported_typed_acaciadata};

const ACACIADATA_IMPORTER_ALGORITHM: &str = "binary-value-typed-payload-canonical-output-material-binding-visibility-tiledata3d-source-lighting";
const MATERIAL_INSTANCE_TYPE_NAME: &str = "acacia.material.materialinstance";
const MATERIAL_INSTANCE_ACTION: &str = "resolved-shader-and-texture-references";
const MATERIAL_SHADER_TYPE_NAME: &str = "acacia.material.materialshader";
const MATERIAL_SHADER_ACTION: &str = "resolved-shader-reference";
const TILE_DATA_3D_TYPE_NAME: &str = "acacia.tilemap.tiledata3d";
const TILESET_3D_TYPE_NAME: &str = "acacia.tilemap.tileset3d";
const TILESET_3D_ACTION: &str = "resolved-mesh-material-and-preview-references";

pub struct AcaciaDataImporter {
    animation2d_enabled: bool,
    animation3d_enabled: bool,
    tilemap3d_enabled: bool,
    rendering3d_enabled: bool,
    /// Domain compilers used to bake authored `type = "Graph"` sources. `Graph`
    /// stays reserved even when this registry is empty: an unmatched domain
    /// fails with an explicit error rather than copying the topology through.
    #[cfg(feature = "acacia-graph")]
    graph_compilers: GraphCompilerRegistry,
}

impl AcaciaDataImporter {
    pub fn for_packages(
        animation2d_enabled: bool,
        animation3d_enabled: bool,
        tilemap3d_enabled: bool,
        rendering3d_enabled: bool,
    ) -> Self {
        Self {
            animation2d_enabled,
            animation3d_enabled,
            tilemap3d_enabled,
            rendering3d_enabled,
            #[cfg(feature = "acacia-graph")]
            graph_compilers: GraphCompilerRegistry::new(),
        }
    }

    /// Attach the domain compilers that bake authored `Graph` sources. The
    /// `.acaciadata` envelope always reserves `Graph`; supplying compilers here
    /// selects which domains can actually be compiled to runtime assets.
    #[cfg(feature = "acacia-graph")]
    pub fn with_graph_compilers(mut self, compilers: GraphCompilerRegistry) -> Self {
        self.graph_compilers = compilers;
        self
    }

    fn import_graph(
        &self,
        ctx: &ImportExecuteRequest,
        text: &str,
    ) -> Result<ImportResult, AssetRegistryError> {
        #[cfg(feature = "acacia-graph")]
        {
            crate::acaciadata_graph::import_graph(ctx, &self.graph_compilers, text)
        }
        #[cfg(not(feature = "acacia-graph"))]
        {
            let _ = text;
            unsupported_typed_acaciadata(ctx, "Graph", "acacia-graph")
        }
    }

    fn import_animation_clip_2d(
        &self,
        ctx: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !self.animation2d_enabled {
            return unsupported_typed_acaciadata(
                ctx,
                "acacia.animation2d.animationclip2d",
                "acacia-animation2d",
            );
        }
        #[cfg(feature = "acacia-animation2d")]
        {
            import_animation_clip_2d(ctx, source)
        }
        #[cfg(not(feature = "acacia-animation2d"))]
        {
            let _ = source;
            unsupported_typed_acaciadata(
                ctx,
                "acacia.animation2d.animationclip2d",
                "acacia-animation2d",
            )
        }
    }

    fn import_animation_clip_3d(
        &self,
        ctx: &ImportExecuteRequest,
        source: AcaciaDataSource<'_>,
    ) -> Result<ImportResult, AssetRegistryError> {
        if !self.animation3d_enabled {
            return unsupported_typed_acaciadata(
                ctx,
                "acacia.animation3d.animationclip3d",
                "acacia-animation3d",
            );
        }
        #[cfg(feature = "acacia-animation3d")]
        {
            import_animation_clip_3d(ctx, source)
        }
        #[cfg(not(feature = "acacia-animation3d"))]
        {
            let _ = source;
            unsupported_typed_acaciadata(
                ctx,
                "acacia.animation3d.animationclip3d",
                "acacia-animation3d",
            )
        }
    }
}

impl Default for AcaciaDataImporter {
    fn default() -> Self {
        Self::for_packages(
            cfg!(feature = "acacia-animation2d"),
            cfg!(feature = "acacia-animation3d"),
            cfg!(feature = "acacia-tilemap3d"),
            cfg!(feature = "acacia-rendering3d"),
        )
    }
}

impl Importer for AcaciaDataImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "acaciadata",
            ACACIADATA_IMPORTER_ALGORITHM,
            "acacia-core",
            ["acaciadata"],
            ImportStage::Aggregate,
        )
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        analysis::analyze(self, request)
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let text = fs::read_to_string(ctx.source_path())?;
        let source = AcaciaDataSource::parse(ctx.source_path(), &text)?;
        match source.type_name()?.as_str() {
            "acacia.animation2d.animationclip2d" => self.import_animation_clip_2d(ctx, source),
            "acacia.animation3d.animationclip3d" => self.import_animation_clip_3d(ctx, source),
            MATERIAL_INSTANCE_TYPE_NAME => materials::import_material_instance(ctx, source),
            MATERIAL_SHADER_TYPE_NAME => materials::import_material_shader(ctx, source),
            TILESET_3D_TYPE_NAME => tilesets3d::import_tileset3d(ctx, source),
            TILE_DATA_3D_TYPE_NAME => tiledata3d::import(self, ctx, &text),
            name @ ("acacia.light3d.reflectionprobedata"
            | "acacia.light3d.probevolumedata"
            | "acacia.light3d.lightmapdata") => {
                if !self.rendering3d_enabled {
                    return unsupported_typed_acaciadata(ctx, name, "acacia-rendering3d");
                }
                #[cfg(feature = "acacia-rendering3d")]
                {
                    lighting::import(ctx, name, &text)
                }
                #[cfg(not(feature = "acacia-rendering3d"))]
                {
                    unsupported_typed_acaciadata(ctx, name, "acacia-rendering3d")
                }
            }
            "Graph" => self.import_graph(ctx, &text),
            type_name => bake_typed_acaciadata(ctx, type_name.to_string(), source),
        }
    }
}

#[cfg(test)]
#[path = "tests/acaciadata_importer/mod.rs"]
mod tests;

mod analysis;
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
mod animation_clips;
#[cfg(any(feature = "acacia-animation2d", feature = "acacia-animation3d"))]
mod authored_enum;
#[cfg(feature = "acacia-rendering3d")]
mod lighting;
mod materials;
mod source;
mod tiledata3d;
mod tilesets3d;
mod typed;
