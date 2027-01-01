use acacia_core::engine::{TextureRefParts, TextureRefWireError, asset_id_as_bytes, texture_ref_from_parts};
use acacia_core::{AssetId, Color, NodePose3D, TextureRef};
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::{
    GizmoCap, GizmoCodecError, GizmoCommandDecoder, GizmoCommandEncoder, GizmoConfigStore, GizmoDepthMode, GizmoGroup,
    GizmoLineStyle, GizmoMarkerShape, GizmoOpcode, GizmoPrimitiveBatch, GizmoStyle, Gizmos2D, Gizmos3D,
    unpack_depth_mode_tag, unpack_line_style,
};

#[test]
fn binary_stream_roundtrip_3d_and_2d() {
    let icon = texture_ref_from_parts(TextureRefParts::Texture(AssetId::from_stable_name("test://gizmo/icon")));
    let mut enc3 = GizmoCommandEncoder::new(false);
    enc3.push_style(
        GizmoStyle::default()
            .with_color(Color::WHITE)
            .with_line_width(3.0)
            .with_depth_mode(GizmoDepthMode::Overlay)
            .with_line_style(GizmoLineStyle::Dashed)
            .with_cap(GizmoCap::Arrow)
            .with_group(GizmoGroup::NAVIGATION),
    );
    enc3.push_matrix(Mat4::from_translation(Vec3::new(0.0, 2.0, 0.0)));
    enc3.line_3d(Vec3::ZERO, Vec3::X, Color::RED);
    enc3.box_3d(NodePose3D::IDENTITY, Vec3::ONE, false, Color::GREEN);
    enc3.sphere_3d(Vec3::ZERO, 1.0, true, Color::BLUE);
    enc3.icon(Vec3::ZERO, icon, 20.0, Color::WHITE);
    enc3.label(Vec3::Y, "nav_node", 14.0, Color::WHITE);
    enc3.pop_matrix();
    enc3.pop_style();

    let mut g3 = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(enc3.as_bytes(), &mut g3).expect("valid 3d stream");
    let mut batch3 = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut batch3);
    assert!(batch3.segments.len() >= 13);
    assert!(!batch3.triangles.is_empty());
    assert_eq!(batch3.icons.len(), 1);
    assert_eq!(batch3.icons[0].texture, icon);
    assert_eq!(batch3.labels.len(), 1);
    assert_eq!(batch3.labels[0].text, "nav_node");
    assert_eq!(batch3.labels[0].font_size_px, 14.0);
    assert_eq!(unpack_depth_mode_tag(batch3.segments[0].style_flags), 2);
    assert_eq!(
        unpack_line_style(batch3.segments[0].style_flags),
        GizmoLineStyle::Dashed
    );

    let mut enc2 = GizmoCommandEncoder::new(true);
    enc2.line_2d(Vec2::ZERO, Vec2::ONE, Color::RED);
    enc2.circle_2d(Vec2::ZERO, 2.0, false, Color::GREEN);
    enc2.rect_2d(Vec2::ZERO, Vec2::splat(4.0), 0.25, true, Color::BLUE);
    enc2.polyline_2d(&[Vec2::ZERO, Vec2::X, Vec2::Y], true, Color::YELLOW);

    let mut g2 = Gizmos2D::new();
    GizmoCommandDecoder::decode_2d(enc2.as_bytes(), &mut g2).expect("valid 2d stream");
    assert!(g2.recorder.total_segments() >= 5);
    assert_eq!(g2.recorder.total_triangles(), 2);

    let mut enc2_tri = GizmoCommandEncoder::new(true);
    enc2_tri.triangle_2d(Vec2::ZERO, Vec2::X, Vec2::Y, Color::RED);
    let mut g2_tri = Gizmos2D::new();
    GizmoCommandDecoder::decode_2d(enc2_tri.as_bytes(), &mut g2_tri).expect("valid 2d triangle stream");
    assert_eq!(g2_tri.recorder.total_triangles(), 1);

    let mut enc3_tri = GizmoCommandEncoder::new(false);
    enc3_tri.triangle_3d(Vec3::ZERO, Vec3::X, Vec3::Y, Color::GREEN);
    let mut g3_tri = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(enc3_tri.as_bytes(), &mut g3_tri).expect("valid 3d triangle stream");
    assert_eq!(g3_tri.recorder.total_triangles(), 1);
}

#[test]
fn decoder_rejects_malformed_and_unbalanced_streams() {
    let mut g3 = Gizmos3D::new();
    assert_eq!(
        GizmoCommandDecoder::decode_3d(&[1, 2, 3], &mut g3),
        Err(GizmoCodecError::TruncatedHeader)
    );

    let mut enc2 = GizmoCommandEncoder::new(true);
    enc2.line_2d(Vec2::ZERO, Vec2::X, Color::WHITE);
    assert!(matches!(
        GizmoCommandDecoder::decode_3d(enc2.as_bytes(), &mut g3),
        Err(GizmoCodecError::DimensionMismatch {
            expected_2d: false,
            actual_2d: true
        })
    ));

    let mut enc_nan = GizmoCommandEncoder::new(false);
    enc_nan.line_3d(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::X, Color::WHITE);
    assert_eq!(
        GizmoCommandDecoder::decode_3d(enc_nan.as_bytes(), &mut g3),
        Err(GizmoCodecError::NonFiniteFloat)
    );

    let mut enc_unbalanced = GizmoCommandEncoder::new(false);
    enc_unbalanced.push_style(GizmoStyle::default());
    assert_eq!(
        GizmoCommandDecoder::decode_3d(enc_unbalanced.as_bytes(), &mut g3),
        Err(GizmoCodecError::UnbalancedStack {
            style_depth: 1,
            matrix_depth: 0
        })
    );

    let mut enc_under = GizmoCommandEncoder::new(false);
    enc_under.pop_style();
    assert_eq!(
        GizmoCommandDecoder::decode_3d(enc_under.as_bytes(), &mut g3),
        Err(GizmoCodecError::StackUnderflow)
    );
    let _ = Quat::IDENTITY;
}

#[test]
fn decoder_composes_nested_matrices_and_preserves_label_font_size() {
    let mut enc = GizmoCommandEncoder::new(false);
    enc.push_matrix(Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)));
    enc.push_matrix(Mat4::from_translation(Vec3::new(0.0, 5.0, 0.0)));
    enc.line_3d(Vec3::ZERO, Vec3::Z, Color::WHITE);
    enc.label(Vec3::ZERO, "sized", 22.0, Color::WHITE);
    enc.pop_matrix();
    enc.pop_matrix();

    let mut g3 = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(enc.as_bytes(), &mut g3).expect("nested matrices decode");
    let mut batch = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut batch);
    assert_eq!(batch.segments.len(), 1);
    assert_eq!(&batch.segments[0].a[..3], &[10.0, 5.0, 0.0]);
    assert_eq!(&batch.segments[0].b[..3], &[10.0, 5.0, 1.0]);
    assert_eq!(batch.labels.len(), 1);
    assert_eq!(batch.labels[0].position, Vec3::new(10.0, 5.0, 0.0));
    assert_eq!(batch.labels[0].font_size_px, 22.0);
}

#[test]
fn decoder_accepts_marker_3d_opcode() {
    let mut bytes = GizmoCommandEncoder::new(false).as_bytes().to_vec();
    bytes.push(0x42);
    for v in [1.0_f32, 2.0, 3.0, 10.0] {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    bytes.push(GizmoMarkerShape::Diamond as u8);
    for c in [1.0_f32, 0.0, 0.0, 1.0] {
        bytes.extend_from_slice(&c.to_le_bytes());
    }
    let mut g3 = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(&bytes, &mut g3).expect("marker3d decodes");
    assert_eq!(g3.recorder.total_markers(), 1);
}

fn push_f32s(bytes: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

#[test]
fn decoder_accepts_bezier_3d_opcode() {
    let mut bytes = GizmoCommandEncoder::new(false).into_bytes();
    bytes.push(GizmoOpcode::Bezier3D as u8);
    push_f32s(
        &mut bytes,
        &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 10.0, 0.0, 0.0],
    );
    bytes.extend_from_slice(&4_u32.to_le_bytes());
    push_f32s(&mut bytes, &[1.0, 1.0, 1.0, 1.0]);

    let mut g3 = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(&bytes, &mut g3).expect("bezier3d decodes");
    let mut batch = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut batch);
    assert_eq!(batch.segments.len(), 4);
    assert_eq!(&batch.segments[0].a[..3], &[0.0, 0.0, 0.0]);
    assert_eq!(&batch.segments[3].b[..3], &[10.0, 0.0, 0.0]);
}

#[test]
fn decoder_draws_frustum_3d_edges_between_the_wire_plane_corners() {
    let mut bytes = GizmoCommandEncoder::new(false).into_bytes();
    bytes.push(GizmoOpcode::Frustum3D as u8);
    // Six planes as normal then d, with normal.dot(p) + d = 0 on each: the box from (-1, -1, -1) to (1, 1, 2).
    push_f32s(
        &mut bytes,
        &[
            1.0, 0.0, 0.0, 1.0, -1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0,
            0.0, -1.0, 2.0,
        ],
    );
    push_f32s(&mut bytes, &[1.0, 1.0, 1.0, 1.0]);

    let mut g3 = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(&bytes, &mut g3).expect("frustum3d decodes");
    let mut batch = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut batch);
    assert_eq!(batch.segments.len(), 12);
    assert_eq!(&batch.segments[0].a[..3], &[-1.0, -1.0, -1.0]);
    assert_eq!(&batch.segments[0].b[..3], &[1.0, -1.0, -1.0]);
    assert_eq!(&batch.segments[1].b[..3], &[1.0, 1.0, -1.0]);
    assert_eq!(&batch.segments[8].b[..3], &[-1.0, -1.0, 2.0]);
}

#[test]
fn decoder_accepts_grid_2d_opcode() {
    let mut bytes = GizmoCommandEncoder::new(true).into_bytes();
    bytes.push(GizmoOpcode::Grid2D as u8);
    push_f32s(&mut bytes, &[10.0, 20.0, 2.0, 3.0]);
    bytes.extend_from_slice(&2_u32.to_le_bytes());
    bytes.extend_from_slice(&3_u32.to_le_bytes());
    push_f32s(&mut bytes, &[1.0, 1.0, 1.0, 1.0]);

    let mut g2 = Gizmos2D::new();
    GizmoCommandDecoder::decode_2d(&bytes, &mut g2).expect("grid2d decodes");
    let mut batch = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut batch);
    assert_eq!(batch.segments.len(), 7);
    for seg in &batch.segments {
        assert!((8.0..=12.0).contains(&seg.a[0]) && (8.0..=12.0).contains(&seg.b[0]));
        assert!((15.5..=24.5).contains(&seg.a[1]) && (15.5..=24.5).contains(&seg.b[1]));
    }
}

#[test]
fn icon_payload_is_the_texture_wire_kind_handle_and_id() {
    let id = AssetId::from_stable_name("test://gizmo/icon-layout");
    let mut enc = GizmoCommandEncoder::new(false);
    enc.icon(
        Vec3::new(1.0, 2.0, 3.0),
        texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(0x0000_0007_0000_0002)),
        24.0,
        Color::RED,
    );
    enc.icon(
        Vec3::ZERO,
        texture_ref_from_parts(TextureRefParts::RenderTexture(id)),
        8.0,
        Color::WHITE,
    );

    let mut expected = GizmoCommandEncoder::new(false).into_bytes();
    expected.push(GizmoOpcode::Icon as u8);
    push_f32s(&mut expected, &[1.0, 2.0, 3.0]);
    expected.push(4);
    expected.extend_from_slice(&0x0000_0007_0000_0002_u64.to_le_bytes());
    expected.extend_from_slice(&[0; 16]);
    push_f32s(&mut expected, &[24.0, 1.0, 0.0, 0.0, 1.0]);
    expected.push(GizmoOpcode::Icon as u8);
    push_f32s(&mut expected, &[0.0, 0.0, 0.0]);
    expected.push(2);
    expected.extend_from_slice(&0_u64.to_le_bytes());
    expected.extend_from_slice(asset_id_as_bytes(&id));
    push_f32s(&mut expected, &[8.0, 1.0, 1.0, 1.0, 1.0]);
    assert_eq!(enc.as_bytes(), expected.as_slice());
}

#[test]
fn every_icon_texture_kind_decodes_in_both_dimensions_and_nil_records_nothing() {
    let id = AssetId::from_stable_name("test://gizmo/icon-kinds");
    let textures = [
        texture_ref_from_parts(TextureRefParts::Texture(id)),
        texture_ref_from_parts(TextureRefParts::RenderTexture(id)),
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(0x0000_0001_0000_0004)),
        texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(0x0000_0002_0000_0009)),
    ];
    let mut enc3 = GizmoCommandEncoder::new(false);
    let mut enc2 = GizmoCommandEncoder::new(true);
    for texture in textures.into_iter().chain([TextureRef::nil()]) {
        enc3.icon(Vec3::Y, texture, 16.0, Color::WHITE);
        enc2.icon(Vec3::X, texture, 16.0, Color::WHITE);
    }

    let mut g3 = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(enc3.as_bytes(), &mut g3).expect("3d icons decode");
    let mut batch3 = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut batch3);
    let mut g2 = Gizmos2D::new();
    GizmoCommandDecoder::decode_2d(enc2.as_bytes(), &mut g2).expect("2d icons decode");
    let mut batch2 = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut batch2);
    for batch in [&batch3, &batch2] {
        let decoded: Vec<TextureRef> = batch.icons.iter().map(|icon| icon.texture).collect();
        assert_eq!(decoded, textures);
    }
    assert_eq!(batch2.icons[0].position, Vec3::X);
}

fn icon_stream(kind: u8, handle: u64, asset_id: [u8; 16]) -> Vec<u8> {
    let mut bytes = GizmoCommandEncoder::new(false).into_bytes();
    bytes.push(GizmoOpcode::Icon as u8);
    push_f32s(&mut bytes, &[0.0, 0.0, 0.0]);
    bytes.push(kind);
    bytes.extend_from_slice(&handle.to_le_bytes());
    bytes.extend_from_slice(&asset_id);
    push_f32s(&mut bytes, &[16.0, 1.0, 1.0, 1.0, 1.0]);
    bytes
}

#[test]
fn decoder_refuses_icon_textures_no_writer_makes() {
    let id = *asset_id_as_bytes(&AssetId::from_stable_name("test://gizmo/icon-refused"));
    let refused = [
        (icon_stream(5, 0, [0; 16]), TextureRefWireError::UnknownKind(5)),
        (icon_stream(0, 3, [0; 16]), TextureRefWireError::EmptyWithPayload),
        (icon_stream(1, 3, id), TextureRefWireError::AssetWithHandle),
        (icon_stream(2, 0, [0; 16]), TextureRefWireError::AssetWithoutId),
        (icon_stream(3, 0, [0; 16]), TextureRefWireError::MissingHandle),
        (icon_stream(4, 1 << 32, id), TextureRefWireError::HandleWithAssetId),
    ];
    for (bytes, error) in refused {
        let mut g3 = Gizmos3D::new();
        assert_eq!(
            GizmoCommandDecoder::decode_3d(&bytes, &mut g3),
            Err(GizmoCodecError::InvalidTexture(error))
        );
    }

    let whole = icon_stream(3, 1 << 32, [0; 16]);
    let mut g3 = Gizmos3D::new();
    GizmoCommandDecoder::decode_3d(&whole, &mut g3).expect("a runtime texture icon decodes");
    let cut_in_texture = &whole[..8 + 1 + 12 + 1 + 4];
    assert_eq!(
        GizmoCommandDecoder::decode_3d(cut_in_texture, &mut Gizmos3D::new()),
        Err(GizmoCodecError::UnexpectedEof)
    );
}
