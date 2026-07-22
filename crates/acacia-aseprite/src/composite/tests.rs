use super::*;
use crate::{
    AsepriteFrame, AsepriteHeader, ColorMode, ColorProfile, Grid, Layer, PixelEncoding, PixelRatio,
    TilemapCell, UserData,
};

#[test]
fn tilemap_uses_the_decoded_tile_id_without_renumbering() {
    let mut document = document(1, 1, true);
    document
        .layers
        .push(layer(0, LayerKind::Tilemap { tileset_id: 7 }, 255));
    document.tilesets.push(Tileset {
        id: 7,
        empty_tile_is_zero: true,
        auto_match_x_flip: false,
        auto_match_y_flip: false,
        auto_match_diagonal_flip: false,
        tile_count: 2,
        tile_width: 1,
        tile_height: 1,
        base_index: 1,
        name: "Tiles".to_string(),
        external: None,
        image: Some(PixelImage {
            width: 1,
            height: 2,
            encoding: PixelEncoding::Document,
            pixels: vec![0, 0, 0, 0, 9, 8, 7, 255],
        }),
        user_data: UserData::default(),
        tile_user_data: vec![UserData::default(); 2],
    });
    document.frames.push(AsepriteFrame {
        duration_ms: 100,
        cels: vec![Cel {
            layer_index: 0,
            x: 0,
            y: 0,
            opacity: 255,
            z_index: 0,
            precise_bounds: None,
            content: CelContent::Tilemap(TilemapCel {
                width: 1,
                height: 1,
                bits_per_tile: 32,
                tile_id_mask: 0x1fff_ffff,
                flip_x_mask: 1 << 31,
                flip_y_mask: 1 << 30,
                diagonal_flip_mask: 1 << 29,
                cells: vec![TilemapCell {
                    tile_id: 1,
                    flip_x: false,
                    flip_y: false,
                    diagonal_flip: false,
                }],
            }),
            user_data: UserData::default(),
        }],
        palette: Vec::new(),
    });

    let frames = composite_document(&document).unwrap();
    assert_eq!(frames[0].rgba, [9, 8, 7, 255]);
}

#[test]
fn diagonal_tile_transform_matches_current_non_square_clipping() {
    let mut document = document(2, 1, true);
    document
        .layers
        .push(layer(0, LayerKind::Tilemap { tileset_id: 7 }, 255));
    document.tilesets.push(Tileset {
        id: 7,
        empty_tile_is_zero: true,
        auto_match_x_flip: false,
        auto_match_y_flip: false,
        auto_match_diagonal_flip: false,
        tile_count: 2,
        tile_width: 2,
        tile_height: 1,
        base_index: 1,
        name: "Tiles".to_string(),
        external: None,
        image: Some(PixelImage {
            width: 2,
            height: 2,
            encoding: PixelEncoding::Document,
            pixels: vec![0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 0, 255, 0, 255, 0, 255],
        }),
        user_data: UserData::default(),
        tile_user_data: vec![UserData::default(); 2],
    });
    document.frames.push(AsepriteFrame {
        duration_ms: 100,
        cels: vec![Cel {
            layer_index: 0,
            x: 0,
            y: 0,
            opacity: 255,
            z_index: 0,
            precise_bounds: None,
            content: CelContent::Tilemap(TilemapCel {
                width: 1,
                height: 1,
                bits_per_tile: 32,
                tile_id_mask: 0x1fff_ffff,
                flip_x_mask: 1 << 31,
                flip_y_mask: 1 << 30,
                diagonal_flip_mask: 1 << 29,
                cells: vec![TilemapCell {
                    tile_id: 1,
                    flip_x: false,
                    flip_y: false,
                    diagonal_flip: true,
                }],
            }),
            user_data: UserData::default(),
        }],
        palette: Vec::new(),
    });

    let frames = composite_document(&document).unwrap();
    assert_eq!(frames[0].rgba, [255, 0, 0, 255, 0, 0, 0, 0]);
}

#[test]
fn groups_are_pass_through_when_separate_compositing_is_disabled() {
    let mut document = document(1, 1, false);
    document.layers.push(layer(0, LayerKind::Group, 0));
    document.layers.push(layer(1, LayerKind::Image, 255));
    document.frames.push(AsepriteFrame {
        duration_ms: 100,
        cels: vec![image_cel(1, 0, [25, 50, 75, 255])],
        palette: Vec::new(),
    });

    let frames = composite_document(&document).unwrap();
    assert_eq!(frames[0].rgba, [25, 50, 75, 255]);
}

#[test]
fn linked_cel_uses_its_own_position_with_the_linked_pixels() {
    let mut document = document(2, 1, true);
    document.layers.push(layer(0, LayerKind::Image, 255));
    document.frames.push(AsepriteFrame {
        duration_ms: 100,
        cels: vec![image_cel(0, 0, [200, 10, 20, 255])],
        palette: Vec::new(),
    });
    document.frames.push(AsepriteFrame {
        duration_ms: 100,
        cels: vec![Cel {
            layer_index: 0,
            x: 1,
            y: 0,
            opacity: 255,
            z_index: 0,
            precise_bounds: None,
            content: CelContent::Linked { frame_index: 0 },
            user_data: UserData::default(),
        }],
        palette: Vec::new(),
    });

    let frames = composite_document(&document).unwrap();
    assert_eq!(frames[1].rgba, [0, 0, 0, 0, 200, 10, 20, 255]);
}

#[test]
fn reference_layers_are_excluded_from_export_composites() {
    for separate_group_compositing in [false, true] {
        let mut document = document(1, 1, separate_group_compositing);
        document.layers.push(layer(0, LayerKind::Image, 255));
        let mut reference = layer(0, LayerKind::Image, 255);
        reference.reference = true;
        document.layers.push(reference);
        document.frames.push(AsepriteFrame {
            duration_ms: 100,
            cels: vec![
                image_cel(0, 0, [0, 0, 255, 255]),
                image_cel(1, 0, [255, 0, 0, 255]),
            ],
            palette: Vec::new(),
        });

        let frames = composite_document(&document).unwrap();
        assert_eq!(frames[0].rgba, [0, 0, 255, 255]);
    }
}

#[test]
fn separate_groups_use_sibling_relative_z_index_order() {
    let mut document = document(1, 1, true);
    document.layers.push(layer(0, LayerKind::Group, 255));
    document.layers.push(layer(1, LayerKind::Image, 255));
    document.layers.push(layer(0, LayerKind::Image, 255));
    let mut sibling = image_cel(2, 0, [0, 0, 255, 255]);
    sibling.z_index = -1;
    document.frames.push(AsepriteFrame {
        duration_ms: 100,
        cels: vec![image_cel(1, 0, [255, 0, 0, 255]), sibling],
        palette: Vec::new(),
    });

    let frames = composite_document(&document).unwrap();
    assert_eq!(frames[0].rgba, [255, 0, 0, 255]);
}

fn document(width: u32, height: u32, separate_group_compositing: bool) -> AsepriteDocument {
    AsepriteDocument {
        header: AsepriteHeader {
            width,
            height,
            color_mode: ColorMode::Rgba,
            transparent_palette_index: 0,
            pixel_ratio: PixelRatio {
                width: 1,
                height: 1,
            },
            grid: Grid {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            },
            color_profile: ColorProfile::None,
            separate_group_compositing,
            layer_uuids: false,
        },
        layers: Vec::new(),
        frames: Vec::new(),
        tags: Vec::new(),
        slices: Vec::new(),
        tilesets: Vec::new(),
        external_files: Vec::new(),
        user_data: UserData::default(),
    }
}

fn layer(child_level: u16, kind: LayerKind, opacity: u8) -> Layer {
    Layer {
        visible: true,
        editable: true,
        movement_locked: false,
        background: false,
        prefer_linked_cels: false,
        collapsed: false,
        reference: false,
        child_level,
        blend_mode: BlendMode::Normal,
        opacity,
        name: "Layer".to_string(),
        kind,
        uuid: None,
        user_data: UserData::default(),
    }
}

fn image_cel(layer_index: u16, x: i16, rgba: [u8; 4]) -> Cel {
    Cel {
        layer_index,
        x,
        y: 0,
        opacity: 255,
        z_index: 0,
        precise_bounds: None,
        content: CelContent::Image(PixelImage {
            width: 1,
            height: 1,
            encoding: PixelEncoding::Document,
            pixels: rgba.to_vec(),
        }),
        user_data: UserData::default(),
    }
}
