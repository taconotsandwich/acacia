use std::fs;
use std::path::Path;

use acacia_api_desc::{DescriptorKey, FieldId};
use acacia_asset::{ImportExecuteRequest, ImportOutput};
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_node::file::{
    NodeData, NodeFile, NodeHeader, NodeSettings, TransformData2D, COMPONENT_FIELDS_FIELD,
};
use acacia_node::NodeDimension;
use uuid::Uuid;

use crate::emit::assets::EmittedAssets;
use crate::emit::derived_asset_id;
use crate::{AsepriteDocument, AsepriteError, AsepriteImportSettings, LayerKind};

pub(super) fn emit_primary(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    settings: &AsepriteImportSettings,
    assets: &EmittedAssets,
) -> Result<ImportOutput, AsepriteError> {
    let source_name = Path::new(ctx.source_path())
        .file_stem()
        .and_then(|stem| stem.to_str())
        .ok_or_else(|| {
            AsepriteError::Import(format!(
                "Aseprite source '{}' has no UTF-8 file stem",
                ctx.source_path()
            ))
        })?
        .to_string();
    let root_id = stable_node_id(ctx.asset_id(), "root");
    let mut root_components = Table::new();
    let (sprite_key, sprite_payload) = component_payload(
        "acacia.render2d.SpriteRenderer",
        &[
            (
                "Sprite",
                Value::String(assets.first_frame_sprite.to_string()),
            ),
            ("PivotX", Value::Float(0.5)),
            ("PivotY", Value::Float(0.5)),
            ("ColorR", Value::Float(1.0)),
            ("ColorG", Value::Float(1.0)),
            ("ColorB", Value::Float(1.0)),
            ("ColorA", Value::Float(1.0)),
            ("SortLayer", Value::Integer(0)),
            ("OrderInLayer", Value::Integer(0)),
            ("Visible", Value::Boolean(true)),
            ("FlipX", Value::Boolean(false)),
            ("FlipY", Value::Boolean(false)),
            ("UseAssetPivot", Value::Boolean(true)),
        ],
    )?;
    root_components.insert(sprite_key, sprite_payload);
    let (animator_key, animator_payload) = component_payload(
        "acacia.animation.Animator2D",
        &[
            ("Clip", Value::String(assets.default_animation.to_string())),
            ("Speed", Value::Float(1.0)),
        ],
    )?;
    root_components.insert(animator_key, animator_payload);

    let pixel_scale = f32::from(document.header.pixel_ratio.width)
        / f32::from(document.header.pixel_ratio.height);
    let mut nodes = vec![NodeData {
        id: root_id,
        name: source_name.as_str().into(),
        order: 0,
        parent: None,
        dimension: Some(NodeDimension::D2.as_serialized_key().into()),
        transform_3d: None,
        transform_2d: Some(TransformData2D {
            metadata: Default::default(),
            position: [0.0, 0.0],
            rotation: 0.0,
            scale: [pixel_scale, 1.0],
        }),
        components: root_components,
        scripts: Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }];
    let layer_node_ids = document
        .layers
        .iter()
        .enumerate()
        .map(|(index, layer)| {
            let basis = layer
                .uuid
                .map(|bytes| Uuid::from_bytes(bytes).to_string())
                .unwrap_or_else(|| format!("index/{index:04}"));
            stable_node_id(ctx.asset_id(), &format!("layer/{basis}"))
        })
        .collect::<Vec<_>>();
    let parents = layer_parents(document)?;
    for (index, layer) in document.layers.iter().enumerate() {
        let order = i32::try_from(index).map_err(|_| AsepriteError::Limit {
            message: format!("layer index {index} does not fit the Node order field"),
        })?;
        let (components, transform_2d) = match &layer.kind {
            LayerKind::Tilemap { tileset_id } => {
                native_tilemap_node(ctx, document, settings, assets, index, *tileset_id)?
            }
            LayerKind::Image | LayerKind::Group => (Table::new(), TransformData2D::default()),
        };
        nodes.push(NodeData {
            id: layer_node_ids[index],
            name: if layer.name.is_empty() {
                format!("Layer{index:04}").into()
            } else {
                layer.name.as_str().into()
            },
            order,
            parent: Some(parents[index].map_or(root_id, |parent| layer_node_ids[parent])),
            dimension: Some(NodeDimension::D2.as_serialized_key().into()),
            transform_3d: None,
            transform_2d: Some(transform_2d),
            components,
            scripts: Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        });
    }

    let node_file = NodeFile {
        header: NodeHeader {
            id: stable_node_id(ctx.asset_id(), "file"),
            name: source_name,
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    };
    let node_bytes = acacia_node::binary::write_binary(&node_file)
        .map_err(|error| AsepriteError::Import(format!("Node packing failed: {error}")))?;
    let cache = ctx.output_path(ctx.asset_id());
    let parent = Path::new(&cache)
        .parent()
        .ok_or_else(|| AsepriteError::Import("primary cache path has no parent".to_string()))?;
    let node_path = parent.join(format!("{}.acacia", ctx.asset_id()));
    let node_path_string = node_path.to_string_lossy().to_string();
    write_file(&node_path_string, &node_bytes)?;
    let mut dependencies = vec![assets.first_frame_sprite, assets.default_animation];
    dependencies.extend(assets.tilesets.iter().copied());
    dependencies.extend(assets.tilemap_frames.iter().map(|frame| frame.asset_id));
    dependencies.extend(assets.tilemap_animations.iter().copied());
    dependencies.sort_unstable_by_key(|id| id.to_string());
    dependencies.dedup();
    let primary = ImportOutput {
        asset_id: ctx.asset_id(),
        subasset: None,
        type_name: <acacia_node::NodeAsset as acacia_core::Asset>::TYPE_NAME.to_string(),
        output_path: node_path_string,
        dependencies,
    };
    Ok(primary)
}

fn native_tilemap_node(
    ctx: &ImportExecuteRequest,
    document: &AsepriteDocument,
    settings: &AsepriteImportSettings,
    assets: &EmittedAssets,
    layer_index: usize,
    source_tileset_id: u32,
) -> Result<(Table, TransformData2D), AsepriteError> {
    let (source_tileset, tileset_asset) = document
        .tilesets
        .iter()
        .zip(&assets.tilesets)
        .find(|(tileset, _)| tileset.id == source_tileset_id)
        .ok_or_else(|| {
            AsepriteError::Import(format!(
                "tilemap layer {layer_index} has no emitted tileset for source id {source_tileset_id}"
            ))
        })?;
    let tile_data = assets
        .tilemap_frames
        .iter()
        .find(|frame| frame.layer == layer_index && frame.frame == 0)
        .ok_or_else(|| {
            AsepriteError::Import(format!(
                "tilemap layer {layer_index} has no emitted frame-0 TileData"
            ))
        })?;
    match crate::composite::resolved_tilemap(document, 0, layer_index)? {
        Some(resolved)
            if tile_data.width == resolved.width && tile_data.height == resolved.height => {}
        Some(_) => {
            return Err(AsepriteError::Import(format!(
                "tilemap layer {layer_index} frame-0 dimensions do not match emitted TileData"
            )));
        }
        None if tile_data.width == 0 && tile_data.height == 0 => {}
        None => {
            return Err(AsepriteError::Import(format!(
                "tilemap layer {layer_index} has nonempty frame-0 TileData without a cel"
            )));
        }
    }

    let animation = derived_asset_id(
        ctx,
        &format!("tilemap/{layer_index:04}/animation/default.acaciadata"),
    )?;
    if !assets.tilemap_animations.contains(&animation) {
        return Err(AsepriteError::Import(format!(
            "tilemap layer {layer_index} has no emitted default animation"
        )));
    }
    let sort_order = i16::try_from(layer_index).map_err(|_| AsepriteError::Limit {
        message: format!("tilemap layer index {layer_index} does not fit SortOrder"),
    })?;
    let position =
        native_tilemap_position(document, settings, source_tileset.tile_height, layer_index)?;

    let mut components = Table::new();
    let (tilemap_key, tilemap_payload) = component_payload(
        "acacia.render2d.Tilemap2D",
        &[
            ("Tileset", Value::String(tileset_asset.to_string())),
            ("TileData", Value::String(tile_data.asset_id.to_string())),
            ("SizeX", Value::Integer(i64::from(tile_data.width))),
            ("SizeY", Value::Integer(i64::from(tile_data.height))),
            ("SortLayer", Value::Integer(0)),
            ("SortOrder", Value::Integer(i64::from(sort_order))),
            ("Projection", Value::String("Orthogonal".to_string())),
        ],
    )?;
    components.insert(tilemap_key, tilemap_payload);
    let (animator_key, animator_payload) = component_payload(
        "acacia.render2d.TilemapAnimator",
        &[
            ("Clip", Value::String(animation.to_string())),
            ("Speed", Value::Float(1.0)),
            ("Autoplay", Value::Boolean(false)),
        ],
    )?;
    components.insert(animator_key, animator_payload);
    let (disabled_key, disabled_payload) = component_payload("acacia.core.Disabled", &[])?;
    components.insert(disabled_key, disabled_payload);

    Ok((
        components,
        TransformData2D {
            metadata: Default::default(),
            position,
            rotation: 0.0,
            scale: [1.0, 1.0],
        },
    ))
}

fn native_tilemap_position(
    document: &AsepriteDocument,
    settings: &AsepriteImportSettings,
    tile_height: u16,
    layer_index: usize,
) -> Result<[f32; 2], AsepriteError> {
    let first_cel = document
        .frames
        .iter()
        .enumerate()
        .find_map(|(frame_index, frame)| {
            frame
                .cels
                .iter()
                .find(|cel| usize::from(cel.layer_index) == layer_index)
                .map(|cel| (frame_index, cel))
        });
    let Some((frame_index, cel)) = first_cel else {
        return Ok([0.0, 0.0]);
    };
    let resolved = crate::composite::resolved_tilemap(document, frame_index, layer_index)?
        .ok_or_else(|| {
            AsepriteError::Import(format!(
                "tilemap layer {layer_index} first authored cel does not resolve to tile data"
            ))
        })?;
    let tile_height_pixels = resolved.height as f32 * f32::from(tile_height);
    let position = [
        (f32::from(cel.x) - document.header.width as f32 * 0.5) / settings.pixels_per_unit,
        (document.header.height as f32 * 0.5 - (f32::from(cel.y) + tile_height_pixels))
            / settings.pixels_per_unit,
    ];
    if !position[0].is_finite() || !position[1].is_finite() {
        return Err(AsepriteError::Import(format!(
            "tilemap layer {layer_index} cel position cannot be represented"
        )));
    }
    Ok(position)
}

fn component_payload(
    component_key: &str,
    fields: &[(&str, Value)],
) -> Result<(String, Value), AsepriteError> {
    let key = DescriptorKey::new(component_key)
        .map_err(|error| AsepriteError::Import(format!("invalid component key: {error}")))?;
    let mut encoded_fields = Table::new();
    for (field, value) in fields {
        encoded_fields.insert(
            FieldId::from_component_field(&key, field).to_string(),
            value.clone(),
        );
    }
    let mut payload = Table::new();
    payload.insert(
        COMPONENT_FIELDS_FIELD.to_string(),
        Value::Table(encoded_fields),
    );
    Ok((key.descriptor_id().to_string(), Value::Table(payload)))
}

fn layer_parents(document: &AsepriteDocument) -> Result<Vec<Option<usize>>, AsepriteError> {
    let mut parents = vec![None; document.layers.len()];
    let mut groups = Vec::<usize>::new();
    for (index, layer) in document.layers.iter().enumerate() {
        let level = usize::from(layer.child_level);
        groups.truncate(level);
        parents[index] = level
            .checked_sub(1)
            .and_then(|parent| groups.get(parent))
            .copied();
        if matches!(layer.kind, LayerKind::Group) {
            if groups.len() != level {
                return Err(AsepriteError::Import(format!(
                    "group layer {index} has invalid child level {level}"
                )));
            }
            groups.push(index);
        }
    }
    Ok(parents)
}

fn stable_node_id(asset_id: AssetId, fragment: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("acacia://aseprite/{asset_id}#{fragment}").as_bytes(),
    )
}

fn write_file(path: &str, bytes: &[u8]) -> Result<(), AsepriteError> {
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent).map_err(|source| AsepriteError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, bytes).map_err(|source| AsepriteError::Io {
        path: Path::new(path).to_path_buf(),
        source,
    })
}
