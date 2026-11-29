//! Env-gated round-trip property test over a real UI-document corpus.
//!
//! The corpus includes browser-quest's real, hand-written `hud.html`. That file
//! lives outside this repo and must never be committed here, so the corpus path
//! is read from the `ACACIA_UI_CORPUS` environment variable. When it is unset
//! the test is a no-op skip; when it points at a file the test drives a
//! deterministic, seeded sequence of `html_spans` splice operations across the
//! document and asserts, after every accepted op, that:
//!
//! * the result still compiles against the authoring manifest,
//! * the edit is *local* — the entire `<head>`/`<style>` block and the closing
//!   `</body></html>` survive byte-for-byte (the prefix/suffix diff technique
//!   from the `html_spans` unit tests, applied to the whole file),
//! * every `data-acacia-id` stays unique, and
//! * the element id-set changes exactly as the operation implies (no silent
//!   element loss or duplication).
//!
//! Operations the engine legitimately refuses (unlocatable span, text on a
//! container, a move into an element's own subtree, a splice the validator
//! rejects) are skipped rather than failed, but counted; the test asserts a
//! strict majority of attempted operations are accepted so it can never silently
//! degenerate into all-skips.
//!
//! Run it against the real corpus with:
//!
//! ```text
//! ACACIA_UI_CORPUS=/path/to/hud.html \
//!     cargo test -p acacia-ui-editor hud_corpus -- --nocapture
//! ```

use std::collections::HashSet;

use acacia_ui_editor::ui_document::html_spans::{
    HtmlSpanError, InsertPosition, delete_element, duplicate_element, insert_element, move_element,
    remove_attribute, set_attribute, set_text,
};
use acacia_ui_editor::ui_document::{
    UiDocumentOutlineRow, add_missing_authoring_ids, check, outline_rows, ui_source,
};

/// A tiny deterministic PRNG (SplitMix64) so the op sequence is reproducible
/// without a wall-clock seed or an external dependency — the same generator the
/// `html_spans` unit tests use.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// The authored outline of `markup`: every element the author wrote, in source
/// order, with the depth its ancestors put it at.
fn outline(markup: &str) -> Vec<UiDocumentOutlineRow> {
    outline_rows(&ui_source(markup))
}

/// Every authoring identity in the outline, in order and with repeats kept, so
/// a caller can tell a duplicated id from a collapsed one.
fn all_ids(rows: &[UiDocumentOutlineRow]) -> Vec<String> {
    rows.iter()
        .filter(|row| !row.id.is_empty())
        .map(|row| row.id.clone())
        .collect()
}

fn leaf_ids(rows: &[UiDocumentOutlineRow]) -> Vec<String> {
    rows.iter()
        .filter(|row| !row.has_children && !row.id.is_empty())
        .map(|row| row.id.clone())
        .collect()
}

/// Every `data-acacia-id` in the subtree rooted at `id` (inclusive). The outline
/// is depth-first, so the subtree is the run of deeper rows that follows.
fn subtree_ids(rows: &[UiDocumentOutlineRow], id: &str) -> HashSet<String> {
    let Some(start) = rows.iter().position(|row| row.id == id) else {
        return HashSet::new();
    };
    let depth = rows[start].depth;
    let mut ids = HashSet::from([id.to_string()]);
    for row in rows[start + 1..].iter().take_while(|row| row.depth > depth) {
        if !row.id.is_empty() {
            ids.insert(row.id.clone());
        }
    }
    ids
}

fn id_set(rows: &[UiDocumentOutlineRow]) -> HashSet<String> {
    all_ids(rows).into_iter().collect()
}

/// Longest common prefix/suffix byte lengths between `a` and `b`, clamped to
/// char boundaries. `prefix + suffix < min(len)` always holds, so the region in
/// between is the single span the edit is allowed to have touched.
fn common_affix_lens(a: &str, b: &str) -> (usize, usize) {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    let max = ab.len().min(bb.len());
    let mut prefix = 0;
    while prefix < max && ab[prefix] == bb[prefix] {
        prefix += 1;
    }
    while prefix > 0 && (!a.is_char_boundary(prefix) || !b.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut suffix = 0;
    while suffix < max - prefix && ab[ab.len() - 1 - suffix] == bb[bb.len() - 1 - suffix] {
        suffix += 1;
    }
    while suffix > 0
        && (!a.is_char_boundary(a.len() - suffix) || !b.is_char_boundary(b.len() - suffix))
    {
        suffix -= 1;
    }
    (prefix, suffix)
}

/// What an accepted operation is expected to do to the document's id-set.
enum IdDelta {
    /// The set is unchanged (attribute/text edits, moves).
    Unchanged,
    /// Exactly these ids are added; none are removed (inserts).
    Added(HashSet<String>),
    /// Exactly these ids are removed; none are added (deletes).
    Removed(HashSet<String>),
    /// A subtree of `size` elements was copied with fresh ids, `new_root` among
    /// them; none are removed (duplicates). The exact copied ids are internal to
    /// the splice, so the check is cardinality + the reported root.
    Duplicated { new_root: String, size: usize },
}

const ATTR_NAMES: [&str; 5] = [
    "class",
    "accessibility-description",
    "data-role",
    "accessibility-label",
    "data-action",
];

#[test]
fn hud_corpus_round_trip() {
    let Some(path) = std::env::var_os("ACACIA_UI_CORPUS") else {
        eprintln!(
            "skip: hud_corpus_round_trip is a no-op because ACACIA_UI_CORPUS is unset; \
             set it to a UI-document path to run the corpus round-trip"
        );
        return;
    };

    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("failed to read corpus {}: {err}", path.to_string_lossy()));

    // Stamp any missing authoring ids first, exactly as opening a document for
    // authoring does; a file that already carries them (browser-quest's does) is
    // returned unchanged.
    let (corpus, stamped) =
        add_missing_authoring_ids(None, &source).expect("corpus is a valid authoring document");
    check(None, &corpus).expect("stamped corpus compiles");
    {
        // Precondition: the corpus is non-trivial and its ids are already unique.
        let ids = id_set(&outline(&corpus));
        assert!(
            ids.len() >= 20,
            "corpus is too small to be a meaningful round-trip: {} ids",
            ids.len()
        );
    }

    // Far anchors: no element operation targets the <head>/<style> block or the
    // document's closing tags, so these must survive every splice byte-for-byte.
    let head_prefix = head_anchor(&corpus);
    assert!(
        corpus.trim_end().ends_with("</html>"),
        "corpus does not end with </html>; anchor assumptions do not hold"
    );

    let mut rng = Rng::new(0x9E37_79B9_7F4A_7C15);
    let mut state = corpus.clone();
    let mut generated = 0usize;

    let mut attempted = 0usize;
    let mut accepted = 0usize;
    let mut skipped = 0usize;
    let mut refusals: Vec<String> = Vec::new();

    for _ in 0..800 {
        let rows = outline(&state);
        let before_ids = id_set(&rows);
        if before_ids.is_empty() {
            break;
        }
        let ids: Vec<String> = before_ids.iter().cloned().collect();
        let target = ids[rng.below(ids.len())].clone();

        attempted += 1;
        let op_kind: &str;
        let outcome: Result<(String, IdDelta), HtmlSpanError> = match rng.below(7) {
            0 => {
                op_kind = "set_attribute";
                let name = ATTR_NAMES[rng.below(ATTR_NAMES.len())];
                set_attribute(
                    None,
                    &state,
                    &target,
                    name,
                    &format!("v{}", rng.below(1000)),
                )
                .map(|next| (next, IdDelta::Unchanged))
            }
            1 => {
                op_kind = "remove_attribute";
                let name = ATTR_NAMES[rng.below(ATTR_NAMES.len())];
                remove_attribute(None, &state, &target, name).map(|next| (next, IdDelta::Unchanged))
            }
            2 => {
                op_kind = "set_text";
                // Text is a leaf property; steer at leaves so the op exercises a
                // real text splice rather than mostly bouncing off containers.
                let leaves = leaf_ids(&rows);
                let leaf = if leaves.is_empty() {
                    target.clone()
                } else {
                    leaves[rng.below(leaves.len())].clone()
                };
                set_text(None, &state, &leaf, &format!("text {}", rng.below(1000)))
                    .map(|next| (next, IdDelta::Unchanged))
            }
            3 => {
                op_kind = "insert_element";
                generated += 1;
                let (fragment, added) = if rng.below(2) == 0 {
                    (
                        format!(
                            "<label data-acacia-id=\"corpus-gen-{generated}\" class=\"gen\">G{generated}</label>"
                        ),
                        HashSet::from([format!("corpus-gen-{generated}")]),
                    )
                } else {
                    (
                        format!(
                            "<panel data-acacia-id=\"corpus-genp-{generated}\">\n  <label data-acacia-id=\"corpus-genl-{generated}\">L{generated}</label>\n</panel>"
                        ),
                        HashSet::from([
                            format!("corpus-genp-{generated}"),
                            format!("corpus-genl-{generated}"),
                        ]),
                    )
                };
                insert_element(None, &state, &target, pick_position(&mut rng), &fragment)
                    .map(|next| (next, IdDelta::Added(added)))
            }
            4 => {
                op_kind = "delete_element";
                let removed = subtree_ids(&rows, &target);
                delete_element(None, &state, &target).map(|next| (next, IdDelta::Removed(removed)))
            }
            5 => {
                op_kind = "move_element";
                if ids.len() < 2 {
                    attempted -= 1;
                    continue;
                }
                let other = ids[rng.below(ids.len())].clone();
                move_element(None, &state, &target, &other, pick_position(&mut rng))
                    .map(|next| (next, IdDelta::Unchanged))
            }
            _ => {
                op_kind = "duplicate_element";
                let size = subtree_ids(&rows, &target).len();
                duplicate_element(None, &state, &target)
                    .map(|(next, new_root)| (next, IdDelta::Duplicated { new_root, size }))
            }
        };

        match outcome {
            Ok((next, delta)) => {
                check(None, &next).unwrap_or_else(|err| {
                    panic!("op {op_kind} on '{target}': accepted splice no longer compiles: {err}")
                });
                let after_rows = outline(&next);
                let after_ids = id_set(&after_rows);

                // Ids stay unique (the id-set built from a Vec would collapse
                // duplicates, so compare against the raw walk length).
                let raw = all_ids(&after_rows);
                assert_eq!(
                    raw.len(),
                    after_ids.len(),
                    "op {op_kind} on '{target}': duplicate data-acacia-id afterwards: {raw:?}"
                );

                assert_id_delta(op_kind, &target, &before_ids, &after_ids, &delta);

                // Locality via the prefix/suffix diff technique: the changed
                // region sits strictly inside the document body. The common
                // prefix covers the entire <head>/<style> block byte-for-byte,
                // and (for any op that actually changed bytes) the common suffix
                // keeps the closing </body></html> out of the edit.
                let (prefix, suffix) = common_affix_lens(&state, &next);
                assert!(
                    prefix >= head_prefix.len(),
                    "op {op_kind} on '{target}': common prefix {prefix} did not cover the \
                     head anchor ({} bytes) — the <head>/<style> block was disturbed",
                    head_prefix.len()
                );
                if next != state {
                    let html_close = state.rfind("</html>").expect("state ends with </html>");
                    assert!(
                        state.len() - suffix <= html_close,
                        "op {op_kind} on '{target}': the edit reached the trailing </html>"
                    );
                }
                assert!(
                    next.trim_end().ends_with("</html>"),
                    "op {op_kind} on '{target}': the document no longer ends with </html>"
                );

                state = next;
                accepted += 1;
            }
            Err(err) => {
                skipped += 1;
                refusals.push(refusal_kind(&err));
            }
        }
    }

    check(None, &state).expect("final document compiles");

    let mut refusal_summary = std::collections::BTreeMap::new();
    for kind in &refusals {
        *refusal_summary.entry(kind.clone()).or_insert(0usize) += 1;
    }

    println!("hud_corpus_round_trip: corpus = {}", path.to_string_lossy());
    println!("  ids stamped on open: {stamped}");
    println!("  ops attempted: {attempted}");
    println!("  ops accepted:  {accepted}");
    println!("  ops skipped:   {skipped}");
    for (kind, count) in &refusal_summary {
        println!("    refused [{kind}]: {count}");
    }

    // The test must not silently degenerate into all-skips.
    assert!(
        accepted * 2 > attempted,
        "fewer than half of the attempted ops were accepted ({accepted}/{attempted}); \
         the corpus round-trip is not exercising real splices"
    );
    assert!(
        accepted >= 100,
        "too few accepted ops ({accepted}) to be a meaningful round-trip"
    );
}

/// The document text up to and including the closing `</style>` of the inline
/// stylesheet (or, absent one, the `<body>` open) — the region no element
/// operation is allowed to touch.
fn head_anchor(document: &str) -> String {
    if let Some(idx) = document.find("</style>") {
        document[..idx + "</style>".len()].to_string()
    } else if let Some(idx) = document.find("<body") {
        document[..idx].to_string()
    } else {
        // No head to anchor on; fall back to the doctype/prolog line.
        let end = document.find('\n').map(|n| n + 1).unwrap_or(document.len());
        document[..end].to_string()
    }
}

fn pick_position(rng: &mut Rng) -> InsertPosition {
    match rng.below(3) {
        0 => InsertPosition::Before,
        1 => InsertPosition::After,
        _ => InsertPosition::Into,
    }
}

fn assert_id_delta(
    op_kind: &str,
    target: &str,
    before: &HashSet<String>,
    after: &HashSet<String>,
    delta: &IdDelta,
) {
    match delta {
        IdDelta::Unchanged => assert_eq!(
            before, after,
            "op {op_kind} on '{target}' changed the document id-set but should not have"
        ),
        IdDelta::Added(added) => {
            for id in added {
                assert!(
                    !before.contains(id),
                    "op {op_kind} on '{target}': inserted id {id} already existed"
                );
                assert!(
                    after.contains(id),
                    "op {op_kind} on '{target}': inserted id {id} is missing afterwards"
                );
            }
            let gained: HashSet<String> = after.difference(before).cloned().collect();
            assert_eq!(
                &gained, added,
                "op {op_kind} on '{target}': insert added unexpected ids"
            );
            assert!(
                before.is_subset(after),
                "op {op_kind} on '{target}': insert removed pre-existing ids"
            );
        }
        IdDelta::Removed(removed) => {
            for id in removed {
                assert!(
                    before.contains(id),
                    "op {op_kind} on '{target}': deleted id {id} was not present before"
                );
                assert!(
                    !after.contains(id),
                    "op {op_kind} on '{target}': deleted id {id} survived the delete"
                );
            }
            let lost: HashSet<String> = before.difference(after).cloned().collect();
            assert_eq!(
                &lost, removed,
                "op {op_kind} on '{target}': delete removed unexpected ids"
            );
            assert!(
                after.is_subset(before),
                "op {op_kind} on '{target}': delete added ids"
            );
        }
        IdDelta::Duplicated { new_root, size } => {
            assert!(
                before.is_subset(after),
                "op {op_kind} on '{target}': duplicate removed pre-existing ids"
            );
            assert!(
                !before.contains(new_root),
                "op {op_kind} on '{target}': duplicate's new root id {new_root} already existed"
            );
            assert!(
                after.contains(new_root),
                "op {op_kind} on '{target}': duplicate's new root id {new_root} is missing"
            );
            assert_eq!(
                after.len(),
                before.len() + size,
                "op {op_kind} on '{target}': duplicate did not add exactly one fresh copy \
                 of the {size}-element subtree"
            );
        }
    }
}

fn refusal_kind(err: &HtmlSpanError) -> String {
    match err {
        HtmlSpanError::Scan(_) => "scan",
        HtmlSpanError::MissingElement(_) => "missing-element",
        HtmlSpanError::UnlocatableSpan { .. } => "unlocatable-span",
        HtmlSpanError::TextWithChildren(_) => "text-with-children",
        HtmlSpanError::MoveIntoOwnSubtree(_) => "move-into-own-subtree",
        HtmlSpanError::InvalidAttributeName(_) => "invalid-attribute-name",
        HtmlSpanError::Validation { .. } => "validation",
    }
    .to_string()
}
