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
            "div {{ display: block; color: #ff0000; font-size: 16px; line-height: 20px; {} }}",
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
fn painted_rules(world: &World) -> Vec<acacia_ui_paint::UIRectInstance> {
    world.resource::<UIDrawList>().rect_instances.clone()
}

/// The decoration runs the shaper placed on the first line of `selector`'s
/// text.
fn shaped_runs(
    world: &World,
    entity: acacia_core::Entity,
    selector: &str,
) -> Vec<acacia_text::DecorationRun> {
    let element = node_index(world, entity, selector);
    let store = world.resource::<UIDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    let text_node = tree.children(element)[0];
    tree.shaped_text(text_node)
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
    let batches = &world.resource::<UIDrawList>().batches;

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

/// The rules one `style` paints under `underline`, at an authored 2px
/// thickness so the pattern each style repeats is measured in a known unit,
/// ordered the way they run along the text.
fn rules_in_style(style: &str) -> Vec<acacia_ui_paint::UIRectInstance> {
    let (world, _) = painted_decoration(
        &format!("text-decoration: underline {style} 2px;"),
        "Handgloves",
    );
    let mut rules = painted_rules(&world);
    rules.sort_by(|left, right| left.position[0].total_cmp(&right.position[0]));
    rules
}

/// Whichever style a rule is drawn in, it marks the same text: every style is
/// built from the one placement the shaper made, so they all start and end
/// where the solid rule does and are drawn at the authored thickness.
#[test]
fn every_drawn_style_marks_the_run_a_solid_rule_marks() {
    let solid = rules_in_style("solid");
    assert_eq!(
        solid.len(),
        1,
        "a solid rule is one unbroken rect: {solid:?}"
    );
    let start = solid[0].position[0];
    let end = start + solid[0].size[0];

    for style in ["double", "dotted", "dashed", "wavy"] {
        let rules = rules_in_style(style);
        assert!(!rules.is_empty(), "`{style}` should draw something");
        assert_eq!(
            rules[0].position[0], start,
            "`{style}` should start where the solid rule does"
        );
        let far = rules
            .iter()
            .map(|rule| rule.position[0] + rule.size[0])
            .fold(f32::MIN, f32::max);
        // A broken rule can stop a gap short of the run end, never past it:
        // the widest such gap is a dashed period less its mark, which at the
        // authored 2px unit is 4px.
        assert!(
            far <= end + 0.01 && end - far <= 4.0,
            "`{style}` should mark the run to its end: {far} vs {end}"
        );
        for rule in &rules {
            assert_eq!(
                rule.size[1], 2.0,
                "`{style}` should draw at the authored thickness: {rules:?}"
            );
            assert_eq!(
                rule.color, solid[0].color,
                "`{style}` should draw in the same colour"
            );
        }
    }
}

/// `double` is the one style that draws twice: a second rule a gap below the
/// first, which stays where the single rule would have been.
#[test]
fn a_double_rule_is_two_rules_a_gap_below_the_first() {
    let solid = rules_in_style("solid");
    let rules = rules_in_style("double");

    assert_eq!(rules.len(), 2, "double draws a pair: {rules:?}");
    assert_eq!(rules[0].size, rules[1].size, "the pair is drawn alike");
    assert_eq!(
        rules[0].position[1], solid[0].position[1],
        "the upper of the pair is where the single rule sits"
    );
    assert_eq!(
        rules[1].position[1] - rules[0].position[1],
        4.0,
        "the lower hangs two thicknesses below it"
    );
}

/// A dotted rule is a row of short marks and a dashed one a row of long marks,
/// both on the line the solid rule holds, and both cut at the end of the run
/// rather than overhanging the text they mark.
#[test]
fn a_broken_rule_repeats_marks_along_the_line_it_holds() {
    let dotted = rules_in_style("dotted");
    let dashed = rules_in_style("dashed");
    assert!(
        dotted.len() > dashed.len(),
        "dots are shorter and closer than dashes: {} vs {}",
        dotted.len(),
        dashed.len()
    );

    for (marks, mark, period) in [(dotted, 2.0f32, 4.0f32), (dashed, 6.0, 10.0)] {
        assert!(marks.len() > 1, "a broken rule repeats: {marks:?}");
        for pair in marks.windows(2) {
            assert!(
                (pair[1].position[0] - pair[0].position[0] - period).abs() <= 0.01,
                "marks repeat every {period}: {marks:?}"
            );
            assert_eq!(pair[0].size[0], mark, "a full mark is {mark} long");
            assert_eq!(
                pair[0].position[1], pair[1].position[1],
                "a broken rule stays on one line"
            );
        }
        let last = marks.last().expect("checked above");
        assert!(
            last.size[0] > 0.0 && last.size[0] <= mark,
            "the mark the run ends inside is cut there: {last:?}"
        );
    }
}

/// A wavy rule swings below the placement it was given and back up to it, so
/// its crest marks the text at the height a solid rule would have.
#[test]
fn a_wavy_rule_swings_below_the_placement_a_solid_rule_uses() {
    let solid = rules_in_style("solid");
    let wavy = rules_in_style("wavy");
    let tops: Vec<f32> = wavy.iter().map(|rule| rule.position[1]).collect();

    let crest = tops.iter().copied().fold(f32::MAX, f32::min);
    let trough = tops.iter().copied().fold(f32::MIN, f32::max);
    assert_eq!(
        crest, solid[0].position[1],
        "the wave crests where the solid rule sits"
    );
    assert!(
        (trough - crest - 4.0).abs() <= 0.01,
        "the wave swings two thicknesses below its crest: {crest} to {trough}"
    );
    assert!(
        tops.windows(2).any(|pair| pair[0] < pair[1]),
        "the wave should fall: {tops:?}"
    );
    assert!(
        tops.windows(2).any(|pair| pair[0] > pair[1]),
        "the wave should rise again: {tops:?}"
    );
}

/// A rule is emitted into the geometry of the node whose glyphs it marks, so
/// whatever clips those glyphs clips it too: both batches name the one clip the
/// node stated, rather than each carrying a rectangle of its own.
#[test]
fn a_rule_is_clipped_with_the_glyphs_it_marks() {
    let (world, _) = painted_decoration(
        "text-decoration: underline; overflow: hidden; width: 40px;",
        "Handgloves and gloves again",
    );
    let draw_list = world.resource::<UIDrawList>();
    let batches = &draw_list.batches;

    let text = batches
        .iter()
        .find(|batch| batch.kind == BatchKind::Text)
        .expect("the glyphs should be batched");
    let rule = batches
        .iter()
        .find(|batch| batch.kind == BatchKind::Rect)
        .expect("the underline should be batched");
    assert!(
        draw_list.scissor(text).is_some(),
        "the clip should reach the glyphs: {batches:?}"
    );
    assert_eq!(
        rule.clip, text.clip,
        "a rule is clipped exactly like the run it marks: {batches:?}"
    );
}

/// A rule is placed against the same origin as the glyphs it marks, so moving
/// the text moves the rule by the same amount.
#[test]
fn a_rule_moves_with_the_glyphs_it_marks() {
    fn placed(css: &str) -> ([f32; 2], [f32; 2]) {
        let (world, _) = painted_decoration(css, "Handgloves");
        let list = world.resource::<UIDrawList>();
        (
            list.rect_instances[0].position,
            list.text_instances[0].position,
        )
    }

    let (rule, glyph) = placed("text-decoration: underline;");
    let (moved_rule, moved_glyph) =
        placed("text-decoration: underline; margin-left: 30px; margin-top: 10px;");

    assert_eq!(
        moved_rule[0] - rule[0],
        30.0,
        "the text moved right by its margin, so the rule did"
    );
    assert_eq!(
        moved_rule[0] - rule[0],
        moved_glyph[0] - glyph[0],
        "the rule and its glyphs move together across"
    );
    assert_eq!(
        moved_rule[1] - rule[1],
        moved_glyph[1] - glyph[1],
        "the rule and its glyphs move together down"
    );
}
