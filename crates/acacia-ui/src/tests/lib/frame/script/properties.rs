// -----------------------------------------------------------------------
// Control properties: typed access and wire-boundary validation
// -----------------------------------------------------------------------

/// What the element state rows are held by.
const STATEFUL: &str = concat!(
    r#"<!DOCTYPE html><html><head><style>"#,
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
fn served_property(world: &World, command: UICommandId) -> UIPropertyValueData {
    match served(world, command) {
        UICommandResultValueData::Property(value) => value.data().expect("a value decodes"),
        other => panic!("expected a property value, got {other:?}"),
    }
}

/// The text a served property read carries, out of the snapshot's own arena.
fn served_property_text(world: &World, command: UICommandId) -> String {
    let UIPropertyValueData::String(text) = served_property(world, command) else {
        panic!("expected a string");
    };
    arena_str(snapshot(world).arena(), text)
        .expect("published text names the snapshot's own arena")
        .to_owned()
}

fn boolean(value: bool) -> UIPropertyValue {
    UIPropertyValue::new(UIPropertyValueData::Boolean(value.into()))
}

fn number(value: f64) -> UIPropertyValue {
    UIPropertyValue::new(UIPropertyValueData::Number(value))
}

fn offset(x: UILengthPercentage, y: UILengthPercentage) -> UIPropertyValue {
    UIPropertyValue::new(UIPropertyValueData::Position2(UIPosition2 { x, y }))
}

fn direct_results(
    world: &mut World,
    write: impl FnOnce(&mut acacia_ui_api::UIMessageWriter) -> Vec<acacia_ui_api::UIPresentationCommandData>,
) -> Vec<Result<UICommandResultValueData, UICommandError>> {
    let input = batch(write);
    let answer = crate::execute_presentation_message(world, &input, &mut |_| None).expect("the batch decodes");
    let message = acacia_ui_api::UIMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UIDirectResult = message.root().expect("a direct result");
    message
        .list(root.results)
        .expect("results decode")
        .into_iter()
        .map(|result| match result.error.get() {
            Some(error) => Err(error),
            None => Ok(result.value.data().expect("value decodes")),
        })
        .collect()
}

#[test]
fn element_state_is_written_and_read_by_typed_commands() {
    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let switch = element(&world, canvas, "switch");
    let volume = element(&world, canvas, "volume");
    let field = element(&world, canvas, "field");

    let (text, checked, level, typed, hidden) = queue(&mut world, |commands| {
        commands.set_text(caption, "new");
        commands.set_checked(switch, true);
        commands.set_number(volume, 7.0);
        commands.set_text(field, "draft");
        commands.set_hidden(caption, true);
        (
            commands.get_text(caption),
            commands.get_checked(switch),
            commands.get_number(volume),
            commands.get_text(field),
            commands.get_hidden(caption),
        )
    });
    frame(&mut world);

    assert_eq!(served_property_text(&world, text), "new");
    assert_eq!(
        served_property(&world, checked),
        UIPropertyValueData::Boolean(true.into())
    );
    assert_eq!(
        served_property(&world, level),
        UIPropertyValueData::Number(7.0),
        "a slider's value is a number"
    );
    assert_eq!(
        served_property_text(&world, typed),
        "draft",
        "a text field's value is the text it holds"
    );
    assert_eq!(
        served_property(&world, hidden),
        UIPropertyValueData::Boolean(true.into())
    );
}

#[test]
fn a_selection_reads_as_no_value_until_it_holds_one_and_clears_back_to_none() {
    let (mut world, canvas) = world(CONTROLS);
    let menu = element(&world, canvas, "menu");

    let (empty, held, cleared) = queue(&mut world, |commands| {
        let empty = commands.get_selected_key(menu);
        let key = commands.text_key("green");
        commands.set_selected_key(menu, Some(key));
        let held = commands.get_selected_key(menu);
        commands.set_selected_key(menu, None);
        (empty, held, commands.get_selected_key(menu))
    });
    frame(&mut world);

    assert_eq!(
        served(&world, empty),
        UICommandResultValueData::None,
        "nothing selected is served as no value, not refused"
    );
    let UIPropertyValueData::CollectionKey(key) = served_property(&world, held) else {
        panic!("a selected key reads back as a collection key");
    };
    assert_eq!(arena_str(snapshot(&world).arena(), key.text), Some("green"));
    assert_eq!(served(&world, cleared), UICommandResultValueData::None);
}

#[test]
fn scroll_offset_and_read_only_control_properties_honor_their_wire_contracts() {
    let (mut world, canvas) = world(STATEFUL);
    let view = element(&world, canvas, "view");
    let field = element(&world, canvas, "field");
    let px = UILengthPercentage::px;

    let scroll = queue(&mut world, |commands| {
        commands.set_scroll_offset(view, [0.0, 30.0])
    });
    frame(&mut world);
    assert_eq!(served(&world, scroll), UICommandResultValueData::None);

    let wire = direct_results(&mut world, |_| {
        vec![
            acacia_ui_api::UIPresentationCommandData::WriteControlProperty(
                acacia_ui_api::UICommandTargetValue {
                    command: UICommandId::new(1),
                    element: entity_to_u64(field),
                    property: UIPropertyId::READ_ONLY,
                    value: boolean(true),
                },
            ),
            acacia_ui_api::UIPresentationCommandData::WriteControlProperty(
                acacia_ui_api::UICommandTargetValue {
                    command: UICommandId::new(2),
                    element: entity_to_u64(view),
                    property: UIPropertyId::SCROLL_OFFSET,
                    value: offset(px(0.0), UILengthPercentage::percent(50.0)),
                },
            ),
        ]
    });
    assert_eq!(wire[0], Ok(UICommandResultValueData::None));
    assert_eq!(
        wire[1],
        Err(UICommandError::WrongValueKind),
        "a scroll distance is in local pixels; a percentage has no reference"
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).expect("the canvas is mounted");
    let scrolled = state.resolve(&world, view).expect("the handle is live");
    let views = UIWorldViews::new(&world);
    assert_eq!(views.tree(state).scroll_offset(scrolled), [0.0, 30.0]);
    let input = state.resolve(&world, field).expect("the handle is live");
    assert_eq!(state.value_at(&world, input, "readonly").as_deref(), Some("true"));
}

#[test]
fn the_box_and_focus_are_read_by_typed_commands() {
    let (mut world, canvas) = world(GEOMETRY);
    let far = element(&world, canvas, "far");

    let (rect, focus) = queue(&mut world, |commands| {
        (commands.get_element_rect(far), commands.get_focus_within(far))
    });
    frame(&mut world);

    let UIPropertyValueData::Rect(rect) = served_property(&world, rect) else {
        panic!("a box reads back as a rect");
    };
    assert_eq!([rect.x, rect.y], [16.0, 16.0]);
    assert_eq!([rect.width.get(), rect.height.get()], [16.0, 16.0]);
    assert_eq!(
        served_property(&world, focus),
        UIPropertyValueData::Boolean(false.into())
    );
}

#[test]
fn text_ranges_are_written_through_typed_commands_and_never_read() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><head><style>.kw { color: #00ff00; }</style></head><body>"#,
        r#"<input id="field" type="text" value="let x"></input>"#,
        r#"<label id="caption">old</label>"#,
        r#"</body></html>"#,
    ));
    let field = element(&world, canvas, "field");
    let caption = element(&world, canvas, "caption");

    let (written, unknown, off_field) = queue(&mut world, |commands| {
        (
            commands.set_text_ranges(field, &[(0..3, "kw")]),
            commands.set_text_ranges(field, &[(0..3, "missing")]),
            commands.set_text_ranges(caption, &[(0..1, "kw")]),
        )
    });
    frame(&mut world);

    served(&world, written);
    assert_eq!(refused(&world, unknown), UICommandError::WrongValueKind);
    assert_eq!(
        refused(&world, off_field),
        UICommandError::PropertyNotWritable
    );
    let read = direct_results(&mut world, |_| {
        vec![acacia_ui_api::UIPresentationCommandData::ReadControlProperty(
            acacia_ui_api::UICommandTargetProperty {
                command: UICommandId::new(1),
                element: entity_to_u64(field),
                property: UIPropertyId::TEXT_RANGES,
            },
        )]
    });
    assert_eq!(read, vec![Err(UICommandError::PropertyNotReadable)]);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(&world, field).unwrap();
    let views = UIWorldViews::new(&world);
    assert_eq!(
        views
            .tree(state)
            .control_component(node)
            .unwrap()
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
    use acacia_ui_api::{UICommandTargetProperty, UICommandTargetValue, UIPresentationCommandData as Cmd};

    let (mut world, canvas) = world(CONTROLS);
    let caption = element(&world, canvas, "caption");
    let switch = element(&world, canvas, "switch");
    let nothing = UIPropertyId::new(999_999);
    let width = acacia_ui_style::longhand_id("width").expect("width is a canonical longhand");

    let get = |id, element, property| {
        Cmd::ReadControlProperty(UICommandTargetProperty {
            command: UICommandId::new(id),
            element: entity_to_u64(element),
            property,
        })
    };
    let set = |id, element, property, value| {
        Cmd::WriteControlProperty(UICommandTargetValue {
            command: UICommandId::new(id),
            element: entity_to_u64(element),
            property,
            value,
        })
    };
    let clear = |id, element, property| {
        Cmd::ClearControlProperty(UICommandTargetProperty {
            command: UICommandId::new(id),
            element: entity_to_u64(element),
            property,
        })
    };

    let unknown = direct_results(&mut world, |_| {
        vec![
            get(1, caption, nothing),
            set(2, caption, nothing, boolean(true)),
            clear(3, caption, nothing),
            get(4, caption, width),
            set(5, caption, width, number(48.0)),
            clear(6, caption, width),
        ]
    });
    let unreadable = direct_results(&mut world, |_| vec![get(1, caption, UIPropertyId::SCROLL_OFFSET)]);
    let unwritable = direct_results(&mut world, |writer| {
        let class = UIPropertyValue::new(UIPropertyValueData::String(writer.push_str("loud").unwrap()));
        vec![
            set(1, caption, UIPropertyId::FOCUS_WITHIN, boolean(true)),
            set(2, caption, UIPropertyId::CLASS, class),
            set(3, caption, UIPropertyId::STROKE_WIDTH, number(2.0)),
            clear(4, caption, UIPropertyId::RECT),
            clear(5, switch, UIPropertyId::CHECKED),
            set(6, caption, UIPropertyId::CHECKED, boolean(true)),
        ]
    });
    let wrong_kind = direct_results(&mut world, |_| {
        vec![
            set(1, switch, UIPropertyId::CHECKED, number(1.0)),
            get(2, caption, UIPropertyId::CHECKED),
        ]
    });
    let nan = queue(&mut world, |commands| commands.set_number(switch, f64::NAN));
    frame(&mut world);
    let gone = direct_results(&mut world, |_| {
        vec![get(1, Entity::PLACEHOLDER, UIPropertyId::TEXT)]
    });

    for outcome in unknown {
        assert_eq!(outcome, Err(UICommandError::UnknownProperty));
    }
    for outcome in unreadable {
        assert_eq!(outcome, Err(UICommandError::PropertyNotReadable));
    }
    for outcome in unwritable {
        assert_eq!(outcome, Err(UICommandError::PropertyNotWritable));
    }
    for outcome in wrong_kind {
        assert_eq!(outcome, Err(UICommandError::WrongValueKind));
    }
    assert_eq!(refused(&world, nan), UICommandError::WrongValueKind);
    assert_eq!(gone, vec![Err(UICommandError::UnknownElement)]);
}

#[test]
fn a_direct_answer_owns_what_the_property_it_carries_names() {
    let (mut world, canvas) = world(PRESENTED);
    let note = element(&world, canvas, "note");
    let read = batch(|_| {
        vec![acacia_ui_api::UIPresentationCommandData::ReadControlProperty(
            acacia_ui_api::UICommandTargetProperty {
                command: UICommandId::new(1),
                element: entity_to_u64(note),
                property: UIPropertyId::TEXT,
            },
        )]
    });
    let answer = crate::execute_presentation_message(&mut world, &read, &mut |_| None).expect("the batch decodes");
    let message = acacia_ui_api::UIMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UIDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    let UICommandResultValueData::Property(value) = result.value.data().expect("a value decodes")
    else {
        panic!("expected a property value");
    };
    let UIPropertyValueData::String(text) = value.data().expect("a property decodes") else {
        panic!("expected a string");
    };
    assert_eq!(
        message.string(text),
        Ok("old"),
        "the text is in the answer itself, not in the arena the command ran with"
    );
}

#[test]
fn custom_material_properties_resolve_defaults_and_authored_class_parameters() {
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
    wgsl_bytes.extend_from_slice(&acacia_shader::SHADER_ASSET_VERSION.to_le_bytes());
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
            r#"<!DOCTYPE html><html><head><style>"#,
            r#"#card {{ -acacia-material: url("{key}"); width: 40px; height: 40px; "#,
            r#"-acacia-material-tint: rgb(255, 0, 0); }}"#,
            r#"#card.boosted {{ -acacia-material-mix: 0.75; }}"#,
            r#"</style></head><body><div id="card"></div></body></html>"#,
        ),
        key = instance_key,
    );
    let (mut world, canvas) = world(&html);
    world.insert_resource(server);
    let card = element(&world, canvas, "card");
    let read_prop = |world: &World, name: &str| {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.resolve(world, card).unwrap();
        state.material_property_in_world(node, world, name)
    };

    assert_eq!(read_prop(&world, "mix"), Some(Value::Float(0.5)));
    assert_eq!(read_prop(&world, "tint"), Some(Value::Color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0))));
    assert_eq!(read_prop(&world, "uv_scale"), Some(Value::Vec2(glam::Vec2::new(2.0, 3.0))));

    let boost = queue(&mut world, |commands| commands.set_class(card, "boosted", true));
    frame(&mut world);
    assert_eq!(served(&world, boost), UICommandResultValueData::None);
    assert_eq!(read_prop(&world, "mix"), Some(Value::Float(0.75)));

    let unboost = queue(&mut world, |commands| commands.set_class(card, "boosted", false));
    frame(&mut world);
    assert_eq!(served(&world, unboost), UICommandResultValueData::None);
    assert_eq!(read_prop(&world, "mix"), Some(Value::Float(0.5)));
}
