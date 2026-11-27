// -----------------------------------------------------------------------
// Authored container conditions: a rule written under `@container` reaches an
// element only while the box above it answers, which the layout it feeds is
// what measures.
// -----------------------------------------------------------------------

/// A canvas holding a card of `card_width`, with a `.panel` inside it that is
/// wide while the card is wide enough and narrow otherwise.
fn card_canvas(card_width: u32) -> (World, acacia_core::Entity) {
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
fn laid_out_width(world: &World, entity: acacia_core::Entity, selector: &str) -> f32 {
    let node = node_index(world, entity, selector);
    world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(entity)
        .unwrap()
        .layout_rect(node)
        .expect("a mounted element is laid out")
        .width
}

#[test]
pub(super) fn a_rule_under_a_container_condition_reads_the_box_the_layout_measured() {
    let (world, entity) = card_canvas(500);
    assert_eq!(laid_out_width(&world, entity, ".panel"), 90.0);

    let (world, entity) = card_canvas(300);
    assert_eq!(
        laid_out_width(&world, entity, ".panel"),
        30.0,
        "the rule outside the block is what is left when the box does not answer"
    );
}

#[test]
fn a_query_reads_the_space_a_child_is_sized_against() {
    // The box a query measures is the content box: a padded card that fits a
    // 400px child is not a 400px container.
    let html = r#"
        <html>
          <head><style>
            #card {
              container-type: inline-size;
              box-sizing: border-box;
              width: 420px;
              padding-left: 30px;
            }
            .panel { height: 10px; width: 30px; }
            @container (min-width: 400px) { .panel { width: 90px; } }
          </style></head>
          <body><div id="card"><div class="panel"></div></div></body>
        </html>
    "#;
    let (world, entity) = input_canvas(html, 800, 600);
    assert_eq!(laid_out_width(&world, entity, ".panel"), 30.0);
}

#[test]
fn a_box_that_says_nothing_is_not_a_container_and_the_query_reads_past_it() {
    let html = r#"
        <html>
          <head><style>
            #outer { container-type: inline-size; width: 500px; }
            #inner { width: 100px; }
            .panel { height: 10px; width: 30px; }
            @container (min-width: 400px) { .panel { width: 90px; } }
          </style></head>
          <body><div id="outer"><div id="inner"><div class="panel"></div></div></div></body>
        </html>
    "#;
    let (world, entity) = input_canvas(html, 800, 600);
    assert_eq!(
        laid_out_width(&world, entity, ".panel"),
        90.0,
        "the nearest box that is a container is the one that answers"
    );
}

#[test]
fn a_named_query_reads_the_container_it_names() {
    let html = r#"
        <html>
          <head><style>
            #outer { container-type: inline-size; container-name: page; width: 500px; }
            #inner { container-type: inline-size; width: 100px; }
            .panel { height: 10px; width: 30px; }
            @container page (min-width: 400px) { .panel { width: 90px; } }
            @container (min-width: 400px) { .panel { height: 20px; } }
          </style></head>
          <body><div id="outer"><div id="inner"><div class="panel"></div></div></div></body>
        </html>
    "#;
    let (world, entity) = input_canvas(html, 800, 600);
    assert_eq!(
        laid_out_width(&world, entity, ".panel"),
        90.0,
        "a named query passes the nearer container to reach the one it named"
    );
    let node = node_index(&world, entity, ".panel");
    let height = world
        .get_resource::<UiDocumentStore>()
        .unwrap()
        .get(entity)
        .unwrap()
        .layout_rect(node)
        .unwrap()
        .height;
    assert_eq!(
        height, 10.0,
        "an unnamed query stops at the nearest container, which does not answer"
    );
}

#[test]
fn a_query_answered_by_a_box_it_resizes_is_reported_rather_than_looped_on() {
    // The rule the query selects makes the card too narrow to select it, and
    // the narrow card makes it wide again. There is no answer to settle on,
    // so the pass stops with the last one rather than running forever.
    let html = r#"
        <html>
          <head><style>
            #card { container-type: inline-size; }
            .panel { height: 10px; width: 500px; }
            @container (min-width: 400px) { .panel { width: 100px; } }
          </style></head>
          <body><div id="card"><div class="panel"></div></div></body>
        </html>
    "#;
    let (world, entity) = input_canvas(html, 800, 600);
    let width = laid_out_width(&world, entity, ".panel");
    assert!(
        width == 100.0 || width == 500.0,
        "the layout stops on one of the two answers, not somewhere else: {width}"
    );
}
