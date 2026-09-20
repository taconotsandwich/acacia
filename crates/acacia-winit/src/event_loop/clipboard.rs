use super::{
    AcaciaApp, AcaciaWindowId, WindowClipboardOutcome, WindowClipboardResult, WindowEventKind,
};
use acacia_window::WindowClipboardRequestId;

impl AcaciaApp {
    pub(super) fn exchange_clipboard(
        &mut self,
        id: AcaciaWindowId,
        request: WindowClipboardRequestId,
        text: Option<String>,
    ) {
        #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
        if self.window_focused(id) {
            if self.clipboard.is_none() {
                if let Some(window) = self.windows.get(&id).cloned() {
                    let proxy = self.event_proxy.clone();
                    self.clipboard = DesktopClipboard::new(window, move |id, result| {
                        let _ = proxy.send_event(super::AcaciaEvent::Clipboard(id, result));
                    });
                }
            }
            if self
                .clipboard
                .as_ref()
                .is_some_and(|clipboard| clipboard.request(id, request, text.clone()))
            {
                return;
            }
        }
        let _ = text;
        self.push_window_event(
            id,
            WindowEventKind::Clipboard(WindowClipboardResult {
                request,
                outcome: WindowClipboardOutcome::Unavailable,
            }),
        );
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(super) use desktop::DesktopClipboard;

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
mod desktop {
    use super::*;
    use copypasta::ClipboardProvider;
    use std::sync::{mpsc, Arc};
    use std::thread::{self, JoinHandle};
    use winit::window::Window;

    struct Exchange {
        id: AcaciaWindowId,
        request: WindowClipboardRequestId,
        text: Option<String>,
    }

    /// Own the platform selection for the application's lifetime. All exchanges
    /// run in order off the event thread: another application may be slow to
    /// answer a paste, but that must not block redraw or native close handling.
    pub(in super::super) struct DesktopClipboard {
        sender: Option<mpsc::Sender<Exchange>>,
        worker: Option<JoinHandle<()>>,
    }

    impl DesktopClipboard {
        pub(in super::super) fn new(
            window: Arc<Window>,
            complete: impl Fn(AcaciaWindowId, WindowClipboardResult) + Send + 'static,
        ) -> Option<Self> {
            let provider = provider(&window)?;
            Self::start(provider, move |id, result| {
                // Keep the originating display alive until the worker stops.
                let _keep_display = &window;
                complete(id, result);
            })
        }

        fn start(
            mut provider: Box<dyn ClipboardProvider>,
            complete: impl Fn(AcaciaWindowId, WindowClipboardResult) + Send + 'static,
        ) -> Option<Self> {
            let (sender, receiver) = mpsc::channel::<Exchange>();
            let worker = thread::Builder::new()
                .name("acacia-clipboard".into())
                .spawn(move || {
                    for exchange in receiver {
                        let outcome = match exchange.text {
                            Some(text) => match provider.set_contents(text) {
                                Ok(()) => WindowClipboardOutcome::Written,
                                Err(_) => WindowClipboardOutcome::Unavailable,
                            },
                            None => match provider.get_contents() {
                                Ok(text) if text.is_empty() => WindowClipboardOutcome::Empty,
                                Ok(text) => WindowClipboardOutcome::Text(text),
                                Err(_) => WindowClipboardOutcome::Unavailable,
                            },
                        };
                        complete(
                            exchange.id,
                            WindowClipboardResult {
                                request: exchange.request,
                                outcome,
                            },
                        );
                    }
                    // The provider must be destroyed before the completion
                    // closure releases the Wayland display it borrows.
                    drop(provider);
                    drop(complete);
                })
                .map_err(|error| tracing::warn!(%error, "could not start clipboard worker"))
                .ok()?;
            Some(Self {
                sender: Some(sender),
                worker: Some(worker),
            })
        }

        pub(in super::super) fn request(
            &self,
            id: AcaciaWindowId,
            request: WindowClipboardRequestId,
            text: Option<String>,
        ) -> bool {
            self.sender
                .as_ref()
                .is_some_and(|sender| sender.send(Exchange { id, request, text }).is_ok())
        }
    }

    impl Drop for DesktopClipboard {
        fn drop(&mut self) {
            self.sender.take();
            if let Some(worker) = self.worker.take() {
                if worker.join().is_err() {
                    tracing::warn!("clipboard worker panicked");
                }
            }
        }
    }

    fn provider(window: &Window) -> Option<Box<dyn ClipboardProvider>> {
        #[cfg(all(target_os = "linux", feature = "wayland"))]
        {
            use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
            if let Ok(display) = window.display_handle() {
                if let RawDisplayHandle::Wayland(display) = display.as_raw() {
                    // SAFETY: the handle comes from a live winit window. The
                    // worker retains that window and is joined before shutdown.
                    let (_, clipboard) = unsafe {
                        copypasta::wayland_clipboard::create_clipboards_from_external(
                            display.display.as_ptr(),
                        )
                    };
                    return Some(Box::new(clipboard));
                }
            }
        }
        let _ = window;
        #[cfg(any(
            target_os = "macos",
            target_os = "windows",
            all(target_os = "linux", feature = "x11")
        ))]
        {
            copypasta::ClipboardContext::new()
                .map(|clipboard| Box::new(clipboard) as Box<dyn ClipboardProvider>)
                .map_err(|error| tracing::warn!(%error, "clipboard is unavailable"))
                .ok()
        }
        #[cfg(all(target_os = "linux", not(feature = "x11")))]
        None
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[derive(Default)]
        struct MemoryClipboard(String);

        impl ClipboardProvider for MemoryClipboard {
            fn get_contents(&mut self) -> Result<String, Box<dyn std::error::Error + Send + Sync>> {
                Ok(self.0.clone())
            }

            fn set_contents(
                &mut self,
                text: String,
            ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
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
            let clipboard =
                DesktopClipboard::start(Box::<MemoryClipboard>::default(), move |id, result| {
                    sender.send((id, result)).unwrap();
                })
                .unwrap();
            for (index, text) in [None, Some("Acacia"), None, Some("refused"), None]
                .into_iter()
                .enumerate()
            {
                assert!(clipboard.request(
                    AcaciaWindowId(index as u64 % 2),
                    WindowClipboardRequestId(index as u64),
                    text.map(str::to_owned)
                ));
            }
            // Dropping the owner drains accepted exchanges and joins its worker.
            drop(clipboard);
            let results: Vec<_> = receiver.into_iter().collect();
            assert_eq!(results.len(), 5);
            for (index, (id, result)) in results.iter().enumerate() {
                assert_eq!(*id, AcaciaWindowId(index as u64 % 2));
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
    }
}
