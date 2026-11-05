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

#[test]
fn rustdoc_fences_are_labeled_rust_and_other_languages_keep_their_label() {
    for info in [
        "",
        "rust",
        "ignore",
        "no_run",
        "should_panic",
        "compile_fail",
        "rust,ignore",
        "edition2021",
        "ignore-wasm",
    ] {
        assert_eq!(
            normalize_rust_fences(&format!("```{info}\nlet a = 1;\n```")),
            "```rust\nlet a = 1;\n```",
            "{info}"
        );
    }
    for docs in [
        "```text\nx\n```",
        "```toml\nx\n```",
        "```wgsl,ignore\nx\n```",
    ] {
        assert_eq!(normalize_rust_fences(docs), docs);
    }
}

#[test]
fn hidden_lines_leave_rust_fences_and_nothing_else() {
    assert_eq!(
        normalize_rust_fences(
            "# Heading\n\n```\n# use a::b;\n#\n#[derive(Debug)]\nlet a = 1;\n```"
        ),
        "# Heading\n\n```rust\n#[derive(Debug)]\nlet a = 1;\n```"
    );
    let shell = "```sh\n# a comment\nrun\n```";
    assert_eq!(normalize_rust_fences(shell), shell);
}

fn resolve(key: &str) -> Option<LinkTarget> {
    match key {
        "`World`" | "World" | "`World::spawn`" | "crate::World" | "spawn()" => {
            Some(LinkTarget::Url("URL".to_string()))
        }
        "`Hidden`" | "Hidden" | "crate::Hidden" => Some(LinkTarget::Plain),
        _ => None,
    }
}

#[test]
fn every_form_of_doc_link_gets_its_target() {
    for (docs, expected) in [
        ("See [`World`].", "See [`World`](URL)."),
        ("See [World].", "See [World](URL)."),
        ("See [the world][`World`].", "See [the world](URL)."),
        ("See [the world](crate::World).", "See [the world](URL)."),
        ("See [`World`][].", "See [`World`](URL)."),
        ("[a](spawn()) and [`World`]", "[a](URL) and [`World`](URL)"),
        ("[`World::spawn`] x", "[`World::spawn`](URL) x"),
        ("[the world]: crate::World", "[the world]: URL"),
    ] {
        assert_eq!(rewrite_links(docs, &resolve), expected, "{docs}");
    }
}

#[test]
fn a_link_with_no_page_shows_as_text() {
    for (docs, expected) in [
        ("See [`Hidden`].", "See `Hidden`."),
        ("See [Hidden].", "See `Hidden`."),
        ("See [the thing][`Hidden`].", "See the thing."),
        ("See [the thing](crate::Hidden).", "See the thing."),
        ("a\n[the thing]: crate::Hidden\nb", "a\nb"),
        (
            "[the thing] x\n\n[the thing]: crate::Hidden",
            "`the thing` x\n",
        ),
    ] {
        assert_eq!(rewrite_links(docs, &resolve), expected, "{docs}");
    }
}

#[test]
fn what_is_not_a_doc_link_stays_as_written() {
    for docs in [
        "[a web page](https://example.com/x_(y))",
        "[unknown]",
        "`[World]` in a code span",
        "``[`World`]`` in a longer one",
        "\\[World] escaped",
        "an open [ bracket",
        "```\n[World]\n```",
        "![a picture](image.png)",
    ] {
        assert_eq!(rewrite_links(docs, &resolve), docs, "{docs}");
    }
}

#[test]
fn a_code_span_may_run_across_lines() {
    assert_eq!(
        rewrite_links("(`<=\ncount`), see [`World`].\nmore", &resolve),
        "(`<=\ncount`), see [`World`](URL).\nmore"
    );
    assert_eq!(
        rewrite_links("`[World]\n[World]`", &resolve),
        "`[World]\n[World]`"
    );
}

#[test]
fn a_stray_backtick_ends_with_its_paragraph() {
    assert_eq!(
        rewrite_links("a ` b\n\n[`World`]", &resolve),
        "a ` b\n\n[`World`](URL)"
    );
}
