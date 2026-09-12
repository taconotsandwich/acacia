use acacia_node::NodeComponent;

#[derive(NodeComponent)]
#[node_component(key = "discarded", category = Physics, name = "Discarded")]
#[node_component(
    key = "diagnostics.repeated",
    category = Custom(String::from("diagnostics")),
    name = "Repeated",
    display = "Repeated options",
    classification = hidden_serializable,
    dimension = Any
)]
struct Repeated {
    #[node_component(rename = "discarded", default = 1.0)]
    #[node_component(rename = "speed", default = { let base = 2.0; base * 3.0 })]
    #[node_component(attribute = "first", attribute = "second")]
    speed: f32,
    #[node_component(default = String::from("authored"))]
    label: String,
    #[node_component(skip, skip, default = Vec::new())]
    transient: Vec<u8>,
}

fn main() {
    assert_eq!(Repeated::COMPONENT_NAME, "Repeated");
    assert_eq!(Repeated::DESCRIPTOR_KEY, "diagnostics.repeated");
    let defaults = Repeated::default_component_value();
    let decoded = Repeated::decode_component(&defaults).unwrap();
    assert_eq!(decoded.speed, 6.0);
    assert_eq!(decoded.label, "authored");
    assert!(decoded.transient.is_empty());
    assert_eq!(decoded.encode_component(), defaults);
    assert_eq!(Repeated::component_descriptor().fields.len(), 2);
    let _ = Repeated::node_component_registration();
}
