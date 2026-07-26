use super::*;
use std::cell::Cell;

#[test]
fn headless_slint_global_callback_invokes_the_registered_rust_handler() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SwPlatform { window }))
        .expect("install the headless Slint software platform");
    let ui = MainWindow::new().expect("construct MainWindow on the headless platform");
    let invoked = Rc::new(Cell::new(false));
    let observed = invoked.clone();

    ui.global::<crate::EditorActions>()
        .on_file_exit(move || observed.set(true));
    ui.global::<crate::EditorActions>().invoke_file_exit();

    assert!(invoked.get());
}
