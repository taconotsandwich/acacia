use super::*;

/// A host with a `Lamp` on nodes `a` and `b`: its `bias` is a table that
/// declares no default, which `a` leaves unset and `b` sets.
fn lamp_host() -> EditorFixture {
    let mut depth = acacia_api_desc::field_descriptor!("depth", "Depth", FieldType::F32);
    depth.default_value = Some(acacia_api_desc::DescriptorValue::new(0.5));
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.Lamp").unwrap(),
        "Lamp",
        "Lamp",
        ComponentCategory::Rendering,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "bias",
        "Bias",
        FieldType::Table { fields: vec![depth] },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let lamp = |id: &str, bias: Option<f64>| {
        let mut table = acacia_binary::Table::new();
        if let Some(depth) = bias {
            table.insert("bias".to_string(), stored_bias(depth));
        }
        let mut node = Node::new(id, id.to_uppercase());
        node.components
            .insert("Lamp".to_string(), acacia_binary::Value::Table(table));
        node
    };
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![lamp("a", None), lamp("b", Some(0.25))]);
    EditorFixture::with_session(EditorSession::from_state(state))
}

fn stored_bias(depth: f64) -> acacia_binary::Value {
    acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
        "depth".to_string(),
        acacia_binary::Value::Float(depth),
    )]))
}

fn lamp_request(api: &str) -> EditorHostRequest {
    EditorHostRequest::new(format!("Acacia.Editor.Session.Inspector.{api}"))
        .with_argument("componentType", "acacia.test.Lamp".into())
        .with_argument("path", "bias".into())
}

/// The state of `Lamp.bias` that Inspect reports for `nodes`.
fn inspected_bias(host: &mut EditorFixture, nodes: &[&str]) -> EditorHostValue {
    let inspect = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect").with_argument(
            "nodes",
            EditorHostValue::List(nodes.iter().map(|node| (*node).into()).collect()),
        ),
    );
    assert!(inspect.is_success(), "{inspect:?}");
    let context = inspect.value.expect("Inspect returns a context");
    let lamp = &list_field(&context, "components")[0];
    list_field(lamp, "properties")[0].clone()
}

fn bias_of(host: &EditorFixture, node: usize) -> Option<acacia_binary::Value> {
    host.session.snapshot().nodes[node].components["Lamp"]
        .get("bias")
        .cloned()
}

/// A table that declares no default reads as null while unset, takes a table
/// value, and a null value takes its key away again.
#[test]
fn an_unset_group_reads_as_null_and_a_null_value_clears_it() {
    let mut host = lamp_host();

    let unset = inspected_bias(&mut host, &["a"]);
    assert!(bool_field(object_field_value(&unset, "schema"), "isNullable"));
    assert_eq!(string_field(object_field_value(&unset, "value"), "kind"), "Null");
    assert!(!bool_field(&unset, "hasMultipleValues"));
    let set = inspected_bias(&mut host, &["b"]);
    assert_eq!(string_field(object_field_value(&set, "value"), "kind"), "Table");
    assert!(bool_field(&inspected_bias(&mut host, &["a", "b"]), "hasMultipleValues"));

    let get = host.dispatch(lamp_request("GetValue").with_argument("node", "a".into()));
    assert_eq!(
        string_field(&get.value.expect("GetValue returns a value"), "kind"),
        "Null"
    );

    let depth = object([
        ("kind", "Value".into()),
        ("value", object([("float", EditorHostValue::F64(0.75))])),
    ]);
    let table = object([("kind", "Table".into()), ("fields", object([("depth", depth)]))]);
    let set = host.dispatch(
        lamp_request("SetValue")
            .with_argument("node", "a".into())
            .with_argument("value", table),
    );
    assert!(set.is_success(), "{set:?}");
    assert_eq!(bias_of(&host, 0), Some(stored_bias(0.75)));

    let clear = host.dispatch(
        lamp_request("SetValue")
            .with_argument("nodes", EditorHostValue::List(vec!["a".into(), "b".into()]))
            .with_argument("value", object([("kind", "Null".into())])),
    );
    assert!(clear.is_success(), "{clear:?}");
    assert_eq!((bias_of(&host, 0), bias_of(&host, 1)), (None, None));
    let cleared = inspected_bias(&mut host, &["a", "b"]);
    assert_eq!(string_field(object_field_value(&cleared, "value"), "kind"), "Null");
    assert!(!bool_field(&cleared, "hasMultipleValues"));

    let undo = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Undo.Undo"));
    assert!(undo.is_success(), "{undo:?}");
    assert_eq!(
        (bias_of(&host, 0), bias_of(&host, 1)),
        (Some(stored_bias(0.75)), Some(stored_bias(0.25)))
    );
}
