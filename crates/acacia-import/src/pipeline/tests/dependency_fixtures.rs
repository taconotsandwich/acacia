fn action_executed(outcomes: &[ImportOutcome], source: &str) -> bool {
    outcomes
        .iter()
        .any(|outcome| outcome.source_path == source && outcome.executed)
}
