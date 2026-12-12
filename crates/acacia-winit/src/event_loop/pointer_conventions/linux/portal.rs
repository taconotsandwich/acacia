//! GNOME's double-click interval through the desktop's settings portal,
//! where a Wayland client reads the desktop's settings.

use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

use winit::event_loop::EventLoopProxy;
use zbus::export::futures_core::Stream;
use zbus::zvariant::{OwnedValue, Value};
use zbus::{Connection, MatchRule, MessageStream};

use crate::event_loop::AcaciaEvent;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.gnome.desktop.peripherals.mouse";
const KEY: &str = "double-click";

/// Reads the interval once on a thread of its own, then follows each
/// change, handing every value to the event loop through `proxy`. The
/// thread ends when the portal does not hold the setting, when the session
/// bus or the portal is missing, or once the event loop has closed.
pub(in crate::event_loop) fn watch(proxy: EventLoopProxy<AcaciaEvent>) {
    let spawned = std::thread::Builder::new()
        .name("acacia-desktop-settings".to_string())
        .spawn(move || {
            if let Err(error) = block_on(follow(&proxy)) {
                tracing::debug!(%error, "no double-click interval to follow in the desktop settings portal");
            }
        });
    if let Err(error) = spawned {
        tracing::debug!(%error, "could not start reading the desktop settings portal");
    }
}

async fn follow(proxy: &EventLoopProxy<AcaciaEvent>) -> zbus::Result<()> {
    let connection = Connection::session().await?;
    // Subscribing first keeps a change made between the read and the
    // subscription.
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(PATH)?
        .interface(SETTINGS)?
        .member("SettingChanged")?
        .arg(0, NAMESPACE)?
        .build();
    let changes = MessageStream::for_match_rule(rule, &connection, None).await?;
    let read = connection
        .call_method(Some(PORTAL), PATH, Some(SETTINGS), "ReadOne", &(NAMESPACE, KEY))
        .await
        .and_then(|reply| reply.body().deserialize::<OwnedValue>());
    let AfterRead::Follow(first) = after_read(&read) else {
        // Returning drops the stream, and the subscription with it.
        return read.map(|_| ());
    };
    if !send(proxy, first) {
        return Ok(());
    }
    let mut changes = std::pin::pin!(changes);
    while let Some(message) = std::future::poll_fn(|context| changes.as_mut().poll_next(context)).await {
        let (_, key, value): (String, String, OwnedValue) = message?.body().deserialize()?;
        if key == KEY && !send(proxy, interval(&value)) {
            break;
        }
    }
    Ok(())
}

/// What the thread does once `ReadOne` has answered.
#[derive(Debug, PartialEq)]
pub(in crate::event_loop) enum AfterRead {
    /// The portal holds the setting: hand the loop this interval, then
    /// follow the setting's changes.
    Follow(Option<f64>),
    /// The portal lacks the namespace or the key, so no change of it will
    /// come, or it predates `ReadOne`, or there is no portal: the thread
    /// ends and the common interval stands.
    End,
}

/// What the thread does after `ReadOne` answered `read`.
pub(in crate::event_loop) fn after_read(read: &zbus::Result<OwnedValue>) -> AfterRead {
    match read {
        Ok(value) => AfterRead::Follow(interval(value)),
        Err(_) => AfterRead::End,
    }
}

/// The interval a portal `double-click` value states: an `int32` number of
/// milliseconds. None for anything else, which leaves the common interval.
pub(in crate::event_loop) fn interval(value: &Value<'_>) -> Option<f64> {
    match value {
        Value::I32(millis) if *millis > 0 => Some(f64::from(*millis) / 1000.0),
        _ => None,
    }
}

/// Hands `interval` to the event loop; false once the loop has closed.
fn send(proxy: &EventLoopProxy<AcaciaEvent>, interval: Option<f64>) -> bool {
    proxy.send_event(AcaciaEvent::DoubleClickInterval(interval)).is_ok()
}

/// Runs `future` on this thread. zbus drives the connection on its own
/// executor thread, so the future needs nothing but waking.
fn block_on<F: Future>(future: F) -> F::Output {
    struct Unpark(std::thread::Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::park();
    }
}
