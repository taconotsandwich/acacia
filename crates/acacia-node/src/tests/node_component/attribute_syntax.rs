use acacia_api_desc::{ComponentCategory, DescriptorKey, FieldId};
use acacia_binary::{Table, Value};

use super::descriptor_report;
use crate::NodeComponent;

#[derive(Debug, PartialEq, crate::NodeComponent)]
#[node_component(key = "discarded", category = Core, name = "Discarded")]
#[node_component(
    key = "acacia.test.AttributeSyntax",
    category = Custom("terrain".to_string()),
    name = "AttributeSyntax"
)]
struct AttributeSyntax {
    #[node_component(rename = "Discarded", default = 1, attribute = "First")]
    #[node_component(rename = "Count", default = { 2 + 3 }, attribute = "Second")]
    #[node_component(attribute = "First")]
    r#type: u32,
    #[node_component(default = String::from("literal"))]
    label: String,
    #[node_component(skip, skip, default = "not Rust syntax!")]
    runtime: &'static str,
}

#[test]
fn repeated_annotations_preserve_descriptor_identity_and_marker_order() {
    let descriptor = AttributeSyntax::component_descriptor();
    let key = DescriptorKey::new("acacia.test.AttributeSyntax").unwrap();
    assert_eq!(descriptor.id, key.descriptor_id());
    assert_eq!(descriptor.key, key);
    assert_eq!(descriptor.name, "AttributeSyntax");
    assert_eq!(
        descriptor.category,
        ComponentCategory::Custom("terrain".into())
    );
    assert_eq!(
        descriptor
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect::<Vec<_>>(),
        ["Count", "label"]
    );
    assert_eq!(
        descriptor.fields[0]
            .attributes
            .iter()
            .map(|attribute| attribute.name.as_str())
            .collect::<Vec<_>>(),
        ["First", "Second", "First"]
    );
    let report = descriptor_report(&descriptor);
    for field in ["Count", "label"] {
        assert!(report.contains(&FieldId::from_component_field(&key, field).to_string()));
    }
}

#[test]
fn repeated_defaults_and_literal_expressions_reach_both_codecs_unchanged() {
    let value = AttributeSyntax::decode_component(&Value::Table(Table::new())).unwrap();
    assert_eq!(value.r#type, 5);
    assert_eq!(value.label, "literal");
    assert_eq!(value.runtime, "not Rust syntax!");
    let encoded = value.encode_component();
    assert_eq!(encoded, AttributeSyntax::default_component_value());
    assert_eq!(AttributeSyntax::decode_component(&encoded).unwrap(), value);
    let table = encoded.as_table().unwrap();
    assert_eq!(table.get("Count"), Some(&Value::Integer(5)));
    assert_eq!(table.get("label"), Some(&Value::String("literal".into())));
    assert_eq!(table.len(), 2);
}
