// -----------------------------------------------------------------------
// Properties: one identifier space, three commands
// -----------------------------------------------------------------------

/// What the element state rows that only a binding drove until now are held by.
const STATEFUL: &str = concat!(
    r#"<html><head><style>"#,
    r#"html, body { margin: 0; padding: 0; width: 100%; height: 100%; }"#,
    r#"#view { width: 40px; height: 40px; overflow: scroll; }"#,
    r#"#tall { width: 40px; height: 200px; }"#,
    r#"</style></head><body>"#,
    r#"<div id="view"><div id="tall"></div></div>"#,
    r#"<input id="field" type="text"></input>"#,
    r#"<label id="caption">old</label>"#,
    r#"</body></html>"#,
);

/// The property value a served read carries.
fn served_property(world: &World, command: UiCommandId) -> UiPropertyValueData {
    match served(world, command) {
        UiCommandResultValueData::Property(value) => value.data().expect("a value decodes"),
        other => panic!("expected a property value, got {other:?}"),
    }
}

/// The text a served property read carries, out of the snapshot's own arena.
fn served_property_text(world: &World, command: UiCommandId) -> String {
    let UiPropertyValueData::String(text) = served_property(world, command) else {
        panic!("expected a string");
    };
    arena_str(snapshot(world).arena(), text)
        .expect("published text names the snapshot's own arena")
        .to_owned()
}

fn boolean(value: bool) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::Boolean(value.into()))
}

fn number(value: f64) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::Number(value))
}

fn offset(x: UiLengthPercentage, y: UiLengthPercentage) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::Position2(UiPosition2 { x, y }))
}

#[test]
fn a_longhand_is_written_read_and_cleared_by_its_identifier() {
    let (mut world, canvas) = world(GEOMETRY);
    let near = element(&world, canvas, "near");
    let width = acacia_ui_style::longhand_id("width").expect("width is a canonical longhand");
    let authored = UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(16.0));
    let written = UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(48.0));

    let (write, same_frame) = queue(&mut world, |commands| {
        (
            commands.set(near, width, acacia_ui_mount::test_support::px_value(48.0)),
            commands.get(near, width),
        )
    });
    frame(&mut world);
    assert_eq!(served(&world, write), UiCommandResultValueData::None);
    assert_eq!(
        served_property(&world, same_frame),
        authored,
        "a longhand reads back as the style last resolved it, and commands \
         apply before this frame's style pass"
    );

    let (read, clear) = queue(&mut world, |commands| {
        (commands.get(near, width), commands.clear(near, width))
    });
    frame(&mut world);
    assert_eq!(served_property(&world, read), written);
    assert_eq!(served(&world, clear), UiCommandResultValueData::None);

    let restored = queue(&mut world, |commands| commands.get(near, width));
    frame(&mut world);
    assert_eq!(
        served_property(&world, restored),
        authored,
        "clearing hands the longhand back to what the author wrote"
    );
}

#[test]
fn element_state_is_written_and_read_by_its_identifier() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let switch = element(&world, canvas, "switch");
    let volume = element(&world, canvas, "volume");
    let field = element(&world, canvas, "field");

    let (text, checked, level, typed, hidden) = queue(&mut world, |commands| {
        let new = commands.text_property("new");
        let draft = commands.text_property("draft");
        commands.set(caption, UiPropertyId::TEXT, new);
        commands.set(switch, UiPropertyId::CHECKED, boolean(true));
        commands.set(volume, UiPropertyId::VALUE, number(7.0));
        commands.set(field, UiPropertyId::VALUE, draft);
        commands.set(caption, UiPropertyId::VISIBLE, boolean(false));
        (
            commands.get(caption, UiPropertyId::TEXT),
            commands.get(switch, UiPropertyId::CHECKED),
            commands.get(volume, UiPropertyId::VALUE),
            commands.get(field, UiPropertyId::VALUE),
            commands.get(caption, UiPropertyId::VISIBLE),
        )
    });
    frame(&mut world);

    assert_eq!(served_property_text(&world, text), "new");
    assert_eq!(
        served_property(&world, checked),
        UiPropertyValueData::Boolean(true.into())
    );
    assert_eq!(
        served_property(&world, level),
        UiPropertyValueData::Number(7.0),
        "a slider's value is a number"
    );
    assert_eq!(
        served_property_text(&world, typed),
        "draft",
        "a text field's value is the text it holds"
    );
    assert_eq!(
        served_property(&world, hidden),
        UiPropertyValueData::Boolean(false.into())
    );
}

#[test]
fn a_property_write_and_the_facet_command_reach_the_same_state() {
    let (mut world, canvas) = world(CONTROLS);
    let switch = element(&world, canvas, "switch");
    let caption = element(&world, canvas, "caption");

    let (by_facet, by_property) = queue(&mut world, |commands| {
        commands.set(switch, UiPropertyId::CHECKED, boolean(true));
        commands.set_text(caption, "said");
        (
            commands.get_checked(switch),
            commands.get(caption, UiPropertyId::TEXT),
        )
    });
    frame(&mut world);

    assert!(served_bool(&world, by_facet));
    assert_eq!(served_property_text(&world, by_property), "said");
}

#[test]
fn a_selection_reads_as_no_value_until_it_holds_one_and_clears_back_to_none() {
    let (mut world, canvas) = world(CONTROLS);
    let menu = element(&world, canvas, "menu");

    let (empty, held, cleared) = queue(&mut world, |commands| {
        let empty = commands.get(menu, UiPropertyId::SELECTED_KEY);
        let key = commands.text_key("green");
        commands.set(
            menu,
            UiPropertyId::SELECTED_KEY,
            UiPropertyValue::new(UiPropertyValueData::CollectionKey(key)),
        );
        let held = commands.get(menu, UiPropertyId::SELECTED_KEY);
        commands.clear(menu, UiPropertyId::SELECTED_KEY);
        (empty, held, commands.get(menu, UiPropertyId::SELECTED_KEY))
    });
    frame(&mut world);

    assert_eq!(
        served(&world, empty),
        UiCommandResultValueData::None,
        "nothing selected is served as no value, not refused"
    );
    let UiPropertyValueData::CollectionKey(key) = served_property(&world, held) else {
        panic!("a selected key reads back as a collection key");
    };
    assert_eq!(arena_str(snapshot(&world).arena(), key.text), Some("green"));
    assert_eq!(served(&world, cleared), UiCommandResultValueData::None);
}

#[test]
fn state_that_only_a_binding_drove_is_written_by_its_identifier() {
    let (mut world, canvas) = world(STATEFUL);
    let view = element(&world, canvas, "view");
    let field = element(&world, canvas, "field");
    let px = UiLengthPercentage::px;

    let (scroll, read_only, relative) = queue(&mut world, |commands| {
        (
            commands.set(view, UiPropertyId::SCROLL_OFFSET, offset(px(0.0), px(30.0))),
            commands.set(field, UiPropertyId::READ_ONLY, boolean(true)),
            commands.set(
                view,
                UiPropertyId::SCROLL_OFFSET,
                offset(px(0.0), UiLengthPercentage::percent(50.0)),
            ),
        )
    });
    frame(&mut world);

    assert_eq!(served(&world, scroll), UiCommandResultValueData::None);
    assert_eq!(served(&world, read_only), UiCommandResultValueData::None);
    assert_eq!(
        refused(&world, relative),
        UiCommandError::WrongValueKind,
        "a scroll distance is in local pixels; a percentage has no reference"
    );
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let scrolled = state.resolve(view).expect("the handle is live");
    assert_eq!(
        state.view().live_node(scrolled).unwrap().state().scroll_offset,
        [0.0, 30.0]
    );
    let input = state.resolve(field).expect("the handle is live");
    assert_eq!(state.value_at(input, "readonly"), Some("true"));
}

#[test]
fn the_box_and_focus_are_read_by_their_identifiers() {
    let (mut world, canvas) = world(GEOMETRY);
    let far = element(&world, canvas, "far");

    let (rect, focus) = queue(&mut world, |commands| {
        (
            commands.get(far, UiPropertyId::RECT),
            commands.get(far, UiPropertyId::FOCUS_WITHIN),
        )
    });
    frame(&mut world);

    let UiPropertyValueData::Rect(rect) = served_property(&world, rect) else {
        panic!("a box reads back as a rect");
    };
    assert_eq!([rect.x, rect.y], [16.0, 16.0]);
    assert_eq!([rect.width.get(), rect.height.get()], [16.0, 16.0]);
    assert_eq!(
        served_property(&world, focus),
        UiPropertyValueData::Boolean(false.into())
    );
}

#[test]
fn text_ranges_are_written_by_their_identifier_and_never_read() {
    let (mut world, canvas) = world(concat!(
        r#"<html><head><style>.kw { color: #00ff00; }</style></head><body>"#,
        r#"<input id="field" type="text" value="let x"></input>"#,
        r#"<label id="caption">old</label>"#,
        r#"</body></html>"#,
    ));
    let field = element(&world, canvas, "field");
    let caption = element(&world, canvas, "caption");

    let (written, unknown, off_field, read) = queue(&mut world, |commands| {
        let keyword = commands.ranges_property(&[(0..3, "kw")]);
        let missing = commands.ranges_property(&[(0..3, "missing")]);
        let elsewhere = commands.ranges_property(&[(0..1, "kw")]);
        (
            commands.set(field, UiPropertyId::TEXT_RANGES, keyword),
            commands.set(field, UiPropertyId::TEXT_RANGES, missing),
            commands.set(caption, UiPropertyId::TEXT_RANGES, elsewhere),
            commands.get(field, UiPropertyId::TEXT_RANGES),
        )
    });
    frame(&mut world);

    served(&world, written);
    assert_eq!(refused(&world, unknown), UiCommandError::WrongValueKind);
    assert_eq!(
        refused(&world, off_field),
        UiCommandError::PropertyNotWritable
    );
    assert_eq!(refused(&world, read), UiCommandError::PropertyNotReadable);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(field).unwrap();
    assert_eq!(
        state
            .view()
            .live_node(node)
            .unwrap()
            .state()
            .text_ranges
            .iter()
            .map(|range| (range.source.start, range.source.end))
            .collect::<Vec<_>>(),
        [(0, 3)],
        "the refused write left the one before it in place"
    );
}

#[test]
fn a_refusal_says_which_part_of_the_request_was_wrong() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let switch = element(&world, canvas, "switch");
    let nothing = UiPropertyId::new(999_999);
    let background = acacia_ui_style::longhand_id("background-image")
        .expect("background-image is a canonical longhand");

    let unknown = queue(&mut world, |commands| {
        [
            commands.get(caption, nothing),
            commands.set(caption, nothing, boolean(true)),
            commands.clear(caption, nothing),
        ]
    });
    let unreadable = queue(&mut world, |commands| {
        [
            commands.get(caption, UiPropertyId::SCROLL_OFFSET),
            // A style that holds no image has no typed value to answer with.
            commands.get(caption, background),
        ]
    });
    let unwritable = queue(&mut world, |commands| {
        let class = commands.text_property("loud");
        [
            commands.set(caption, UiPropertyId::FOCUS_WITHIN, boolean(true)),
            // A class is added and removed by name; only a binding sets one.
            commands.set(caption, UiPropertyId::CLASS, class),
            commands.clear(caption, UiPropertyId::RECT),
            // An element is checked or it is not: there is nothing to clear to.
            commands.clear(switch, UiPropertyId::CHECKED),
            // The property is writable, but a label holds no checked state.
            commands.set(caption, UiPropertyId::CHECKED, boolean(true)),
        ]
    });
    let wrong_kind = queue(&mut world, |commands| {
        [
            commands.set(switch, UiPropertyId::CHECKED, number(1.0)),
            commands.set(switch, UiPropertyId::VALUE, number(f64::NAN)),
            commands.get(caption, UiPropertyId::CHECKED),
        ]
    });
    let gone = queue(&mut world, |commands| {
        commands.get(UiElementId::NONE, UiPropertyId::TEXT)
    });
    frame(&mut world);

    for command in unknown {
        assert_eq!(refused(&world, command), UiCommandError::UnknownProperty);
    }
    for command in unreadable {
        assert_eq!(refused(&world, command), UiCommandError::PropertyNotReadable);
    }
    for command in unwritable {
        assert_eq!(refused(&world, command), UiCommandError::PropertyNotWritable);
    }
    for command in wrong_kind {
        assert_eq!(refused(&world, command), UiCommandError::WrongValueKind);
    }
    assert_eq!(refused(&world, gone), UiCommandError::UnknownElement);
}

#[test]
fn a_direct_answer_owns_what_the_property_it_carries_names() {
    let (world, canvas) = world(PRESENTED);
    let note = element(&world, canvas, "note");
    let read = batch(|_| {
        vec![acacia_ui_api::UiPresentationCommandData::TryGet(
            acacia_ui_api::UiCommandTargetProperty {
                command: UiCommandId::new(1),
                element: note,
                property: UiPropertyId::TEXT,
            },
        )]
    });
    let answer = crate::execute_presentation_message(&world, &read).expect("the batch decodes");
    let message = acacia_ui_api::UiMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UiDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    let UiCommandResultValueData::Property(value) = result.value.data().expect("a value decodes")
    else {
        panic!("expected a property value");
    };
    let UiPropertyValueData::String(text) = value.data().expect("a property decodes") else {
        panic!("expected a string");
    };
    assert_eq!(
        message.string(text),
        Ok("old"),
        "the text is in the answer itself, not in the arena the command ran with"
    );
}

#[test]
fn custom_material_properties_read_defaults_and_overrides_write_vectors_and_clear() {
    use acacia_core::{Asset, AssetId, AssetRef};
    use acacia_loader::{AssetServer, DevelopmentCatalog, MemoryProvider};
    use acacia_render::material::{
        MaterialInstance, MaterialInstanceLoader, MaterialProperty, MaterialPropertyKind, MaterialShader,
        MaterialShaderLoader,
    };
    use acacia_value::Value;

    let wgsl_id = AssetId::new();
    let shader_id = AssetId::new();
    let instance_id = AssetId::new();
    let instance_key = "project://assets/fx.acaciadata";

    let mut wgsl_bytes = Vec::new();
    wgsl_bytes.extend_from_slice(b"ACSA");
    wgsl_bytes.extend_from_slice(&1u32.to_le_bytes());
    wgsl_bytes.extend_from_slice(&2u32.to_le_bytes());
    wgsl_bytes.extend_from_slice(b"fx");
    wgsl_bytes.extend_from_slice(&0u32.to_le_bytes());
    wgsl_bytes.push(0);

    let shader = MaterialShader {
        shader: AssetRef::new(wgsl_id),
        abi_digest: [1; 32],
        interface_digest: [2; 32],
        descriptor_digest: [3; 32],
        uniform_size: 48,
        uniform_visibility: acacia_rhi::ShaderStages::FRAGMENT,
        properties: vec![
            MaterialProperty::uniform("mix", MaterialPropertyKind::Float, 0, Value::Float(0.25)),
            MaterialProperty::uniform(
                "tint",
                MaterialPropertyKind::Color,
                16,
                Value::Color(acacia_core::Color::WHITE),
            ),
            MaterialProperty::uniform(
                "uv_scale",
                MaterialPropertyKind::Vec2,
                32,
                Value::Vec2(glam::Vec2::new(2.0, 3.0)),
            ),
        ],
        samplers: Vec::new(),
        passes: Vec::new(),
    };
    let instance = MaterialInstance {
        shader: AssetRef::new(shader_id),
        shader_descriptor_digest: [3; 32],
        value_digest: [4; 32],
        uniform_words: vec![
            0.5f32.to_bits(), 0, 0, 0,
            1.0f32.to_bits(), 1.0f32.to_bits(), 1.0f32.to_bits(), 1.0f32.to_bits(),
            2.0f32.to_bits(), 3.0f32.to_bits(), 0, 0,
        ],
        textures: Vec::new(),
    };

    let shader_val = acacia_binary::to_value(&shader).unwrap();
    let instance_val = acacia_binary::to_value(&instance).unwrap();
    let shader_bytes = acacia_binary::binary_value::encode(&shader_val).expect("encodes shader");
    let instance_bytes = acacia_binary::binary_value::encode(&instance_val).expect("encodes instance");

    let mut catalog = DevelopmentCatalog::new();
    catalog.register(
        wgsl_id,
        acacia_shader::Shader::TYPE_NAME,
        "fx.shader",
        None,
    );
    catalog.register(shader_id, MaterialShader::TYPE_NAME, "fx.shader.acaciadata", None);
    catalog.register(
        instance_id,
        MaterialInstance::TYPE_NAME,
        "fx.acaciadata",
        Some(instance_key),
    );
    let mut provider = MemoryProvider::new();
    provider.insert(wgsl_id, wgsl_bytes);
    provider.insert(shader_id, shader_bytes);
    provider.insert(instance_id, instance_bytes);

    let mut server = AssetServer::new();
    server.register_loader(acacia_shader::ShaderLoader);
    server.register_loader(MaterialShaderLoader);
    server.register_loader(MaterialInstanceLoader);
    server.add_catalog(catalog);
    server.add_provider(provider);
    let _wgsl = server.load::<acacia_shader::Shader>(wgsl_id);
    let _shader_handle = server.load::<MaterialShader>(shader_id);
    let inst_handle = server.load_key::<MaterialInstance>(instance_key).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        server.process_dependencies();
        if !server.has_loads_in_flight()
            && !matches!(
                inst_handle.state(),
                acacia_core::AssetState::Loading | acacia_core::AssetState::NotLoaded
            )
        {
            break;
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::yield_now();
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    assert!(inst_handle.get().is_some(), "instance error: {:?}", inst_handle.error());

    let html = format!(
        concat!(
            r#"<html><body><div id="card" "#,
            r#"style='-acacia-material: url("{key}"); width: 40px; height: 40px; "#,
            r#"-acacia-material-tint: rgb(255, 0, 0);'></div></body></html>"#,
        ),
        key = instance_key,
    );
    let (mut world, canvas) = world(&html);
    world.insert_resource(server);
    let card = element(&world, canvas, "card");

    let (initial_mix, initial_tint, initial_scale, bad_empty) = queue(&mut world, |commands| {
        (
            commands.get_material_property(card, "mix"),
            commands.get_material_property(card, "tint"),
            commands.get_material_property(card, "uv_scale"),
            commands.set_material_property(card, "", UiValue::new(UiValueData::Number(1.0))),
        )
    });
    frame(&mut world);

    assert_eq!(served_value(&world, initial_mix), UiValueData::Number(0.5));
    assert_eq!(
        served_value(&world, initial_tint),
        UiValueData::Color([1.0, 0.0, 0.0, 1.0])
    );
    assert_eq!(served_value(&world, initial_scale), UiValueData::Vec2([2.0, 3.0]));
    assert_eq!(refused(&world, bad_empty), UiCommandError::UnknownProperty);

    let (set_mix, set_vec3, set_vec4, same_frame_mix) = queue(&mut world, |commands| {
        (
            commands.set_material_property(card, "mix", UiValue::new(UiValueData::Number(0.9))),
            commands.set_material_property(card, "offset", UiValue::new(UiValueData::Vec3([1.0, 2.0, 3.0]))),
            commands.set_material_property(
                card,
                "bounds",
                UiValue::new(UiValueData::Vec4([0.1, 0.2, 0.3, 0.4])),
            ),
            commands.get_material_property(card, "mix"),
        )
    });
    frame(&mut world);
    assert_eq!(served(&world, set_mix), UiCommandResultValueData::None);
    assert_eq!(served(&world, set_vec3), UiCommandResultValueData::None);
    assert_eq!(served(&world, set_vec4), UiCommandResultValueData::None);
    assert_eq!(served_value(&world, same_frame_mix), UiValueData::Number(0.5));

    let (read_mix, read_vec3, read_vec4, clear) = queue(&mut world, |commands| {
        (
            commands.get_material_property(card, "mix"),
            commands.get_material_property(card, "offset"),
            commands.get_material_property(card, "bounds"),
            commands.clear_material_property(card, "mix"),
        )
    });
    frame(&mut world);
    assert_eq!(served_value(&world, read_mix), UiValueData::Number(0.9));
    assert_eq!(
        served_value(&world, read_vec3),
        UiValueData::Vec3([1.0, 2.0, 3.0])
    );
    assert_eq!(
        served_value(&world, read_vec4),
        UiValueData::Vec4([0.1, 0.2, 0.3, 0.4])
    );
    assert_eq!(served(&world, clear), UiCommandResultValueData::None);

    let read_restored = batch(|arena| {
        let prop = arena.push_str("mix").expect("pushes property name");
        vec![acacia_ui_api::UiPresentationCommandData::TryGetMaterialProperty(
            acacia_ui_api::UiCommandTargetMaterialProperty {
                command: UiCommandId::new(1),
                element: card,
                property: prop,
            },
        )]
    });
    let answer = crate::execute_presentation_message(&world, &read_restored).expect("direct batch decodes");
    let message = acacia_ui_api::UiMessage::parse(&answer).expect("answer decodes");
    let root: acacia_ui_api::UiDirectResult = message.root().expect("direct result");
    let result = message.element(root.results, 0).expect("one result");
    let UiCommandResultValueData::Value(val) = result.value.data().expect("value decodes") else {
        panic!("expected direct UiValue result");
    };
    assert_eq!(val.data().expect("data decodes"), UiValueData::Number(0.5));
}
