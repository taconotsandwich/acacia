use super::{GizmoMarkerShape, GizmoShape, ShapeValidationError, ToolModifiers, ToolResponse, ToolShape};

#[test]
fn tool_response_codes_round_trip_and_reject_unknown_values() {
    for (code, expected) in [
        (0, Some(ToolResponse::Ignored)),
        (1, Some(ToolResponse::Handled)),
        (2, Some(ToolResponse::Captured)),
        (-1, None),
        (3, None),
    ] {
        assert_eq!(ToolResponse::from_code(code), expected, "code={code}");
        if let Some(response) = expected {
            assert_eq!(response as i32, code);
        }
    }
}

#[test]
fn tool_modifiers_pack_bits_in_interop_order() {
    assert_eq!(ToolModifiers::default().bits(), 0);
    assert_eq!(
        ToolModifiers {
            shift: true,
            control: false,
            alt: true,
            meta: true,
        }
        .bits(),
        0b1101
    );
}

#[test]
fn tool_shape_validation_rejects_degenerate_and_unknown_fields() {
    let valid_mesh = ToolShape::Mesh {
        mesh: "00000000-0000-0000-0000-000000000007".into(),
        world: [
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ],
        tint: [1.0; 4],
    };
    assert_eq!(valid_mesh.validate(), Ok(()));
    assert_eq!(
        ToolShape::ScreenSquare {
            at: [0.0; 3],
            pixels: -1.0,
            color: [1.0; 4],
        }
        .validate(),
        Err(ShapeValidationError::NegativeValue {
            shape: "screenSquare",
            field: "pixels",
        })
    );
    assert_eq!(
        ToolShape::WireDisc {
            center: [0.0; 3],
            normal: [0.0; 3],
            radius: 1.0,
            color: [1.0; 4],
            overlay: true,
        }
        .validate(),
        Err(ShapeValidationError::ZeroVector {
            shape: "wireDisc",
            field: "normal",
        })
    );
    assert_eq!(
        ToolShape::WireBox {
            center: [0.0; 3],
            rotation: None,
            size: [-1.0, 2.0, -3.0],
            color: [1.0; 4],
            overlay: false,
        }
        .validate(),
        Ok(()),
        "negative finite box sizes match flipped nodes"
    );
    assert_eq!(
        ToolShape::WireBox {
            center: [0.0; 3],
            rotation: Some([0.0; 4]),
            size: [1.0; 3],
            color: [1.0; 4],
            overlay: false,
        }
        .validate(),
        Err(ShapeValidationError::ZeroVector {
            shape: "wireBox",
            field: "rotation",
        })
    );
    assert_eq!(
        ToolShape::Mesh {
            mesh: "00000000-0000-0000-0000-000000000000".into(),
            world: [0.0; 16],
            tint: [1.0; 4],
        }
        .validate(),
        Err(ShapeValidationError::InvalidMeshAsset { shape: "mesh" })
    );
    assert!(
        serde_json::from_str::<ToolShape>(
            r#"{"kind":"line","from":[0,0,0],"to":[1,0,0],"color":[1,1,1,1],"overlay":true,"extra":1}"#
        )
        .is_err()
    );
}

#[test]
fn gizmo_shape_validation_checks_vectors_sizes_marker_shapes_and_unknown_fields() {
    let expected_wire = [
        (GizmoMarkerShape::Dot, "dot"),
        (GizmoMarkerShape::Ring, "ring"),
        (GizmoMarkerShape::Diamond, "diamond"),
        (GizmoMarkerShape::Cross, "cross"),
        (GizmoMarkerShape::Square, "square"),
        (GizmoMarkerShape::SquareOutline, "squareOutline"),
    ];
    assert_eq!(GizmoMarkerShape::ALL, expected_wire.map(|(shape, _)| shape));
    for (shape, wire) in expected_wire {
        let marker = GizmoShape::Marker {
            position: [0.0; 3],
            size_px: 8.0,
            shape,
            color: [1.0; 4],
        };
        assert_eq!(marker.validate(), Ok(()), "shape={shape:?}");
        let encoded = serde_json::to_value(&marker).unwrap();
        assert_eq!(encoded["shape"], wire);
        assert_eq!(serde_json::from_value::<GizmoShape>(encoded).unwrap(), marker);
    }
    for unknown in ["triangle", "circle"] {
        assert!(
            serde_json::from_str::<GizmoShape>(&format!(
                r#"{{"kind":"marker","position":[0,0,0],"sizePx":8,"shape":"{unknown}","color":[1,1,1,1]}}"#
            ))
            .is_err(),
            "unknown marker shape '{unknown}' must be rejected on deserialize"
        );
    }
    assert_eq!(
        GizmoShape::Arc {
            center: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            from_dir: [1.0, 0.0, 0.0],
            radius: 1.0,
            angle: -std::f32::consts::PI,
            color: [1.0; 4],
        }
        .validate(),
        Ok(()),
        "negative arc sweep is valid"
    );
    for shape in [
        GizmoShape::WireCube {
            center: [0.0; 3],
            size: [-1.0, 2.0, -3.0],
            color: [1.0; 4],
        },
        GizmoShape::WireBox {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [-1.0, 2.0, -3.0],
            color: [1.0; 4],
        },
        GizmoShape::WireRect {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [-1.0, 2.0],
            color: [1.0; 4],
        },
        GizmoShape::Box {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [-1.0, 2.0, -3.0],
            color: [1.0; 4],
        },
    ] {
        assert_eq!(shape.validate(), Ok(()), "negative finite size must pass: {shape:?}");
    }
    assert_eq!(
        GizmoShape::WireCube {
            center: [0.0; 3],
            size: [f32::INFINITY, 1.0, 1.0],
            color: [1.0; 4],
        }
        .validate(),
        Err(ShapeValidationError::NonFinite {
            shape: "wireCube",
            field: "size",
        })
    );
    assert_eq!(
        GizmoShape::Line {
            from: [f32::NAN, 0.0, 0.0],
            to: [1.0, 0.0, 0.0],
            color: [1.0; 4],
        }
        .validate(),
        Err(ShapeValidationError::NonFinite {
            shape: "line",
            field: "from",
        })
    );
    assert_eq!(
        GizmoShape::Axes {
            origin: [0.0; 3],
            rotation: [0.0; 4],
            length: 1.0,
        }
        .validate(),
        Err(ShapeValidationError::ZeroVector {
            shape: "axes",
            field: "rotation",
        })
    );
    assert!(
        serde_json::from_str::<GizmoShape>(r#"{"kind":"point","position":[0,0,0],"color":[1,1,1,1],"extra":true}"#)
            .is_err()
    );
}
