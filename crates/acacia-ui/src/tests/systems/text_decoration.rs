// What `text-decoration` paints: which rules a style asks for, how wide and
// thick they are, and where they land in the draw list.

/// Paint one canvas holding a single red 16px `div` carrying `text` under
/// `css`, and return the painted world with the canvas entity.
fn painted_decoration(css: &str, text: &str) -> (World, acacia_core::Entity) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "div {{ display: flex; color: #ff0000; font-size: 16px; line-height: 20px; {} }}",
            "</style>",
            "<div id=\"t\">{}</div>"
        ),
        css, text
    );
    let (mut world, entity) = input_canvas(&html, 640, 320);
    ui_paint_system(&mut world);
    (world, entity)
}

/// Every rect the canvas painted, in draw order. A document with no background
/// and no border paints nothing else, so these are exactly the rules.
fn painted_rules(world: &World) -> Vec<acacia_ui_paint::UiRectInstance> {
    world.resource::<UiDrawList>().rect_instances.clone()
}

/// The decoration runs the shaper placed on the first line of `selector`'s
/// text.
fn shaped_runs(
    world: &World,
    entity: acacia_core::Entity,
    selector: &str,
) -> Vec<acacia_ui_text::DecorationRun> {
    let element = node_index(world, entity, selector);
    let store = world.resource::<UiDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");
    let text_node = state.dom.node(element).children[0];
    state
        .shaped_text
        .get(&text_node)
        .unwrap_or_else(|| panic!("{selector} should be shaped"))
        .lines[0]
        .decorations
        .clone()
}

/// `none` is the initial value, so text nobody decorated draws no rule even
/// though every shaped line carries the placement for one.
#[test]
fn undecorated_text_paints_no_rule() {
    let (world, entity) = painted_decoration("", "Handgloves");

    assert!(
        !shaped_runs(&world, entity, "#t").is_empty(),
        "the shape should still know where a rule would go"
    );
    assert!(
        painted_rules(&world).is_empty(),
        "nothing asked for a rule, so none should be painted"
    );
}

/// The three rules mark one run of glyphs each, and the font decides how they
/// stack: the overline at the ascender, the strike across the text, the
/// underline below it.
#[test]
fn the_three_rules_stack_the_way_the_font_states() {
    let (world, entity) = painted_decoration(
        "text-decoration: underline overline line-through;",
        "Handgloves",
    );
    let rules = painted_rules(&world);
    assert_eq!(rules.len(), 3, "three rules were asked for: {rules:?}");

    let runs = shaped_runs(&world, entity, "#t");
    assert_eq!(
        runs.len(),
        1,
        "one face shaped the line, so it draws one run"
    );
    for rule in &rules {
        assert!(
            (rule.size[0] - runs[0].width).abs() <= 0.01,
            "a rule spans the run it marks, got {} for a {} run",
            rule.size[0],
            runs[0].width
        );
        assert_eq!(
            rule.position[0], rules[0].position[0],
            "the three rules start where their run does"
        );
    }

    // Emission order: the underline and the overline go in behind the glyphs,
    // the line-through over them.
    let (underline, overline, line_through) = (
        rules[0].position[1],
        rules[1].position[1],
        rules[2].position[1],
    );
    assert!(
        overline < line_through,
        "the overline sits at the ascender, above the strike: {overline} vs {line_through}"
    );
    assert!(
        line_through < underline,
        "the strike crosses the text, above the underline: {line_through} vs {underline}"
    );
}

/// An unauthored rule takes the colour of the text it marks and the thickness
/// its font states; an authored colour and thickness replace both.
#[test]
fn an_authored_colour_and_thickness_replace_the_ones_the_font_states() {
    let (from_font, _) = painted_decoration("text-decoration: underline;", "Handgloves");
    let (authored, _) = painted_decoration("text-decoration: underline 4px #00ff00;", "Handgloves");
    let from_font = painted_rules(&from_font);
    let authored = painted_rules(&authored);

    assert_eq!(from_font.len(), 1, "one rule: {from_font:?}");
    assert_eq!(authored.len(), 1, "one rule: {authored:?}");
    assert_eq!(
        from_font[0].color,
        [1.0, 0.0, 0.0, 1.0],
        "an unauthored rule is drawn in `currentcolor`"
    );
    assert!(
        from_font[0].size[1] > 0.0 && (from_font[0].size[1] - 4.0).abs() > 0.01,
        "the font should state a thickness of its own, got {}",
        from_font[0].size[1]
    );
    assert_eq!(
        authored[0].color,
        [0.0, 1.0, 0.0, 1.0],
        "the authored colour should replace the text colour"
    );
    assert_eq!(
        authored[0].size[1], 4.0,
        "the authored thickness should replace the font's"
    );
    assert_eq!(
        authored[0].position[0], from_font[0].position[0],
        "the thickness changes the rule, not where it starts"
    );
}

/// CSS Text Decoration paints `line-through` over the glyphs it strikes and
/// `underline` behind them, so the two rules batch on either side of the text.
#[test]
fn an_underline_batches_before_the_text_and_a_line_through_after_it() {
    let (world, _) = painted_decoration("text-decoration: underline line-through;", "Handgloves");
    let batches = &world.resource::<UiDrawList>().batches;

    let text = batches
        .iter()
        .position(|batch| batch.kind == BatchKind::Text)
        .expect("the glyphs should be batched");
    assert!(
        batches[..text]
            .iter()
            .any(|batch| batch.kind == BatchKind::Rect),
        "the underline goes behind the glyphs: {batches:?}"
    );
    assert!(
        batches[text + 1..]
            .iter()
            .any(|batch| batch.kind == BatchKind::Rect),
        "the line-through goes over the glyphs: {batches:?}"
    );
}

/// A rule authored on a block is drawn across the text of the inlines inside
/// it: each run paints its own stretch of the one rule, on one line.
#[test]
fn a_rule_authored_on_a_block_covers_the_inlines_in_it() {
    let (world, _) = painted_decoration("text-decoration: underline;", "aa<span>bb</span>cc");
    let rules = painted_rules(&world);

    assert_eq!(
        rules.len(),
        3,
        "each run of the paragraph should draw its stretch: {rules:?}"
    );
    for rule in &rules {
        assert_eq!(
            rule.position[1], rules[0].position[1],
            "one line, one underline: {rules:?}"
        );
        assert!(rule.size[0] > 0.0, "a rule spans the run it marks");
    }

    let mut spans: Vec<[f32; 2]> = rules
        .iter()
        .map(|rule| [rule.position[0], rule.position[0] + rule.size[0]])
        .collect();
    spans.sort_by(|left, right| left[0].total_cmp(&right[0]));
    for pair in spans.windows(2) {
        assert!(
            (pair[1][0] - pair[0][1]).abs() <= 0.01,
            "the stretches should meet rather than overlap or gap: {spans:?}"
        );
    }
}
