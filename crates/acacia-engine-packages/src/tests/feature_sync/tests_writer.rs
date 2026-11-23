/// Writing a manifest that is already in sync changes nothing.
#[test]
fn rewriting_a_synced_manifest_leaves_it_as_it_was() {
    let root = workspace_root();
    for context in ENGINE_PACKAGE_FEATURE_CONTEXTS {
        let manifest = root.join(context.manifest);
        let text = std::fs::read_to_string(&manifest).unwrap();
        let rewritten = generated_manifest_text(&manifest, &text, context.context).unwrap();
        assert!(
            rewritten == text,
            "{}: rewriting changed the manifest:\n{}",
            context.name,
            changed_lines(&text, &rewritten)
        );
    }
}

fn changed_lines(before: &str, after: &str) -> String {
    let before = before.lines().collect::<Vec<_>>();
    let after = after.lines().collect::<Vec<_>>();
    (0..before.len().max(after.len()))
        .filter(|&line| before.get(line) != after.get(line))
        .take(6)
        .map(|line| {
            format!(
                "line {}: {:?} became {:?}",
                line + 1,
                before.get(line).copied().unwrap_or_default(),
                after.get(line).copied().unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
