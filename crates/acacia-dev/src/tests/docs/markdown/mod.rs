use super::*;

#[test]
fn doc_headings_move_under_their_parent() {
    assert_eq!(
        shift_headings("# One\n\ntext\n\n## Two\n   # Indented", 1),
        "## One\n\ntext\n\n### Two\n## Indented"
    );
    assert_eq!(shift_headings("# Panics", 3), "#### Panics");
}

#[test]
fn a_heading_past_the_deepest_level_stays_at_it() {
    assert_eq!(shift_headings("#### Deep", 3), "###### Deep");
}

#[test]
fn what_only_looks_like_a_heading_is_left_alone() {
    let docs = "#hashtag\n####### seven\n    # indented code\n#[derive(Debug)]";
    assert_eq!(shift_headings(docs, 1), docs);
}

#[test]
fn fenced_code_is_left_alone_whatever_its_fence() {
    for docs in [
        "```\n# not a heading\n```",
        "~~~text\n# not a heading\n~~~",
        "````\n```\n# not a heading\n````",
        "   ```rust\n   # not a heading\n   ```",
    ] {
        assert_eq!(shift_headings(docs, 1), docs);
    }
    assert_eq!(
        shift_headings("```\n# code\n```\n# Heading", 1),
        "```\n# code\n```\n## Heading"
    );
}

#[test]
fn an_inline_code_span_does_not_open_a_fence() {
    assert_eq!(
        shift_headings("```not a fence```\n# Heading", 1),
        "```not a fence```\n## Heading"
    );
}
