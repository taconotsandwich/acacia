#[test]
fn immediate_runtime_values_override_track_writes_and_compositor_until_restored() {
    use acacia_ui_api::motion::{
        UiAnimTarget, UiCssPropertyWrite, UiPropertyBackend, UiPropertyPort, UiPropertyWriteLayer,
    };
    use acacia_ui_api::{UiPropertyValue, UiPropertyValueData};

    let (mut world, entity) = input_canvas("<div id='box' style='opacity: 0.25'></div>", 200, 200);
    crate::canvas::register_canvas_components(&mut world);
    world.add_component(
        entity,
        crate::canvas::UICanvas {
            document: acacia_loader::Handle::new(acacia_core::AssetId::new()),
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: None,
        },
    );
    crate::motion::ensure_property_port(&mut world);
    let backend: &'static dyn UiPropertyBackend = world.resource::<UiPropertyPort>().backend();
    let opacity = acacia_ui_style::longhand_id("opacity").unwrap();
    let element = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("box")
        .unwrap();
    let idx = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .resolve(element)
        .unwrap();

    // Unsuppressed track write updates style and composited opacity.
    backend.apply_track_writes(
        &mut world,
        entity,
        &[UiCssPropertyWrite {
            element,
            target: UiAnimTarget::Longhand(opacity),
            layer: UiPropertyWriteLayer::CssAnimation,
            value: Some(acacia_value::Value::Float(0.25)),
            moving: true,
            damage: false,
        }],
        &[],
    );
    assert_eq!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .compositor_opacity
            .get(&idx)
            .copied(),
        Some(0.25)
    );

    // Reservation does not claim the property; snapshot capture + write_style_now overrides and clears compositor.
    let target = UiAnimTarget::Longhand(opacity);
    let lease = backend.reserve(&mut world, entity, element, opacity).unwrap();
    let snapshot = backend.capture_snapshot(&world, entity, element, opacity).unwrap();
    assert_eq!(
        snapshot.property(),
        opacity,
        "a snapshot names the longhand it was taken of"
    );
    assert!(!backend.is_immediate_suppressed(&world, entity, element, &target));
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .write_style_now(element, opacity, &UiPropertyValue::new(UiPropertyValueData::Number(0.8)))
        .unwrap();
    assert!(backend.is_immediate_suppressed(&world, entity, element, &target));
    assert!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .compositor_opacity
            .is_empty(),
        "a stale opacity multiplier must not survive"
    );

    // Track writes while immediate is active are suppressed.
    backend.apply_track_writes(
        &mut world,
        entity,
        &[UiCssPropertyWrite {
            element,
            target: UiAnimTarget::Longhand(opacity),
            layer: UiPropertyWriteLayer::CssAnimation,
            value: Some(acacia_value::Value::Float(0.5)),
            moving: true,
            damage: false,
        }],
        &[],
    );
    assert_eq!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(idx)
            .opacity,
        0.8
    );
    assert!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .compositor_opacity
            .is_empty()
    );

    // Restore snapshot clears immediate ownership and restores captured value; ordinary write clears immediate too.
    backend.restore_snapshot(&mut world, entity, element, snapshot.as_ref()).unwrap();
    drop(lease);
    assert!(!backend.is_immediate_suppressed(&world, entity, element, &target));
    assert_eq!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(idx)
            .opacity,
        0.25
    );
}

#[test]
fn immediate_material_property_suppresses_track_writes_until_restored() {
    use acacia_ui_api::motion::{
        UiAnimTarget, UiCssPropertyWrite, UiPropertyBackend, UiPropertyPort, UiPropertyWriteLayer,
    };
    use acacia_value::ValueShape;

    let (mut world, entity) =
        input_canvas("<div id='box' style='-acacia-material-mix: 1'></div>", 200, 200);
    crate::canvas::register_canvas_components(&mut world);
    world.add_component(
        entity,
        crate::canvas::UICanvas {
            document: acacia_loader::Handle::new(acacia_core::AssetId::new()),
            mode: crate::canvas::RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: None,
        },
    );
    crate::motion::ensure_property_port(&mut world);
    let backend: &'static dyn UiPropertyBackend = world.resource::<UiPropertyPort>().backend();
    let element = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .element_handle("box")
        .unwrap();
    let index = world
        .resource::<UiDocumentStore>()
        .get(entity)
        .unwrap()
        .resolve(element)
        .unwrap();
    let target = UiAnimTarget::MaterialProperty("mix".to_owned());

    let lease = backend.material_reserve(&mut world, entity, element, "mix").unwrap();
    let snapshot = backend
        .material_capture_snapshot(&world, entity, element, "mix")
        .unwrap();
    assert!(!backend.is_immediate_suppressed(&world, entity, element, &target));

    backend
        .material_write(
            &mut world,
            entity,
            element,
            "mix",
            ValueShape::Float,
            false,
            acacia_value::Value::Float(0.4),
        )
        .unwrap();
    assert!(backend.is_immediate_suppressed(&world, entity, element, &target));

    backend.apply_track_writes(
        &mut world,
        entity,
        &[UiCssPropertyWrite {
            element,
            target: target.clone(),
            layer: UiPropertyWriteLayer::CssAnimation,
            value: Some(acacia_value::Value::Float(0.9)),
            moving: true,
            damage: false,
        }],
        &[],
    );
    assert_eq!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(index)
            .material_properties
            .get("mix"),
        Some(&acacia_value::Value::Float(0.4))
    );

    backend
        .material_restore_snapshot(&mut world, entity, element, "mix", snapshot.as_ref())
        .unwrap();
    drop(lease);
    assert!(!backend.is_immediate_suppressed(&world, entity, element, &target));
    assert_eq!(
        world
            .resource::<UiDocumentStore>()
            .get(entity)
            .unwrap()
            .style(index)
            .material_properties
            .get("mix"),
        Some(&acacia_value::Value::Float(1.0))
    );
}
