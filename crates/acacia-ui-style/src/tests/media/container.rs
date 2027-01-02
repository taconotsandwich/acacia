// -----------------------------------------------------------------------
// `@container`: the same questions, asked of a box inside the document
// -----------------------------------------------------------------------

use acacia_core::engine::EntityBits;
use crate::media::container::{ContainerBox, ContainerCondition, QueryContainers};
use crate::parser::parse_container_condition;
use crate::property::ContainerType;
use acacia_core::Entity;

const NODE0: Entity = Entity::PLACEHOLDER;

/// The container condition `css` states, which these tests expect to read.
fn container(css: &str) -> ContainerCondition {
    parse_container_condition(css).unwrap_or_else(|error| panic!("`{css}` must read: {error}"))
}

/// One container of `kind`, `width` by `height`, answering to `name`, that
/// every element in the document is inside of.
struct OneContainer {
    name: Option<&'static str>,
    container: ContainerBox,
}

impl OneContainer {
    fn sized(kind: ContainerType, width: f32, height: f32) -> Self {
        Self {
            name: None,
            container: ContainerBox {
                width,
                height,
                kind,
            },
        }
    }

    fn named(mut self, name: &'static str) -> Self {
        self.name = Some(name);
        self
    }
}

impl QueryContainers for OneContainer {
    fn query_container(&self, _element: Entity, name: Option<&str>) -> Option<ContainerBox> {
        match name {
            Some(asked) if Some(asked) != self.name => None,
            _ => Some(self.container),
        }
    }
}

#[test]
fn a_size_question_is_answered_by_the_container_box() {
    let condition = container("(min-width: 400px)");
    let containers = OneContainer::sized(ContainerType::InlineSize, 400.0, 100.0);
    assert!(condition.matches(&containers, NODE0));

    let narrow = OneContainer::sized(ContainerType::InlineSize, 399.0, 100.0);
    assert!(!condition.matches(&narrow, NODE0));
}

#[test]
fn a_question_no_box_above_answers_is_not_a_yes() {
    // A query written where nothing is a container reaches nothing: there is
    // no size to compare against, and no size is not a small one.
    assert!(!container("(min-width: 400px)").matches(&(), NODE0));
    assert!(!container("(max-width: 400px)").matches(&(), NODE0));
}

#[test]
fn an_inline_size_container_refuses_a_question_about_its_block_axis() {
    // The block size of an `inline-size` container is decided by what it
    // holds, so an answer about it would be an answer about the rules the
    // answer selects.
    let asks_height = container("(min-height: 50px)");
    let inline = OneContainer::sized(ContainerType::InlineSize, 400.0, 100.0);
    assert!(!asks_height.matches(&inline, NODE0));

    let both = OneContainer::sized(ContainerType::Size, 400.0, 100.0);
    assert!(asks_height.matches(&both, NODE0));
}

#[test]
fn a_named_query_reads_the_container_that_answers_to_the_name() {
    let condition = container("card (min-width: 400px)");
    let card = OneContainer::sized(ContainerType::InlineSize, 400.0, 100.0).named("card");
    assert!(condition.matches(&card, NODE0));

    let sidebar = OneContainer::sized(ContainerType::InlineSize, 400.0, 100.0).named("sidebar");
    assert!(
        !condition.matches(&sidebar, NODE0),
        "a container of another name is not the one the query asked for"
    );

    let unnamed = OneContainer::sized(ContainerType::InlineSize, 400.0, 100.0);
    assert!(
        container("(min-width: 400px)").matches(&unnamed, NODE0),
        "a query that names nothing takes the nearest container"
    );
}

#[test]
fn an_axis_question_names_the_axis_the_box_is_measured_on() {
    // CSS names a container's own axes `inline-size` and `block-size`; every
    // box here is laid out with its inline axis horizontal, so those are the
    // same two questions `width` and `height` ask.
    let inline = container("(min-inline-size: 400px)");
    assert_eq!(inline.to_string(), "(min-width: 400px)");
    assert_eq!(
        container("(max-block-size: 90px)").to_string(),
        "(max-height: 90px)"
    );

    let wide = OneContainer::sized(ContainerType::InlineSize, 400.0, 100.0);
    assert!(inline.matches(&wide, NODE0));
}

#[test]
fn a_container_condition_writes_itself_back_as_the_text_it_reads() {
    for written in [
        "(min-width: 400px)",
        "((min-width: 400px) and (max-width: 900px))",
        "(not (min-width: 400px))",
        "card (min-width: 400px)",
        "sidebar ((min-width: 400px) or (min-height: 200px))",
    ] {
        assert_eq!(container(written).to_string(), written);
    }
}

#[test]
fn a_container_query_asks_about_size_and_nothing_else() {
    for written in [
        // The surface is what points, hovers and has a pixel density; a box
        // inside the document answers for none of it.
        "(pointer: fine)",
        "(hover: hover)",
        "(min-resolution: 2dppx)",
        "(prefers-reduced-motion: reduce)",
        // A media type is a fact about the surface as well.
        "screen and (min-width: 400px)",
        // Nor is a name one of the words a query is written with.
        "and (min-width: 400px)",
        "none (min-width: 400px)",
        "card",
        "",
    ] {
        assert!(
            parse_container_condition(written).is_err(),
            "`{written}` states no container query this runtime can answer"
        );
    }
}

#[test]
fn a_negated_query_is_a_query_and_not_a_container_called_not() {
    let condition = container("not (min-width: 400px)");
    let wide = OneContainer::sized(ContainerType::InlineSize, 400.0, 100.0);
    assert!(!condition.matches(&wide, NODE0));

    let narrow = OneContainer::sized(ContainerType::InlineSize, 399.0, 100.0);
    assert!(condition.matches(&narrow, NODE0));
    assert_eq!(
        condition.to_string(),
        "(not (min-width: 400px))",
        "a condition writes itself back with the parentheses it is read inside"
    );
}

#[test]
fn a_surface_query_does_not_name_a_container_axis() {
    // `inline-size` is a question about a box, and the surface is not one.
    assert!(parse_media_condition("(min-inline-size: 400px)").is_err());
    assert!(parse_media_condition("(block-size: 400px)").is_err());
    // And container queries cannot read surface preferences like color scheme.
    assert!(parse_container_condition("(prefers-color-scheme: dark)").is_err());
}

#[test]
fn a_container_query_accepts_level_4_ranges() {
    let range = container("(300px <= inline-size < 600px)");
    assert!(!range.matches(&OneContainer::sized(ContainerType::InlineSize, 299.0, 100.0), NODE0));
    assert!(range.matches(&OneContainer::sized(ContainerType::InlineSize, 300.0, 100.0), NODE0));
    assert!(!range.matches(&OneContainer::sized(ContainerType::InlineSize, 600.0, 100.0), NODE0));
    assert_eq!(container(&range.to_string()), range);
}
