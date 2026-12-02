// -----------------------------------------------------------------------
// The `@keyframes` rules an `animation-name` finds an animation by.
// -----------------------------------------------------------------------

/// The `@keyframes` rules `css` declares, and the diagnostics reading it left.
fn keyframes(css: &str) -> (Vec<KeyframesRule>, Vec<CssDiagnostic>) {
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);
    (sheet.keyframes, diagnostics)
}

#[test]
fn a_keyframes_rule_keeps_the_blocks_it_was_written_with() {
    let (rules, diagnostics) = keyframes(
        "@keyframes fade {
            from { opacity: 0; }
            50%, 75% { opacity: 0.5; }
            to { opacity: 1; }
        }",
    );
    assert_eq!(diagnostics, Vec::new());
    let [rule] = rules.as_slice() else {
        panic!("expected one rule, got {rules:?}");
    };
    assert_eq!(rule.name, "fade");
    assert_eq!(
        rule.blocks.iter().map(|b| b.offsets.clone()).collect::<Vec<_>>(),
        [vec![0.0], vec![0.5, 0.75], vec![1.0]],
        "`from` and `to` are the two ends of one run"
    );
    assert_eq!(rule.blocks[1].declarations.len(), 1);
}

#[test]
fn a_keyframes_rule_heads_no_style_rules() {
    let (sheet, _) = parse_stylesheet_with_diagnostics(
        "@keyframes fade { from { opacity: 0; } }
         .x { color: red; }",
    );
    assert_eq!(
        sheet.rules.len(),
        1,
        "a keyframe block matches no element, so it is not a rule"
    );
    assert_eq!(sheet.keyframes.len(), 1);
}

/// A block whose offsets cannot be read is dropped with a diagnostic rather
/// than guessed at: a key at 150% is not a key at the end.
#[test]
fn a_block_written_at_an_offset_outside_the_run_is_dropped() {
    let (rules, diagnostics) = keyframes(
        "@keyframes fade {
            from { opacity: 0; }
            150% { opacity: 0.5; }
            middle { opacity: 0.75; }
            to { opacity: 1; }
        }",
    );
    assert_eq!(rules[0].blocks.len(), 2, "the two readable blocks stand");
    assert_eq!(
        diagnostics
            .iter()
            .map(|d| d.reason)
            .collect::<Vec<_>>(),
        [
            CssDropReason::UnsupportedSelector,
            CssDropReason::UnsupportedSelector
        ]
    );
}

#[test]
fn a_declaration_a_keyframe_cannot_state_leaves_the_block_standing() {
    let (rules, diagnostics) = keyframes(
        "@keyframes fade { from { nonsense: 1; opacity: 0; } }",
    );
    assert_eq!(rules[0].blocks[0].declarations.len(), 1);
    assert_eq!(
        diagnostics.iter().map(|d| d.reason).collect::<Vec<_>>(),
        [CssDropReason::UnknownProperty]
    );
}

/// A rule an `animation-name` could never match is a rule the author did not
/// mean to write, so the whole at-rule is dropped rather than kept unfindable.
#[test]
fn a_keyframes_rule_needs_a_name_an_animation_can_find_it_by() {
    for prelude in ["@keyframes", "@keyframes none", "@keyframes initial", "@keyframes a b"] {
        let (rules, diagnostics) = keyframes(&format!("{prelude} {{ from {{ opacity: 0; }} }}"));
        assert!(rules.is_empty(), "`{prelude}` names no animation");
        assert_eq!(
            diagnostics.iter().map(|d| d.reason).collect::<Vec<_>>(),
            [CssDropReason::UnsupportedAtRule],
            "`{prelude}`"
        );
    }
}

/// Writing the same name twice is what the cascade sees everywhere else: both
/// are kept, and the reader takes the last.
#[test]
fn a_later_rule_of_the_same_name_is_kept_beside_the_one_before_it() {
    let (rules, _) = keyframes(
        "@keyframes fade { from { opacity: 0; } }
         @keyframes fade { from { opacity: 0.5; } }",
    );
    assert_eq!(rules.len(), 2);
    assert!(rules.iter().all(|rule| rule.name == "fade"));
}

#[test]
fn a_quoted_keyframes_name_is_the_same_name_as_the_identifier() {
    let (rules, _) = keyframes("@keyframes \"fade out\" { from { opacity: 0; } }");
    assert_eq!(rules[0].name, "fade out");
}

#[test]
fn important_declarations_in_keyframes_are_ignored() {
    let (rules, diagnostics) = keyframes(
        "@keyframes slide {
            from { opacity: 0.25; opacity: 1 !important; margin: 20px !important; }
            to { opacity: 0.9; color: red !important; }
        }",
    );
    assert!(diagnostics.is_empty(), "ignored !important drops nothing");
    assert_eq!(rules[0].blocks[0].declarations.len(), 1);
    assert_eq!(rules[0].blocks[1].declarations.len(), 1);
    assert_eq!(
        rules[0].blocks[0].declarations[0].longhand(),
        crate::longhand_id("opacity")
    );
}
