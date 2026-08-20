#[test]
fn domain_command_dispatch_is_split_from_queue_api() {
    let domain_src = include_str!("../../../domain_commands.rs");
    let apply_src = include_str!("../../../domain_commands/apply.rs");

    assert!(
        domain_src.contains("apply::apply_domain_command(world, cmd);"),
        "domain command queue API must delegate command dispatch"
    );
    assert!(
        !domain_src.contains(&format!("{}{}", "DomainCommand::", "Render3d(cmd)"))
            && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Render2d(cmd)"))
            && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Animation(cmd)"))
            && !domain_src.contains(&format!("{}{}", "DomainCommand::", "Animation2d(cmd)")),
        "domain command queue API must not own package-specific dispatch arms"
    );
    for token in [
        format!("{}{}", "DomainCommand::", "Render3d(cmd)"),
        format!("{}{}", "DomainCommand::", "Render2d(cmd)"),
        format!("{}{}", "DomainCommand::", "Animation(cmd)"),
        format!("{}{}", "DomainCommand::", "Animation2d(cmd)"),
    ] {
        assert!(
            apply_src.contains(&token),
            "domain command dispatch module must own `{token}`"
        );
    }
}
