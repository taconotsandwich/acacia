// -----------------------------------------------------------------------
// Authored container conditions deciding which rules reach which elements
// -----------------------------------------------------------------------

/// A parent that is a query container of `width`, holding one `div.x`.
fn card_and_child() -> TestDom {
    let mut builder = TestDom::multi();
    let card = builder.add_node("div", None, &["card"], None);
    builder.add_node("div", None, &["x"], Some(card));
    builder.build()
}

/// The card at node 0 measured `width` by `height` on the inline axis alone.
struct Card {
    container: ContainerBox,
}

impl Card {
    fn wide(width: f32) -> Self {
        Self {
            container: ContainerBox {
                width,
                height: 100.0,
                kind: ContainerType::InlineSize,
            },
        }
    }
}

impl QueryContainers for Card {
    fn query_container(&self, element: Entity, _name: Option<&str>) -> Option<ContainerBox> {
        // Node 0 is the card; the element inside it is the only one that has
        // a container above it at all.
        (element != ent(0)).then_some(self.container)
    }
}

const RESPONSIVE_CARD: &str = r#"
    .x { width: 100px; }
    @container (min-width: 400px) { .x { width: 200px; } }
"#;

/// The computed style of the child under `css`, with the card `width` wide.
fn in_card(css: &str, width: f32) -> ComputedStyle {
    let dom = card_and_child();
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    let containers = Card::wide(width);
    StyleResolver::resolve(
        &dom,
        ent(1),
        None,
        &[sheet],
        StyleContext {
            media: MediaEnvironment::default(),
            containers: &containers,
            fonts: &(),
        },
    )
}

#[test]
fn a_rule_under_a_container_condition_applies_only_while_the_box_answers_it() {
    assert_eq!(
        in_card(RESPONSIVE_CARD, 400.0).width,
        LengthPercentageAuto::Px(200.0)
    );
    assert_eq!(
        in_card(RESPONSIVE_CARD, 399.0).width,
        LengthPercentageAuto::Px(100.0),
        "the rule outside the block is what is left when the box does not answer"
    );
}

#[test]
fn a_query_with_no_container_above_it_reaches_nothing() {
    // The card itself has no container above it, so the rule that would
    // otherwise match it is not there at all.
    let dom = card_and_child();
    let sheet = crate::parser::parse_stylesheet(
        "@container (min-width: 400px) { .card { width: 200px; } }",
    )
    .unwrap();
    let containers = Card::wide(800.0);
    let style = StyleResolver::resolve(
        &dom,
        ent(0),
        None,
        &[sheet],
        StyleContext {
            media: MediaEnvironment::default(),
            containers: &containers,
            fonts: &(),
        },
    );
    assert_eq!(style.width, LengthPercentageAuto::Auto);
}

#[test]
fn a_rule_is_read_under_every_block_it_stands_inside() {
    let css = r#"
        @media (min-width: 600px) {
            @container (min-width: 400px) { .x { width: 200px; } }
        }
    "#;
    let dom = card_and_child();
    let sheet = crate::parser::parse_stylesheet(css).unwrap();
    let containers = Card::wide(400.0);
    let on = |width: f32| {
        StyleResolver::resolve(
            &dom,
            ent(1),
            None,
            std::slice::from_ref(&sheet),
            StyleContext {
                media: MediaEnvironment {
                    viewport: Viewport {
                        width,
                        height: 600.0,
                    },
                    ..Default::default()
                },
                containers: &containers,
                fonts: &(),
            },
        )
        .width
    };
    assert_eq!(on(800.0), LengthPercentageAuto::Px(200.0));
    assert_eq!(
        on(400.0),
        LengthPercentageAuto::Auto,
        "the surface has to answer as well as the box"
    );
}

#[test]
fn only_the_elements_whose_answer_changed_are_read_again() {
    let dom = card_and_child();
    let sheet = crate::parser::parse_stylesheet(RESPONSIVE_CARD).unwrap();
    let sheets = [sheet];

    let readers = |before: f32, after: f32| {
        container_flip_readers(
            &dom,
            (0..2).map(ent),
            &sheets,
            MediaEnvironment::default(),
            &Card::wide(before),
            &Card::wide(after),
        )
    };
    assert_eq!(readers(399.0, 400.0), vec![ent(1)], "the rule started applying");
    assert_eq!(readers(400.0, 399.0), vec![ent(1)], "and stopped again");
    assert!(
        readers(400.0, 800.0).is_empty(),
        "a box that moved without changing an answer is read again by nobody"
    );
    assert!(
        readers(100.0, 399.0).is_empty(),
        "and neither is one that stayed on the same side of the bound"
    );
}
