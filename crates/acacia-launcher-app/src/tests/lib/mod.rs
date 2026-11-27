use acacia_window::{PRIMARY_WINDOW_ID, WindowCommand, WindowCommands};

#[test]
fn the_launcher_opens_maximized_with_room_for_both_panes() {
    let mut window = WindowCommands::default();
    super::open_window(&mut window);
    assert_eq!(
        window.queue,
        [
            WindowCommand::SetTitle {
                id: PRIMARY_WINDOW_ID,
                title: "Acacia Launcher".into(),
            },
            WindowCommand::SetMinSize {
                id: PRIMARY_WINDOW_ID,
                size: Some([960, 600]),
            },
            WindowCommand::SetMaximized {
                id: PRIMARY_WINDOW_ID,
                maximized: true,
            },
        ]
    );
}
