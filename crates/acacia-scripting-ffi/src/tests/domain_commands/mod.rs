use super::*;

#[test]
fn taking_domain_commands_preserves_queue_capacity() {
    let _ = take_domain_commands();
    COMMANDS.with(|c| c.borrow_mut().reserve(8));
    let capacity = COMMANDS.with(|c| c.borrow().capacity());

    struct CapacityCommand;
    register_domain_command::<CapacityCommand>(|_, _| {});
    push_domain_command(CapacityCommand);
    let commands = take_domain_commands();

    assert_eq!(commands.len(), 1);
    COMMANDS.with(|c| {
        let commands = c.borrow();
        assert!(commands.is_empty());
        assert_eq!(commands.capacity(), capacity);
    });
}
