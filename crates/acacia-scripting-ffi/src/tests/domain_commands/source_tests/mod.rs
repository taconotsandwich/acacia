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
    assert!(apply_src.contains("cmd.apply(world);"));
    assert!(apply_src.contains(".get::<fn(&mut acacia_ecs::World, T)>()"));
    assert!(!apply_src.contains("#[cfg(feature"));
}

#[test]
fn registered_command_types_share_one_fifo() {
    use crate::domain_commands::{
        clear_domain_commands, flush_domain_commands, push_domain_command, register_domain_command,
    };

    struct First(u32);
    struct Second(u32);
    struct Applied(Vec<u32>);
    impl acacia_ecs::Resource for Applied {}

    register_domain_command::<First>(|world, command| {
        world.resource_mut::<Applied>().0.push(command.0);
    });
    register_domain_command::<Second>(|world, command| {
        world.resource_mut::<Applied>().0.push(command.0);
    });
    clear_domain_commands();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(Applied(Vec::new()));
    push_domain_command(First(1));
    push_domain_command(Second(2));
    push_domain_command(First(3));
    for command in crate::domain_commands::take_domain_commands() {
        push_domain_command(command);
    }

    flush_domain_commands(&mut world);

    assert_eq!(world.resource::<Applied>().0, vec![1, 2, 3]);
    assert!(crate::domain_commands::take_domain_commands().is_empty());
}
