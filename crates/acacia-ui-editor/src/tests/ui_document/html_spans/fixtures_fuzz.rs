use super::*;

#[test]
fn scans_large_fixture_and_preserves_anchors() {
    check(None, HUD).expect("hud fixture is a valid authoring document");
    let edited = set_attribute(None, HUD, "health-label", "class", "label bright").unwrap();
    assert!(edited.starts_with("<!doctype html>"));
    assert!(edited.contains("/* keep this comment verbatim */"));
    assert!(edited.contains("#hud-root { display: flex; flex-direction: column; }"));
}

/// A deterministic op sequence over the large fixture. Every accepted splice
/// must reparse, keep ids unique, and leave the doctype, the inline `<style>`
/// block, and the body comment byte-identical.
#[test]
fn randomized_op_sequence_round_trips() {
    const STYLE_ANCHOR: &str = "#hud-root { display: flex; flex-direction: column; }";
    const COMMENT_ANCHOR: &str = "<!-- action bar buttons -->";
    let attr_names = ["class", "title", "data-role", "aria-label"];

    let mut rng = Rng::new(0x9E3779B97F4A7C15);
    let mut state = HUD.to_string();
    let mut generated = 0usize;
    let mut applied = 0usize;

    for _ in 0..400 {
        let ids = document_ids(&state);
        if ids.is_empty() {
            break;
        }
        let target = ids[rng.below(ids.len())].clone();
        let next = match rng.below(6) {
            0 => {
                let name = attr_names[rng.below(attr_names.len())];
                set_attribute(
                    None,
                    &state,
                    &target,
                    name,
                    &format!("v{}", rng.below(1000)),
                )
            }
            1 => {
                let name = attr_names[rng.below(attr_names.len())];
                remove_attribute(None, &state, &target, name)
            }
            2 => set_text(None, &state, &target, &format!("text {}", rng.below(1000))),
            3 => {
                generated += 1;
                let fragment = if rng.below(2) == 0 {
                    format!(
                        "<label data-acacia-id=\"gen-{generated}\" class=\"gen\">G{generated}</label>"
                    )
                } else {
                    format!(
                        "<panel data-acacia-id=\"genp-{generated}\">\n<label data-acacia-id=\"genl-{generated}\">L{generated}</label>\n</panel>"
                    )
                };
                let position = pick_position(&mut rng);
                insert_element(None, &state, &target, position, &fragment)
            }
            4 => delete_element(None, &state, &target),
            _ => {
                if ids.len() < 2 {
                    continue;
                }
                let other = ids[rng.below(ids.len())].clone();
                move_element(None, &state, &target, &other, pick_position(&mut rng))
            }
        };

        if let Ok(next) = next {
            check(None, &next).expect("every accepted splice still compiles");
            let mut seen = std::collections::HashSet::new();
            for id in document_ids(&next) {
                assert!(seen.insert(id.clone()), "ids stay unique after {id}");
            }
            assert!(next.starts_with("<!doctype html>"), "doctype preserved");
            assert!(next.contains(STYLE_ANCHOR), "inline style block preserved");
            assert!(next.contains(COMMENT_ANCHOR), "body comment preserved");
            state = next;
            applied += 1;
        }
    }

    assert!(
        applied > 40,
        "expected many accepted splices, got {applied}"
    );
    check(None, &state).expect("final document is valid");
}
