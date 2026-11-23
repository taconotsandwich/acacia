//! The runtime's order in the panel's words, against `rule_for` itself and an
//! order worked out here on every list of up to three rules.

use std::cmp::Reverse;

use acacia_audio_device::{
    event::music_switch::MusicRuleMatch, event::music_switch::MusicTransitionRule,
};

use super::super::super::matrix::order::{answer, applicable};
use super::super::super::matrix::rows::{parse_rules, rules_text};
use super::{labels, named, rule, surfaces};

#[test]
fn the_panel_gives_the_runtimes_order_for_every_move_of_every_list() {
    let sides = [MusicRuleMatch::Any, named("grass"), named("stone")];
    let patterns: Vec<MusicTransitionRule> = sides
        .iter()
        .flat_map(|from| sides.iter().map(|to| rule(from.clone(), to.clone())))
        .collect();
    let mut lists: Vec<Vec<usize>> = vec![Vec::new()];
    for first in 0..patterns.len() {
        lists.push(vec![first]);
        for second in (0..patterns.len()).filter(|second| *second != first) {
            lists.push(vec![first, second]);
            for third in (0..patterns.len()).filter(|third| ![first, second].contains(third)) {
                lists.push(vec![first, second, third]);
            }
        }
    }
    let moves = [Some("grass"), Some("stone"), None];
    let labels = labels();
    let fits = |side: &MusicRuleMatch, label: Option<&str>| match side {
        MusicRuleMatch::Any => true,
        MusicRuleMatch::Case { label: case } => label == Some(case.as_str()),
    };
    let rank = |rule: &MusicTransitionRule| {
        usize::from(rule.from != MusicRuleMatch::Any) + usize::from(rule.to != MusicRuleMatch::Any)
    };
    for list in &lists {
        let rules: Vec<_> = list.iter().map(|at| patterns[*at].clone()).collect();
        let switch = surfaces(rules);
        for from in moves {
            for to in moves {
                let what = format!("{from:?} to {to:?} by\n{}", rules_text(&switch.rules));
                let order = applicable(&switch, from, to);
                assert_eq!(order.first().copied(), switch.rule_for(from, to), "{what}");
                let mut worked_out: Vec<usize> = (0..switch.rules.len())
                    .filter(|at| {
                        fits(&switch.rules[*at].from, from) && fits(&switch.rules[*at].to, to)
                    })
                    .collect();
                worked_out.sort_by_key(|at| (Reverse(rank(&switch.rules[*at])), *at));
                assert_eq!(order, worked_out, "{what}");

                let said = answer(
                    &labels,
                    &switch,
                    from.unwrap_or("(default)"),
                    to.unwrap_or("nothing"),
                );
                if from == to {
                    assert!(
                        said.contains("nothing moves and no rule fires"),
                        "{what}\n{said}"
                    );
                    continue;
                }
                let Some(winner) = switch.rule_for(from, to) else {
                    assert!(
                        said.contains("moves at once with no fades"),
                        "{what}\n{said}"
                    );
                    assert!(!said.contains("Rule "), "{what}\n{said}");
                    continue;
                };
                let line = format!(
                    "Rule {}: {}",
                    winner + 1,
                    rules_text(std::slice::from_ref(&switch.rules[winner]))
                );
                assert!(said.lines().any(|said| said == line), "{what}\n{said}");
                let why = match rank(&switch.rules[winner]) {
                    2 => "It names both labels",
                    1 => "it names one of them",
                    _ => "Any to Any applies",
                };
                assert!(said.contains(why), "{what}\n{said}");
                let tied = order
                    .get(1)
                    .is_some_and(|next| rank(&switch.rules[*next]) == rank(&switch.rules[winner]));
                assert_eq!(said.contains("ranks the same"), tied, "{what}\n{said}");
                assert_eq!(
                    said.contains("Passed over"),
                    order.len() > 1,
                    "{what}\n{said}"
                );
            }
        }
    }
}

#[test]
fn the_panel_names_the_rule_and_why_in_each_kind_of_move() {
    let rows = "Any -> Any, sync=next_bar\nAny -> stone, fade_in=0.25 linear\ngrass -> Any, sync=exit_cue, fade_out=0.5 s_curve\ngrass -> stone, sync=next_beat, bridge=over, marker=mid\nwater -> Any, sync=next_cue tail";
    let switch = surfaces(parse_rules(rows).unwrap());
    let labels = labels();
    let said = |from, to| answer(&labels, &switch, from, to);
    assert_eq!(
        said("grass", "stone"),
        "From grass to stone:\nRule 4: grass -> stone, sync=next_beat, bridge=over, marker=mid\nIt names both labels, which goes first.\nPassed over: rule 2, rule 3, rule 1.\nIt moves at the next beat, with no fades, through the bridge over, entering at the marker 'mid'."
    );
    // A named source and a named destination rank the same: the list decides.
    assert_eq!(
        said("water", "stone"),
        "From water to stone:\nRule 2: Any -> stone, fade_in=0.25 linear\nNo rule names both labels; it names one of them.\nRule 5 ranks the same; the earlier in the list wins.\nPassed over: rule 5, rule 1.\nIt moves at once, fading out over 0 linear and in over 0.25 linear."
    );
    assert_eq!(
        said("stone", "grass"),
        "From stone to grass:\nRule 1: Any -> Any, sync=next_bar\nNo rule names either label, so Any to Any applies.\nIt moves at the next bar, with no fades."
    );
    // The default event has no label: only `Any` matches it, on either side.
    assert_eq!(
        said("grass", "nothing"),
        "From grass to (default):\nRule 3: grass -> Any, sync=exit_cue, fade_out=0.5 s_curve\nNo rule names both labels; it names one of them.\nPassed over: rule 1.\nIt moves at the exit cue, fading out over 0.5 s_curve and in over 0 linear."
    );
    assert_eq!(said("grass", "(default)"), said("grass", "nothing"));
    assert_eq!(
        said("(default)", "stone"),
        "From (default) to stone:\nRule 2: Any -> stone, fade_in=0.25 linear\nNo rule names both labels; it names one of them.\nPassed over: rule 1.\nIt moves at once, fading out over 0 linear and in over 0.25 linear."
    );

    let strict = surfaces(parse_rules("grass -> stone, sync=next_bar").unwrap());
    let moved = |from, to| answer(&labels, &strict, from, to);
    assert_eq!(
        moved("stone", "grass"),
        "From stone to grass:\nNo rule applies: the music moves at once with no fades."
    );
    assert_eq!(
        moved("grass", "(default)"),
        "From grass to (default):\nNo rule applies: the music moves at once with no fades."
    );
    assert_eq!(
        moved("grass", " stone "),
        answer(&labels, &strict, "grass", "stone")
    );
}

#[test]
fn the_panel_says_when_no_rule_could_fire_at_all() {
    let labels = labels();
    let rules = parse_rules("grass -> Any, sync=next_bar, fade_out=1 linear").unwrap();
    let mut shared = surfaces(rules.clone());
    shared.cases[1].event = shared.cases[0].event.clone();
    assert_eq!(
        answer(&labels, &shared, "grass", "stone"),
        "From grass to stone:\nBoth sides play the same, so nothing moves and no rule fires."
    );

    let mut silent = surfaces(rules);
    silent.default_event = None;
    assert_eq!(
        answer(&labels, &silent, "grass", "nothing"),
        "From grass to (default):\nRule 1: grass -> Any, sync=next_bar, fade_out=1 linear\nNo rule names both labels; it names one of them.\nIt moves at the next bar, fading out over 1 linear and in over 0 linear.\nNothing plays on the to side: the segment retires at once with this rule's fade_out, and its sync is not applied."
    );
    assert_eq!(
        answer(&labels, &silent, "stone", "nothing"),
        "From stone to (default):\nNo rule applies: the music moves at once with no fades.\nNothing plays on the to side: the segment retires at once."
    );
    assert_eq!(
        answer(&labels, &silent, "nothing", "grass"),
        "From (default) to grass:\nNothing plays on the from side, so the destination starts with no rule applied."
    );
    assert_eq!(
        answer(&labels, &silent, "nothing", "(default)"),
        "From (default) to (default):\nBoth sides play the same, so nothing moves and no rule fires."
    );

    assert!(answer(&labels, &silent, "", "grass").starts_with("Name a from and a to"));
    assert!(answer(&labels, &silent, "grass", "  ").starts_with("Name a from and a to"));
    assert_eq!(
        answer(&labels, &silent, "gravel", "grass"),
        "'gravel' is no label of 'surface'. Name a case, a label with no case, or (default)."
    );
}
