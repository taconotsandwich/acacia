// -----------------------------------------------------------------------
// Control properties: typed DOM access and boundary validation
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

const NOTE_DOC: &str = r#"<!DOCTYPE html><html><body><label id="note">old</label></body></html>"#;

#[test]
fn element_state_is_written_and_read_by_dom_accessors() {
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        let caption = doc.get_element_by_id("caption").unwrap();
        let switch = doc.get_element_by_id("switch").unwrap();
        let volume = doc.get_element_by_id("volume").unwrap();
        let field = doc.get_element_by_id("field").unwrap();

        assert_eq!(caption.set_text_content("new"), Ok(true));
        assert_eq!(switch.set_checked(true), Ok(true));
        assert_eq!(volume.set_value_as_number(Some(7.0)), Ok(true));
        assert_eq!(field.set_value("draft"), Ok(true));
        assert_eq!(caption.set_hidden(true), Ok(true));

        assert_eq!(caption.text_content(), "new");
        assert!(switch.checked());
        assert_eq!(
            volume.value_as_number(),
            Some(7.0),
            "a slider's valueAsNumber is its number"
        );
        assert_eq!(element_number(&volume), Ok(7.0));
        assert_eq!(field.value(), "draft", "a text field's value is the text it holds");
        assert!(caption.hidden());
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert_eq!(doc.get_element_by_id("caption").unwrap().text_content(), "new");
    assert!(doc.get_element_by_id("switch").unwrap().checked());
    assert_eq!(doc.get_element_by_id("volume").unwrap().value_as_number(), Some(7.0));
    assert_eq!(doc.get_element_by_id("field").unwrap().value(), "draft");
    assert!(doc.get_element_by_id("caption").unwrap().hidden());
}

#[test]
fn a_selection_reads_as_no_value_until_it_holds_one_and_clears_back_to_none() {
    let (mut world, canvas) = world(CONTROLS);
    let doc = document_from_world(&mut world, canvas);
    let menu = doc.get_element_by_id("menu").unwrap();

    assert_eq!(
        menu.selected_key(),
        None,
        "nothing selected reads as None, not a refusal"
    );
    let key = UICollectionKey::Text("green".into());
    assert_eq!(menu.set_selected_key(Some(&key)), Ok(true));
    assert_eq!(menu.selected_key(), Some(key));
    assert_eq!(menu.set_selected_key(None), Ok(true));
    assert_eq!(menu.selected_key(), None);
}

#[test]
fn scroll_offset_and_read_only_control_properties_honor_their_contracts() {
    let (mut world, canvas) = world(STATEFUL);

    {
        let doc = document_from_world(&mut world, canvas);
        let view = doc.get_element_by_id("view").unwrap();
        let field = doc.get_element_by_id("field").unwrap();

        assert_eq!(view.set_scroll_offset(Vector2::new(0.0, 30.0)), Ok(true));
        assert_eq!(field.set_read_only(true), Ok(true));
        assert_eq!(
            view.set_scroll_offset(Vector2::new(0.0, f32::NAN)),
            Err(UICommandError::WrongValueKind),
            "a non-finite scroll distance is refused"
        );
        assert_eq!(view.scroll_offset(), Vector2::new(0.0, 30.0));
        assert!(field.read_only());
        assert_eq!(field.get_attribute("readonly").as_deref(), Some(""));
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    assert_eq!(
        doc.get_element_by_id("view").unwrap().scroll_offset(),
        Vector2::new(0.0, 30.0)
    );
    assert!(doc.get_element_by_id("field").unwrap().read_only());
}

#[test]
fn the_box_and_focus_are_read_by_dom_accessors() {
    let (mut world, canvas) = world(GEOMETRY);
    let doc = document_from_world(&mut world, canvas);
    let far = doc.get_element_by_id("far").unwrap();

    let rect = far.get_bounding_client_rect();
    assert_eq!([rect.x, rect.y], [16.0, 16.0]);
    assert_eq!([rect.width, rect.height], [16.0, 16.0]);
    assert!(!element_focus_within(&far));
}

#[test]
fn text_ranges_are_written_and_validated_through_the_document() {
    let (mut world, canvas) = world(concat!(
        r#"<!DOCTYPE html><html><head><style>.kw { color: #00ff00; }</style></head><body>"#,
        r#"<input id="field" type="text" value="let x"></input>"#,
        r#"<label id="caption">old</label>"#,
        r#"</body></html>"#,
    ));

    let field_entity = {
        let doc = document_from_world(&mut world, canvas);
        let field = doc.get_element_by_id("field").unwrap();
        let caption = doc.get_element_by_id("caption").unwrap();
        assert_eq!(field.set_text_ranges(&[UITextRange::new(0, 3, "kw")]), Ok(true));
        assert_eq!(
            field.set_text_ranges(&[UITextRange::new(0, 3, "missing")]),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(
            caption.set_text_ranges(&[UITextRange::new(0, 1, "kw")]),
            Err(UICommandError::PropertyNotWritable)
        );
        field.entity()
    };
    frame(&mut world);

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(&world, field_entity).unwrap();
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
    let (mut world, canvas) = world(CONTROLS);

    {
        let doc = document_from_world(&mut world, canvas);
        let caption = doc.get_element_by_id("caption").unwrap();
        let volume = doc.get_element_by_id("volume").unwrap();
        let group = doc.get_element_by_id("group").unwrap();

        for outcome in [
            caption.set_checked(true),
            set_element_number(&caption, 2.0),
            caption.set_value_as_number(Some(2.0)),
            caption.focus(),
            caption.set_selected_index(Some(0)),
        ] {
            assert_eq!(outcome, Err(UICommandError::PropertyNotWritable));
        }

        assert_eq!(element_number(&caption), Err(UICommandError::WrongValueKind));
        assert_eq!(
            set_element_number(&volume, f64::NAN),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(
            volume.set_value_as_number(Some(f64::NAN)),
            Err(UICommandError::WrongValueKind)
        );
        assert_eq!(caption.set_value("not-a-number"), Err(UICommandError::WrongValueKind));
        assert_eq!(
            caption.set_scroll_offset(Vector2::new(f32::INFINITY, 0.0)),
            Err(UICommandError::WrongValueKind)
        );

        assert_eq!(
            group.set_text_content("replace children"),
            Err(UICommandError::TopologyMutation)
        );
        assert!(doc.get_element(Entity::PLACEHOLDER).is_none());
    }

    assert_eq!(
        document_from_world(&mut world, Entity::PLACEHOLDER).clear_focus(),
        Err(UICommandError::UnknownElement)
    );
}

#[test]
fn dom_reads_return_owned_strings_after_document_drop() {
    let (mut world, canvas) = world(NOTE_DOC);
    let owned_text = {
        let doc = document_from_world(&mut world, canvas);
        doc.get_element_by_id("note").unwrap().text_content()
    };
    {
        let doc = document_from_world(&mut world, canvas);
        doc.get_element_by_id("note")
            .unwrap()
            .set_text_content("updated")
            .unwrap();
    }
    assert_eq!(
        owned_text, "old",
        "the text returned by a DOM read is owned independently of subsequent writes"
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
        schema: acacia_render::material::MATERIAL_SHADER_SCHEMA,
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
                Value::Vec2(Vector2::new(2.0, 3.0)),
            ),
        ],
        samplers: Vec::new(),
        render: acacia_render::material::MaterialShaderRender::Passes { passes: Vec::new() },
    };
    let instance = acacia_render::engine::material_instance_from_data(acacia_render::engine::MaterialInstanceData {
        surface: None,
        shader: AssetRef::new(shader_id),
        shader_descriptor_digest: [3; 32],
        value_digest: [4; 32],
        uniform_words: vec![
            0.5f32.to_bits(),
            0,
            0,
            0,
            1.0f32.to_bits(),
            1.0f32.to_bits(),
            1.0f32.to_bits(),
            1.0f32.to_bits(),
            2.0f32.to_bits(),
            3.0f32.to_bits(),
            0,
            0,
        ],
        textures: Vec::new(),
    });

    let shader_val = acacia_binary::to_value(&shader).unwrap();
    let instance_val = acacia_binary::to_value(&instance).unwrap();
    let shader_bytes = acacia_binary::binary_value::encode(&shader_val).expect("encodes shader");
    let instance_bytes = acacia_binary::binary_value::encode(&instance_val).expect("encodes instance");

    let mut catalog = DevelopmentCatalog::new();
    catalog.register(wgsl_id, acacia_shader::Shader::TYPE_NAME, "fx.shader", None);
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
    assert!(
        inst_handle.get().is_some(),
        "instance error: {:?}",
        acacia_loader::engine::handle_error(&inst_handle)
    );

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
    assert_eq!(
        read_prop(&world, "tint"),
        Some(Value::Color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)))
    );
    assert_eq!(
        read_prop(&world, "uv_scale"),
        Some(Value::Vec2(Vector2::new(2.0, 3.0)))
    );

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("card")
            .unwrap()
            .class_list()
            .add("boosted"),
        Ok(true)
    );
    frame(&mut world);
    assert_eq!(read_prop(&world, "mix"), Some(Value::Float(0.75)));

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("card")
            .unwrap()
            .class_list()
            .remove("boosted"),
        Ok(true)
    );
    frame(&mut world);
    assert_eq!(read_prop(&world, "mix"), Some(Value::Float(0.5)));
}
