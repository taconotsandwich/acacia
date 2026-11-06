use super::*;
use crate::{
    AsepriteDocument, AsepriteFrame, AsepriteHeader, BlendMode, Cel, CelContent, ColorMode,
    ColorProfile, Grid, Layer, LayerKind, PixelRatio, TilemapCel, TilemapCell, UserData,
};

#[test]
fn tilemap_rows_become_bottom_up_and_square_flags_remain_native() {
    let tileset = tileset(2, 2, 3);
    let plan = NativeTilesetPlan::default();
    let tilemap = tilemap(
        2,
        2,
        vec![
            cell(1, true, false, false),
            cell(0, true, true, true),
            cell(2, false, true, false),
            cell(1, false, false, true),
        ],
    );

    let cells = canonical_tilemap_cells(&tilemap, &tileset, &plan, 0, 0).unwrap();

    assert_eq!(cells[0].tile_id(), Some(2));
    assert!(!cells[0].flip_horizontal());
    assert!(cells[0].flip_vertical());
    assert!(!cells[0].flip_diagonal());
    assert_eq!(cells[1].tile_id(), Some(1));
    assert!(cells[1].flip_diagonal());
    assert_eq!(cells[2].tile_id(), Some(1));
    assert!(cells[2].flip_horizontal());
    assert!(cells[3].is_empty());
}

#[test]
fn every_non_square_diagonal_flip_combination_bakes_with_clipping() {
    let source = colored_tile(&[1, 2, 3, 4, 5, 6]);

    assert_eq!(
        visible_values(&bake_diagonal_tile(&source, 2, 3, false, false)),
        [1, 3, 2, 4, 0, 0]
    );
    assert_eq!(
        visible_values(&bake_diagonal_tile(&source, 2, 3, true, false)),
        [3, 1, 4, 2, 0, 0]
    );
    assert_eq!(
        visible_values(&bake_diagonal_tile(&source, 2, 3, false, true)),
        [0, 0, 2, 4, 1, 3]
    );
    assert_eq!(
        visible_values(&bake_diagonal_tile(&source, 2, 3, true, true)),
        [0, 0, 4, 2, 3, 1]
    );
}

#[test]
fn baked_variant_ids_are_sorted_stable_and_clear_runtime_flags() {
    let tileset = tileset(2, 3, 4);
    let source_cells = vec![
        cell(2, true, true, true),
        cell(1, true, false, true),
        cell(2, false, true, true),
        cell(1, true, false, true),
    ];
    let document = document(tileset.clone(), tilemap(4, 1, source_cells.clone()));

    let first = plan_native_tilesets(&document).unwrap();
    let second = plan_native_tilesets(&document).unwrap();
    assert_eq!(first[0].diagonal_variants, second[0].diagonal_variants);
    assert_eq!(
        first[0].diagonal_variants,
        [
            BakedDiagonalVariant {
                source_tile: 1,
                flip_x: true,
                flip_y: false,
            },
            BakedDiagonalVariant {
                source_tile: 2,
                flip_x: false,
                flip_y: true,
            },
            BakedDiagonalVariant {
                source_tile: 2,
                flip_x: true,
                flip_y: true,
            },
        ]
    );

    let encoded =
        canonical_tilemap_cells(&tilemap(4, 1, source_cells), &tileset, &first[0], 0, 0).unwrap();
    assert_eq!(
        encoded
            .iter()
            .map(|cell| cell.tile_id().unwrap())
            .collect::<Vec<_>>(),
        [6, 4, 5, 4]
    );
    assert!(
        encoded.iter().all(|cell| {
            !cell.flip_horizontal() && !cell.flip_vertical() && !cell.flip_diagonal()
        })
    );
}

#[test]
fn baked_variants_fail_when_the_profile_texture_cannot_hold_exact_tiles() {
    let tileset = tileset(2, 3, 2);
    let plan = NativeTilesetPlan {
        diagonal_variants: vec![BakedDiagonalVariant {
            source_tile: 1,
            flip_x: false,
            flip_y: false,
        }],
    };
    let source = vec![0; 2 * 3 * 2 * 4];

    let error = match build_native_tileset_sheet(&source, &tileset, &plan, 4) {
        Ok(_) => panic!("profile limit must reject the expanded native sheet"),
        Err(error) => error,
    };

    assert!(error.to_string().contains("needs 3 native tiles"));
    assert!(error.to_string().contains("texture limit holds 2"));
}

fn visible_values(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| if pixel[3] == 0 { 0 } else { pixel[0] })
        .collect()
}

fn colored_tile(values: &[u8]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| [*value, 0, 0, 255])
        .collect()
}

fn cell(tile_id: u32, flip_x: bool, flip_y: bool, diagonal_flip: bool) -> TilemapCell {
    TilemapCell {
        tile_id,
        flip_x,
        flip_y,
        diagonal_flip,
    }
}

fn tilemap(width: u32, height: u32, cells: Vec<TilemapCell>) -> TilemapCel {
    TilemapCel {
        width,
        height,
        bits_per_tile: 32,
        tile_id_mask: 0x1fff_ffff,
        flip_x_mask: 1 << 31,
        flip_y_mask: 1 << 30,
        diagonal_flip_mask: 1 << 29,
        cells,
    }
}

fn tileset(width: u16, height: u16, tile_count: u32) -> Tileset {
    Tileset {
        id: 7,
        empty_tile_is_zero: true,
        auto_match_x_flip: false,
        auto_match_y_flip: false,
        auto_match_diagonal_flip: false,
        tile_count,
        tile_width: width,
        tile_height: height,
        base_index: 1,
        name: "Tiles".to_string(),
        external: None,
        image: None,
        user_data: UserData::default(),
        tile_user_data: vec![UserData::default(); tile_count as usize],
    }
}

fn document(tileset: Tileset, tilemap: TilemapCel) -> AsepriteDocument {
    AsepriteDocument {
        header: AsepriteHeader {
            width: tilemap.width * u32::from(tileset.tile_width),
            height: tilemap.height * u32::from(tileset.tile_height),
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
            separate_group_compositing: true,
            layer_uuids: false,
        },
        layers: vec![Layer {
            visible: true,
            editable: true,
            movement_locked: false,
            background: false,
            prefer_linked_cels: false,
            collapsed: false,
            reference: false,
            child_level: 0,
            blend_mode: BlendMode::Normal,
            opacity: 255,
            name: "Tiles".to_string(),
            kind: LayerKind::Tilemap { tileset_id: 7 },
            uuid: None,
            user_data: UserData::default(),
        }],
        frames: vec![AsepriteFrame {
            duration_ms: 100,
            cels: vec![Cel {
                layer_index: 0,
                x: 0,
                y: 0,
                opacity: 255,
                z_index: 0,
                precise_bounds: None,
                content: CelContent::Tilemap(tilemap),
                user_data: UserData::default(),
            }],
            palette: Vec::new(),
        }],
        tags: Vec::new(),
        slices: Vec::new(),
        tilesets: vec![tileset],
        external_files: Vec::new(),
        user_data: UserData::default(),
    }
}
