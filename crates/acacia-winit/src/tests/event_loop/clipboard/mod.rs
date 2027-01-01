use super::*;
use copypasta::ClipboardProvider;
use std::sync::mpsc;

#[derive(Default)]
struct MemoryClipboard(String);

impl ClipboardProvider for MemoryClipboard {
    fn get_contents(&mut self) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
        Ok(self.0.clone())
    }

    fn set_contents(&mut self, text: String) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if text == "refused" {
            return Err("clipboard write refused".into());
        }
        self.0 = text;
        Ok(())
    }
}

#[test]
fn exchanges_preserve_order_window_identity_and_platform_failure() {
    let (sender, receiver) = mpsc::channel();
    let clipboard = DesktopClipboard::start(Box::<MemoryClipboard>::default(), move |id, result| {
        sender.send((id, result)).unwrap();
    })
    .unwrap();
    for (index, text) in [None, Some("Acacia"), None, Some("refused"), None]
        .into_iter()
        .enumerate()
    {
        assert!(clipboard.request(
            acacia_core::engine::window_id_from_raw(index as u64 % 2),
            WindowClipboardRequestId(index as u64),
            text.map(str::to_owned)
        ));
    }
    // Dropping the owner drains accepted exchanges and joins its worker.
    drop(clipboard);
    let results: Vec<_> = receiver.into_iter().collect();
    assert_eq!(results.len(), 5);
    for (index, (id, result)) in results.iter().enumerate() {
        assert_eq!(*id, acacia_core::engine::window_id_from_raw(index as u64 % 2));
        assert_eq!(result.request, WindowClipboardRequestId(index as u64));
    }
    assert_eq!(
        results
            .into_iter()
            .map(|(_, result)| result.outcome)
            .collect::<Vec<_>>(),
        vec![
            WindowClipboardOutcome::Empty,
            WindowClipboardOutcome::Written,
            WindowClipboardOutcome::Text("Acacia".into()),
            WindowClipboardOutcome::Unavailable,
            WindowClipboardOutcome::Text("Acacia".into()),
        ]
    );
}
