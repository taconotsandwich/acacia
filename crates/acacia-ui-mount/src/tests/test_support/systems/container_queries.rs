// -----------------------------------------------------------------------
// Authored container conditions: a rule written under `@container` reaches an
// element only while the box above it answers, which the layout it feeds is
// what measures.
// -----------------------------------------------------------------------

/// A canvas holding a card of `card_width`, with a `.panel` inside it that is
/// wide while the card is wide enough and narrow otherwise.
pub fn card_canvas(card_width: u32) -> (World, acacia_core::Entity) {
    let html = format!(
        r#"
            <html>
              <head><style>
                #card {{ container-type: inline-size; width: {card_width}px; }}
                .panel {{ height: 10px; width: 30px; }}
                @container (min-width: 400px) {{ .panel {{ width: 90px; }} }}
              </style></head>
              <body><div id="card"><div class="panel"></div></div></body>
            </html>
        "#
    );
    input_canvas(&html, 800, 600)
}

/// The laid-out width of the node `selector` names.
pub fn laid_out_width(world: &World, entity: acacia_core::Entity, selector: &str) -> f32 {
    let node = node_index(world, entity, selector);
    world
        .get_resource::<UIDocumentStore>()
        .unwrap()
        .get(entity)
        .unwrap()
        .layout_rect(world, node)
        .expect("a mounted element is laid out")
        .width()
}

pub fn a_rule_under_a_container_condition_reads_the_box_the_layout_measured() {
    let (world, entity) = card_canvas(500);
    assert_eq!(laid_out_width(&world, entity, ".panel"), 90.0);

    let (world, entity) = card_canvas(300);
    assert_eq!(
        laid_out_width(&world, entity, ".panel"),
        30.0,
        "the rule outside the block is what is left when the box does not answer"
    );
}
