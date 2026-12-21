use acacia_binary::typed_payload;
use acacia_core::Entity;
use acacia_ui_style::{
    ContainerBox, ContainerCondition, ContainerType, MediaCondition, MediaEnvironment, MediaFacts, QueryContainers,
    Viewport, parse_container_condition, parse_media_condition,
};

use super::{CompiledUIDocument, parts};
use crate::compiled::CompiledStyleRule;

struct BoxQuery(ContainerBox);
impl QueryContainers for BoxQuery {
    fn query_container(&self, _: Entity, name: Option<&str>) -> Option<ContainerBox> {
        (name == Some("card")).then_some(self.0)
    }
}

#[test]
fn compiled_conditions_preserve_evaluation_and_dependencies() {
    let mut parts = parts();
    parts.rules.push(CompiledStyleRule {
        selector: acacia_ui_style::parse_selector_list("body").unwrap().remove(0),
        order: 0,
        condition: Some(
            parse_media_condition(
                "(min-width: 600px) and ((prefers-reduced-motion: reduce) or (min-resolution: 2dppx))",
            )
            .unwrap(),
        ),
        containers: vec![parse_container_condition("card (min-height: 200px)").unwrap()],
        layer: Vec::new(),
        declarations: Vec::new(),
    });
    let document = CompiledUIDocument::new(parts).unwrap();
    let loaded = CompiledUIDocument::from_bytes(&document.to_bytes()).unwrap();
    assert_eq!(loaded, document);
    let media = loaded.rules()[0].condition.as_ref().unwrap();
    assert_eq!(
        media.facts(),
        MediaFacts::VIEWPORT_WIDTH | MediaFacts::REDUCED_MOTION | MediaFacts::RESOLUTION
    );
    let mut environment = MediaEnvironment {
        viewport: Viewport {
            width: 800.0,
            height: 600.0,
        },
        ..Default::default()
    };
    assert!(!media.matches(environment));
    environment.reduced_motion = true;
    assert!(media.matches(environment));
    environment.viewport.width = 500.0;
    assert!(!media.matches(environment));
    let container = &loaded.rules()[0].containers[0];
    let mut boxes = BoxQuery(ContainerBox {
        width: 400.0,
        height: 300.0,
        kind: ContainerType::Size,
    });
    assert!(container.matches(&boxes, Entity::new(0, 1)));
    boxes.0.kind = ContainerType::InlineSize;
    assert!(
        !container.matches(&boxes, Entity::new(0, 1)),
        "deserialization must restore block-axis dependencies"
    );
}

#[test]
fn condition_loading_rejects_invalid_numeric_bounds() {
    let condition = parse_media_condition("(min-width: 600px)").unwrap();
    let bytes = typed_payload::encode("condition", &condition).unwrap();
    assert!(bytes.ends_with(&600.0_f32.to_le_bytes()));
    for invalid in [-1.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut malformed = bytes.clone();
        let offset = malformed.len() - 4;
        malformed[offset..].copy_from_slice(&invalid.to_le_bytes());
        assert!(typed_payload::decode::<MediaCondition>("condition", &malformed).is_err());
    }
}

#[test]
fn container_loading_rejects_non_size_features_and_reserved_names() {
    for source in [
        "(pointer: fine)",
        "not (prefers-reduced-motion: reduce)",
        "(min-resolution: 2dppx)",
    ] {
        let condition = parse_media_condition(source).unwrap();
        let bytes = typed_payload::encode("condition", &(Some("card"), condition)).unwrap();
        assert!(typed_payload::decode::<ContainerCondition>("condition", &bytes).is_err());
    }
    for name in ["", "none", "NOT"] {
        let condition = parse_media_condition("(min-width: 100px)").unwrap();
        let bytes = typed_payload::encode("condition", &(Some(name), condition)).unwrap();
        assert!(typed_payload::decode::<ContainerCondition>("condition", &bytes).is_err());
    }
}
