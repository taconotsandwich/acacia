use super::{
    ColorWrites, CompareFunction, MultisampleState, PrimitiveState, StencilFaceState, StencilState,
    VertexFormat,
};

fn expected_vertex_size(format: VertexFormat) -> u64 {
    match format {
        VertexFormat::Uint8x2
        | VertexFormat::Sint8x2
        | VertexFormat::Unorm8x2
        | VertexFormat::Snorm8x2 => 2,
        VertexFormat::Uint8x4
        | VertexFormat::Sint8x4
        | VertexFormat::Unorm8x4
        | VertexFormat::Snorm8x4
        | VertexFormat::Uint16x2
        | VertexFormat::Sint16x2
        | VertexFormat::Unorm16x2
        | VertexFormat::Snorm16x2
        | VertexFormat::Float16x2
        | VertexFormat::Float32
        | VertexFormat::Uint32
        | VertexFormat::Sint32 => 4,
        VertexFormat::Uint16x4
        | VertexFormat::Sint16x4
        | VertexFormat::Unorm16x4
        | VertexFormat::Snorm16x4
        | VertexFormat::Float16x4
        | VertexFormat::Float32x2
        | VertexFormat::Uint32x2
        | VertexFormat::Sint32x2 => 8,
        VertexFormat::Float32x3 | VertexFormat::Uint32x3 | VertexFormat::Sint32x3 => 12,
        VertexFormat::Float32x4 | VertexFormat::Uint32x4 | VertexFormat::Sint32x4 => 16,
    }
}

#[test]
fn pipeline_defaults_are_explicit() {
    assert_eq!(MultisampleState::default().count, 1);
    assert!(PrimitiveState::default().cull_mode.is_none());
    assert!(ColorWrites::ALL.contains(ColorWrites::ALPHA));
}

#[test]
fn zero_masks_disable_non_default_stencil_comparison() {
    let disabled = StencilState {
        front: StencilFaceState {
            compare: CompareFunction::Never,
            ..Default::default()
        },
        read_mask: 0,
        write_mask: 0,
        ..Default::default()
    };

    // ash and wgpu passed every fragment, Metal discarded every fragment.
    assert!(!disabled.is_enabled());
    assert!(
        StencilState {
            read_mask: 1,
            ..disabled
        }
        .is_enabled()
    );
}

#[test]
fn vertex_format_layout_facts_cover_every_variant() {
    let formats = [
        VertexFormat::Uint8x2,
        VertexFormat::Uint8x4,
        VertexFormat::Sint8x2,
        VertexFormat::Sint8x4,
        VertexFormat::Unorm8x2,
        VertexFormat::Unorm8x4,
        VertexFormat::Snorm8x2,
        VertexFormat::Snorm8x4,
        VertexFormat::Uint16x2,
        VertexFormat::Uint16x4,
        VertexFormat::Sint16x2,
        VertexFormat::Sint16x4,
        VertexFormat::Unorm16x2,
        VertexFormat::Unorm16x4,
        VertexFormat::Snorm16x2,
        VertexFormat::Snorm16x4,
        VertexFormat::Float16x2,
        VertexFormat::Float16x4,
        VertexFormat::Float32,
        VertexFormat::Float32x2,
        VertexFormat::Float32x3,
        VertexFormat::Float32x4,
        VertexFormat::Uint32,
        VertexFormat::Uint32x2,
        VertexFormat::Uint32x3,
        VertexFormat::Uint32x4,
        VertexFormat::Sint32,
        VertexFormat::Sint32x2,
        VertexFormat::Sint32x3,
        VertexFormat::Sint32x4,
    ];

    for format in formats {
        let size = expected_vertex_size(format);
        assert_eq!(format.size(), size, "{format:?}");
        assert_eq!(format.alignment(), size.min(4), "{format:?}");
    }
}
