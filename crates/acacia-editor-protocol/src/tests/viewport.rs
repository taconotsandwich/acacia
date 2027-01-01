use super::{
    GizmoDepthMode, GizmoMarkerShape, GizmoShape, ShapeValidationError, ToolDrawOutput, ToolHandle, ToolHandleEvent,
    ToolHandleKind, ToolHandlePhase, ToolHandleValue, ToolModifiers, ToolResponse, ToolShape, validate_tool_handles,
};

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
fn an_occluded_shape_carries_its_alpha() {
    let line = |alpha: f32| ToolShape::Line {
        from: [0.0; 3],
        to: [1.0, 0.0, 0.0],
        color: [1.0; 4],
        depth_mode: GizmoDepthMode::Occluded(alpha),
    };
    let sent = serde_json::to_value(line(0.5)).unwrap();
    assert_eq!(sent["depthMode"], serde_json::json!({"occluded": 0.5}));
    assert_eq!(serde_json::from_value::<ToolShape>(sent).unwrap(), line(0.5));
    for alpha in [0.0, 1.0] {
        assert_eq!(line(alpha).validate(), Ok(()));
    }
    for alpha in [-0.1, 1.1, f32::NAN] {
        assert_eq!(line(alpha).validate(), Err(ShapeValidationError::InvalidOccludedAlpha));
    }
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
            depth_mode: GizmoDepthMode::Overlay,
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
            depth_mode: GizmoDepthMode::DepthTested,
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
            depth_mode: GizmoDepthMode::DepthTested,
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
            r#"{"kind":"line","from":[0,0,0],"to":[1,0,0],"color":[1,1,1,1],"depthMode":"overlay","extra":1}"#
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

#[test]
fn tool_handle_wire_types_round_trip_and_validate() {
    let all_handles = vec![
        ToolHandle::position(1, [1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0]).with_label("Move point"),
        ToolHandle::rotation(2, [0.0; 3], [0.0, 0.0, 0.0, 1.0]),
        ToolHandle::scale(3, [0.0; 3], [0.0, 0.0, 0.0, 1.0], [1.0; 3]),
        ToolHandle::axis_slider(4, [0.0; 3], [1.0, 0.0, 0.0]).with_snap(false),
        ToolHandle::free_move_2d(5, [1.0, 2.0])
            .with_size_px(8.0)
            .with_shape(GizmoMarkerShape::Square)
            .with_color([0.5, 0.6, 0.7, 1.0]),
        ToolHandle::free_move_3d(6, [1.0, 2.0, 3.0]),
        ToolHandle::radius_2d(7, [0.0, 0.0], 2.5),
        ToolHandle::radius_3d(8, [0.0; 3], 3.0, [0.0, 1.0, 0.0]),
        ToolHandle::rotation_disc(9, [0.0; 3], [0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
        ToolHandle::bounds_2d(10, [-1.0, -2.0], [1.0, 2.0]),
        ToolHandle::bounds_3d(11, [-1.0; 3], [1.0; 3]),
        ToolHandle::button_2d(12, [0.5, 0.5], 12.0, GizmoMarkerShape::Dot),
        ToolHandle::button_3d(13, [0.5, 0.5, 0.5], 14.0, GizmoMarkerShape::Ring),
    ];
    assert_eq!(validate_tool_handles(&all_handles), Ok(()));

    let dims: Vec<bool> = all_handles.iter().map(ToolHandle::is_2d).collect();
    assert_eq!(
        dims,
        vec![
            false, false, false, false, true, false, true, false, false, true, false, true, false
        ]
    );

    let output = ToolDrawOutput {
        shapes: vec![ToolShape::Line {
            from: [0.0; 3],
            to: [1.0, 0.0, 0.0],
            color: [1.0; 4],
            depth_mode: GizmoDepthMode::Overlay,
        }],
        handles: all_handles.clone(),
    };
    let encoded = serde_json::to_string(&output).unwrap();
    let decoded: ToolDrawOutput = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, output);

    // Duplicate handle ids fail with an error naming the id.
    let dup = vec![
        ToolHandle::free_move_2d(42, [0.0, 0.0]),
        ToolHandle::button_2d(42, [1.0, 1.0], 10.0, GizmoMarkerShape::Dot),
    ];
    let err = validate_tool_handles(&dup).unwrap_err();
    assert_eq!(err, ShapeValidationError::DuplicateHandleId { id: 42 });
    assert!(err.to_string().contains("42"), "{err}");

    // Non-finite, degenerate, negative and unordered bounds are rejected.
    assert_eq!(
        ToolHandle::free_move_2d(1, [f32::NAN, 0.0]).validate(),
        Err(ShapeValidationError::NonFinite {
            shape: "freeMove2D",
            field: "position",
        })
    );
    assert_eq!(
        ToolHandle::axis_slider(1, [0.0; 3], [0.0; 3]).validate(),
        Err(ShapeValidationError::ZeroVector {
            shape: "axisSlider",
            field: "direction",
        })
    );
    assert_eq!(
        ToolHandle::rotation(1, [0.0; 3], [0.0; 4]).validate(),
        Err(ShapeValidationError::ZeroVector {
            shape: "rotation",
            field: "rotation",
        })
    );
    assert_eq!(
        ToolHandle::radius_2d(1, [0.0, 0.0], -0.5).validate(),
        Err(ShapeValidationError::NegativeValue {
            shape: "radius2D",
            field: "radius",
        })
    );
    assert_eq!(
        ToolHandle::button_3d(1, [0.0; 3], -4.0, GizmoMarkerShape::Dot).validate(),
        Err(ShapeValidationError::NegativeValue {
            shape: "button3D",
            field: "sizePx",
        })
    );
    assert_eq!(
        ToolHandle::bounds_2d(1, [2.0, 0.0], [1.0, 1.0]).validate(),
        Err(ShapeValidationError::InvalidBounds { shape: "bounds2D" })
    );
    assert_eq!(
        ToolHandle::bounds_3d(1, [0.0, 2.0, 0.0], [1.0, 1.0, 1.0]).validate(),
        Err(ShapeValidationError::InvalidBounds { shape: "bounds3D" })
    );

    // Unknown fields rejected on wire types.
    assert!(
        serde_json::from_str::<ToolHandle>(
            r#"{"id":1,"snap":true,"spec":{"kind":"freeMove2D","position":[0,0]},"extra":1}"#
        )
        .is_err()
    );
    assert!(serde_json::from_str::<ToolHandleKind>(r#"{"kind":"freeMove2D","position":[0,0],"extra":1}"#).is_err());

    // ToolHandlePhase and ToolHandleEvent round-trip including Cancelled.
    for (phase, code) in [
        (ToolHandlePhase::Started, 0),
        (ToolHandlePhase::Changed, 1),
        (ToolHandlePhase::Ended, 2),
        (ToolHandlePhase::Clicked, 3),
        (ToolHandlePhase::Cancelled, 4),
    ] {
        assert_eq!(phase as i32, code);
        let event = ToolHandleEvent {
            id: 7,
            phase,
            value: ToolHandleValue::Position2D { value: [1.5, -2.0] },
            modifiers: ToolModifiers {
                shift: true,
                ..Default::default()
            },
        };
        let round = serde_json::from_str::<ToolHandleEvent>(&serde_json::to_string(&event).unwrap()).unwrap();
        assert_eq!(round, event);
    }
}
