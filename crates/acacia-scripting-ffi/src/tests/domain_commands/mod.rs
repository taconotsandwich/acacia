use super::*;
use acacia_core::Entity;

#[test]
fn taking_domain_commands_preserves_queue_capacity() {
    let _ = take_domain_commands();
    COMMANDS.with(|c| c.borrow_mut().reserve(8));
    let capacity = COMMANDS.with(|c| c.borrow().capacity());

    push_domain_command(Render3dCommand::ClearCameraOverlayStack {
        entity: Entity::new(0, 1),
    });
    let commands = take_domain_commands();

    assert_eq!(commands.len(), 1);
    COMMANDS.with(|c| {
        let commands = c.borrow();
        assert!(commands.is_empty());
        assert_eq!(commands.capacity(), capacity);
    });
}
