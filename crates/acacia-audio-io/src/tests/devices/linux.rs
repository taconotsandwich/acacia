use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use super::{InotifySet, Notifications, WatchKind, WatchSpec, WorkerOptions};
use crate::devices::native::run_watcher_loop;

fn wait_for(message: &str, timeout: Duration, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(predicate(), "{message}");
}

struct ModeReset(PathBuf);

impl Drop for ModeReset {
    fn drop(&mut self) {
        if let Ok(meta) = fs::metadata(&self.0) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&self.0, perms);
        }
    }
}

struct WatcherGuard {
    stopping: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl WatcherGuard {
    fn new(stopping: Arc<AtomicBool>, handle: std::thread::JoinHandle<()>) -> Self {
        Self {
            stopping,
            handle: Some(handle),
        }
    }

    fn unpark(&self) {
        if let Some(handle) = &self.handle {
            handle.thread().unpark();
        }
    }
}

impl Drop for WatcherGuard {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            handle.thread().unpark();
            let _ = handle.join();
        }
    }
}

fn default_test_options() -> WorkerOptions {
    WorkerOptions {
        #[cfg(any(feature = "pulseaudio", feature = "pipewire"))]
        enable_servers: false,
        #[cfg(feature = "pulseaudio")]
        pulse_socket: None,
        #[cfg(feature = "pipewire")]
        pw_socket: None,
    }
}

#[test]
fn inotify_wakes_on_delayed_directory_creation_bursts_attrib_delete_and_stops_cleanly() {
    let temp = tempfile::tempdir().unwrap();
    let dev_snd = temp.path().join("dev").join("snd");
    let runtime_dir = temp.path().join("runtime");
    fs::create_dir_all(&runtime_dir).unwrap();

    let notifications = Notifications::start(
        std::thread::current(),
        vec![
            WatchSpec::new(dev_snd.clone(), WatchKind::AllEvents),
            WatchSpec::new(runtime_dir.clone(), WatchKind::AudioSockets),
        ],
        default_test_options(),
    )
    .unwrap();

    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(notifications.wake_count(), 0);

    File::create(runtime_dir.join("wayland-0.lock")).unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(notifications.wake_count(), 0);

    File::create(runtime_dir.join("pipewire-0")).unwrap();
    wait_for(
        "pipewire socket creation did not wake watcher",
        Duration::from_secs(5),
        || notifications.wake_count() == 1,
    );

    fs::create_dir_all(&dev_snd).unwrap();
    let pcm = dev_snd.join("pcmC0D0p");
    for name in ["controlC0", "pcmC0D0p", "pcmC0D0c", "timer"] {
        File::create(dev_snd.join(name)).unwrap();
    }
    wait_for(
        "delayed /dev/snd creation burst did not wake watcher",
        Duration::from_secs(5),
        || notifications.wake_count() >= 2,
    );
    std::thread::sleep(Duration::from_millis(80));
    let after_burst = notifications.wake_count();
    assert!(
        after_burst <= 3,
        "burst of device node creations must coalesce instead of waking per node: {after_burst}"
    );

    let mut perms = fs::metadata(&pcm).unwrap().permissions();
    perms.set_mode(0o660);
    fs::set_permissions(&pcm, perms).unwrap();
    wait_for(
        "IN_ATTRIB permission change did not wake watcher",
        Duration::from_secs(5),
        || notifications.wake_count() > after_burst,
    );
    let after_attrib = notifications.wake_count();

    fs::remove_file(&pcm).unwrap();
    wait_for(
        "IN_DELETE device removal did not wake watcher",
        Duration::from_secs(5),
        || notifications.wake_count() > after_attrib,
    );

    let wakes = notifications.wake_counter();
    let before_drop = wakes.load(Ordering::Acquire);
    let dropped_at = Instant::now();
    drop(notifications);
    assert!(
        dropped_at.elapsed() < Duration::from_secs(1),
        "dropping Notifications must join immediately via eventfd"
    );
    File::create(dev_snd.join("controlC1")).unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(
        wakes.load(Ordering::Acquire),
        before_drop,
        "dropped Notifications must never emit further wakes"
    );
}

#[test]
fn unwatchable_spec_falls_back_to_polling_and_recovers_when_watchable() {
    let temp = tempfile::tempdir().unwrap();
    let restricted = temp.path().join("restricted");
    fs::create_dir_all(&restricted).unwrap();
    let _reset = ModeReset(restricted.clone());
    let mut locked = fs::metadata(&restricted).unwrap().permissions();
    locked.set_mode(0o000);
    fs::set_permissions(&restricted, locked).unwrap();

    let stopping = Arc::new(AtomicBool::new(false));
    let refreshes = Arc::new(AtomicU64::new(0));
    let covered_flag = Arc::new(AtomicBool::new(true));
    let thread_stop = Arc::clone(&stopping);
    let thread_refreshes = Arc::clone(&refreshes);
    let thread_covered = Arc::clone(&covered_flag);
    let watched = restricted.clone();

    let watcher = WatcherGuard::new(
        Arc::clone(&stopping),
        std::thread::spawn(move || {
            let notifications = Notifications::start(
                std::thread::current(),
                vec![WatchSpec::new(watched, WatchKind::AllEvents)],
                default_test_options(),
            )
            .unwrap();
            run_watcher_loop(
                &thread_stop,
                Duration::from_millis(15),
                || {
                    let covered = notifications.poll_coverage();
                    thread_covered.store(covered, Ordering::Release);
                    covered
                },
                || {
                    thread_refreshes.fetch_add(1, Ordering::AcqRel);
                },
            );
        }),
    );

    // (a) When a spec watch cannot be added (EACCES), watcher must fall back to polling.
    wait_for(
        "watcher with unwatchable spec parked forever instead of polling",
        Duration::from_millis(400),
        || refreshes.load(Ordering::Acquire) >= 4 && !covered_flag.load(Ordering::Acquire),
    );

    // Restoring directory read access lets the next retry attach the watch and park again.
    let mut readable = fs::metadata(&restricted).unwrap().permissions();
    readable.set_mode(0o755);
    fs::set_permissions(&restricted, readable).unwrap();
    wait_for(
        "watcher did not recover coverage once spec became watchable",
        Duration::from_secs(2),
        || covered_flag.load(Ordering::Acquire),
    );
    std::thread::sleep(Duration::from_millis(30));
    let settled = refreshes.load(Ordering::Acquire);
    std::thread::sleep(Duration::from_millis(80));
    assert_eq!(
        refreshes.load(Ordering::Acquire),
        settled,
        "watcher must stop fallback polling once all specs are watched"
    );
    drop(watcher);
}

#[test]
fn ended_worker_wakes_parked_watcher_and_falls_back_to_polling() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("snd");
    fs::create_dir_all(&dir).unwrap();

    let stopping = Arc::new(AtomicBool::new(false));
    let refreshes = Arc::new(AtomicU64::new(0));
    let trigger_failure = Arc::new(AtomicBool::new(false));
    let injected = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stopping);
    let thread_refreshes = Arc::clone(&refreshes);
    let thread_trigger = Arc::clone(&trigger_failure);
    let thread_injected = Arc::clone(&injected);
    let watched = dir.clone();

    let watcher = WatcherGuard::new(
        Arc::clone(&stopping),
        std::thread::spawn(move || {
            let notifications = Notifications::start(
                std::thread::current(),
                vec![WatchSpec::new(watched, WatchKind::AllEvents)],
                default_test_options(),
            )
            .unwrap();
            run_watcher_loop(
                &thread_stop,
                Duration::from_millis(15),
                || {
                    if thread_trigger.load(Ordering::Acquire) && !thread_injected.swap(true, Ordering::AcqRel) {
                        notifications.inject_drain_error();
                    }
                    notifications.poll_coverage()
                },
                || {
                    thread_refreshes.fetch_add(1, Ordering::AcqRel);
                },
            );
        }),
    );

    wait_for("initial watcher refresh did not run", Duration::from_secs(2), || {
        refreshes.load(Ordering::Acquire) == 1
    });
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(refreshes.load(Ordering::Acquire), 1);

    // Arm the drain error, wake watcher once so inject_drain_error runs and parks,
    // then touch a watched file so the worker hits EIO in inotify.drain().
    trigger_failure.store(true, Ordering::Release);
    watcher.unpark();
    wait_for("drain error was not armed", Duration::from_secs(2), || {
        injected.load(Ordering::Acquire) && refreshes.load(Ordering::Acquire) == 2
    });
    File::create(dir.join("pcmC0D0p")).unwrap();

    // (b) Worker failure must exit cleanly without busy-spinning and wake the
    // parked watcher into fallback polling.
    wait_for(
        "ended worker left watcher parked instead of switching to fallback polling",
        Duration::from_millis(400),
        || refreshes.load(Ordering::Acquire) >= 6,
    );
    drop(watcher);
}

#[test]
fn inotify_queue_overflow_marks_relevant_change_and_reconciles() {
    let temp = tempfile::tempdir().unwrap();
    let mut set = InotifySet::new(vec![WatchSpec::new(temp.path().to_path_buf(), WatchKind::AllEvents)]).unwrap();
    let (relevant, socket_changed, reconcile) = set.classify_event(-1, libc::IN_Q_OVERFLOW, None);
    assert!(
        relevant && socket_changed && reconcile,
        "IN_Q_OVERFLOW with wd -1 must trigger enumeration and watch reconciliation"
    );
}

#[cfg(feature = "pulseaudio")]
mod pulse_tests {
    use std::fs;
    use std::io::BufReader;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use pulseaudio::protocol::{
        self, AuthReply, Command, MAX_VERSION, SetClientNameReply, SubscriptionEvent, SubscriptionEventFacility,
        SubscriptionEventType, SubscriptionMask,
    };

    use super::{Notifications, WatchKind, WatchSpec, WatcherGuard, WorkerOptions, run_watcher_loop, wait_for};

    fn complete_pulse_handshake(stream: &mut UnixStream) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let (seq, cmd) = protocol::read_command_message(&mut reader, MAX_VERSION).unwrap();
        assert!(matches!(cmd, Command::Auth(_)));
        let auth_reply = AuthReply {
            version: MAX_VERSION,
            use_shm: false,
            use_memfd: false,
        };
        protocol::write_reply_message(stream, seq, &auth_reply, MAX_VERSION).unwrap();

        let (seq, cmd) = protocol::read_command_message(&mut reader, MAX_VERSION).unwrap();
        assert!(matches!(cmd, Command::SetClientName(_)));
        protocol::write_reply_message(stream, seq, &SetClientNameReply { client_id: 1 }, MAX_VERSION).unwrap();

        let (seq, cmd) = protocol::read_command_message(&mut reader, MAX_VERSION).unwrap();
        match cmd {
            Command::Subscribe(mask) => {
                assert!(mask.contains(
                    SubscriptionMask::SINK
                        | SubscriptionMask::SOURCE
                        | SubscriptionMask::SERVER
                        | SubscriptionMask::CARD
                ));
            }
            other => panic!("expected Subscribe, got {other:?}"),
        }
        protocol::write_ack_message(stream, seq).unwrap();
    }

    fn send_event(stream: &mut UnixStream, facility: SubscriptionEventFacility, kind: SubscriptionEventType) {
        let event = SubscriptionEvent {
            event_facility: facility,
            event_type: kind,
            index: Some(1),
        };
        protocol::write_command_message(stream, u32::MAX, &Command::SubscribeEvent(event), MAX_VERSION).unwrap();
    }

    #[test]
    fn pulseaudio_wakes_only_on_device_add_remove_and_server_change() {
        let temp = tempfile::tempdir().unwrap();
        let socket_path = temp.path().join("native");
        let listener = UnixListener::bind(&socket_path).unwrap();
        let (step_tx, step_rx) = mpsc::channel::<(SubscriptionEventFacility, SubscriptionEventType)>();
        let (ready_tx, ready_rx) = mpsc::channel::<()>();

        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            complete_pulse_handshake(&mut stream);
            ready_tx.send(()).unwrap();
            while let Ok((facility, kind)) = step_rx.recv() {
                send_event(&mut stream, facility, kind);
            }
        });

        let watch_dir = temp.path().join("empty");
        fs::create_dir_all(&watch_dir).unwrap();
        let notifications = Notifications::start(
            std::thread::current(),
            vec![WatchSpec::new(watch_dir, WatchKind::AllEvents)],
            WorkerOptions {
                enable_servers: false,
                pulse_socket: Some(socket_path),
                #[cfg(feature = "pipewire")]
                pw_socket: None,
            },
        )
        .unwrap();

        ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        wait_for(
            "PulseAudio subscription should report covered",
            Duration::from_secs(2),
            || notifications.poll_coverage(),
        );
        let base = notifications.wake_count();

        // Volume/mute/running state changes on sinks, sources, and cards must NOT wake enumeration.
        step_tx
            .send((SubscriptionEventFacility::Sink, SubscriptionEventType::Changed))
            .unwrap();
        step_tx
            .send((SubscriptionEventFacility::Source, SubscriptionEventType::Changed))
            .unwrap();
        step_tx
            .send((SubscriptionEventFacility::Card, SubscriptionEventType::Changed))
            .unwrap();
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(
            notifications.wake_count(),
            base,
            "Sink/Source/Card Changed events must not wake full host enumeration"
        );

        // Server::Changed (default sink/source change) and New/Removed on Sink/Source/Card must wake.
        step_tx
            .send((SubscriptionEventFacility::Server, SubscriptionEventType::Changed))
            .unwrap();
        wait_for("Server::Changed did not wake watcher", Duration::from_secs(2), || {
            notifications.wake_count() == base + 1
        });

        step_tx
            .send((SubscriptionEventFacility::Sink, SubscriptionEventType::New))
            .unwrap();
        wait_for("Sink::New did not wake watcher", Duration::from_secs(2), || {
            notifications.wake_count() == base + 2
        });

        step_tx
            .send((SubscriptionEventFacility::Card, SubscriptionEventType::Removed))
            .unwrap();
        wait_for("Card::Removed did not wake watcher", Duration::from_secs(2), || {
            notifications.wake_count() == base + 3
        });

        drop(step_tx);
        drop(notifications);
        server.join().unwrap();
    }

    #[test]
    fn stalled_first_pulseaudio_handshake_retries_and_subscribes_without_file_events() {
        let temp = tempfile::tempdir().unwrap();
        let socket_path = temp.path().join("native");
        let listener = UnixListener::bind(&socket_path).unwrap();
        let (subscribed_tx, subscribed_rx) = mpsc::channel::<()>();
        let (emit_tx, emit_rx) = mpsc::channel::<()>();

        let server = std::thread::spawn(move || {
            // First connection stalls past HANDSHAKE_TIMEOUT (500 ms).
            let (first, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_millis(650));
            drop(first);

            // Second connection succeeds without any filesystem event on socket_path.
            let (mut second, _) = listener.accept().unwrap();
            complete_pulse_handshake(&mut second);
            subscribed_tx.send(()).unwrap();
            let _ = emit_rx.recv();
            send_event(&mut second, SubscriptionEventFacility::Sink, SubscriptionEventType::New);
            let mut buf = [0u8; 8];
            let _ = std::io::Read::read(&mut second, &mut buf);
        });

        let watch_dir = temp.path().join("empty");
        fs::create_dir_all(&watch_dir).unwrap();
        let stopping = Arc::new(AtomicBool::new(false));
        let refreshes = Arc::new(AtomicU64::new(0));
        let covered = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stopping);
        let thread_refreshes = Arc::clone(&refreshes);
        let thread_covered = Arc::clone(&covered);

        let watcher = WatcherGuard::new(
            Arc::clone(&stopping),
            std::thread::spawn(move || {
                let notifications = Notifications::start(
                    std::thread::current(),
                    vec![WatchSpec::new(watch_dir, WatchKind::AllEvents)],
                    WorkerOptions {
                        enable_servers: false,
                        pulse_socket: Some(socket_path),
                        #[cfg(feature = "pipewire")]
                        pw_socket: None,
                    },
                )
                .unwrap();
                run_watcher_loop(
                    &thread_stop,
                    Duration::from_millis(40),
                    || {
                        let ok = notifications.poll_coverage();
                        thread_covered.store(ok, Ordering::Release);
                        ok
                    },
                    || {
                        thread_refreshes.fetch_add(1, Ordering::AcqRel);
                    },
                );
            }),
        );

        // (c) Must retry and subscribe on second attempt without any file event.
        assert!(
            subscribed_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
            "PulseAudio subscriber never retried after initial stalled handshake"
        );
        wait_for(
            "coverage did not become true after retry",
            Duration::from_secs(2),
            || covered.load(Ordering::Acquire),
        );
        std::thread::sleep(Duration::from_millis(60));
        let parked_refreshes = refreshes.load(Ordering::Acquire);
        emit_tx.send(()).unwrap();
        wait_for(
            "event on retried PulseAudio subscription did not wake watcher",
            Duration::from_secs(2),
            || refreshes.load(Ordering::Acquire) > parked_refreshes,
        );

        drop(watcher);
        server.join().unwrap();
    }

    #[test]
    fn pulseaudio_disconnect_and_restart_on_same_socket_resubscribes_without_file_events() {
        let temp = tempfile::tempdir().unwrap();
        let socket_path = temp.path().join("native");
        let listener = UnixListener::bind(&socket_path).unwrap();
        let (first_up_tx, first_up_rx) = mpsc::channel::<()>();
        let (drop_first_tx, drop_first_rx) = mpsc::channel::<()>();
        let (reconnected_tx, reconnected_rx) = mpsc::channel::<()>();
        let (emit_tx, emit_rx) = mpsc::channel::<()>();

        let server = std::thread::spawn(move || {
            let (mut first, _) = listener.accept().unwrap();
            complete_pulse_handshake(&mut first);
            first_up_tx.send(()).unwrap();
            drop_first_rx.recv().unwrap();
            drop(first);

            // Simulate socket-activated restart: immediate reconnect stalls while daemon boots.
            let (stalled, _) = listener.accept().unwrap();
            std::thread::sleep(Duration::from_millis(650));
            drop(stalled);

            // Subsequent retry on the exact same socket path succeeds.
            let (mut third, _) = listener.accept().unwrap();
            complete_pulse_handshake(&mut third);
            reconnected_tx.send(()).unwrap();
            let _ = emit_rx.recv();
            send_event(
                &mut third,
                SubscriptionEventFacility::Server,
                SubscriptionEventType::Changed,
            );
            let mut buf = [0u8; 8];
            let _ = std::io::Read::read(&mut third, &mut buf);
        });

        let watch_dir = temp.path().join("empty");
        fs::create_dir_all(&watch_dir).unwrap();
        let stopping = Arc::new(AtomicBool::new(false));
        let refreshes = Arc::new(AtomicU64::new(0));
        let covered = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stopping);
        let thread_refreshes = Arc::clone(&refreshes);
        let thread_covered = Arc::clone(&covered);

        let watcher = WatcherGuard::new(
            Arc::clone(&stopping),
            std::thread::spawn(move || {
                let notifications = Notifications::start(
                    std::thread::current(),
                    vec![WatchSpec::new(watch_dir, WatchKind::AllEvents)],
                    WorkerOptions {
                        enable_servers: false,
                        pulse_socket: Some(socket_path),
                        #[cfg(feature = "pipewire")]
                        pw_socket: None,
                    },
                )
                .unwrap();
                run_watcher_loop(
                    &thread_stop,
                    Duration::from_millis(40),
                    || {
                        let ok = notifications.poll_coverage();
                        thread_covered.store(ok, Ordering::Release);
                        ok
                    },
                    || {
                        thread_refreshes.fetch_add(1, Ordering::AcqRel);
                    },
                );
            }),
        );

        first_up_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        wait_for(
            "initial PulseAudio connection not covered",
            Duration::from_secs(2),
            || covered.load(Ordering::Acquire),
        );

        // Disconnect first session on the same socket path (systemd socket activation).
        drop_first_tx.send(()).unwrap();
        assert!(
            reconnected_rx.recv_timeout(Duration::from_secs(2)).is_ok(),
            "PulseAudio subscriber did not resubscribe on the same socket after restart"
        );
        wait_for(
            "coverage did not recover after reconnect",
            Duration::from_secs(2),
            || covered.load(Ordering::Acquire),
        );
        std::thread::sleep(Duration::from_millis(60));
        let before_event = refreshes.load(Ordering::Acquire);
        emit_tx.send(()).unwrap();
        wait_for(
            "reconnected PulseAudio session did not deliver Server::Changed",
            Duration::from_secs(2),
            || refreshes.load(Ordering::Acquire) > before_event,
        );

        drop(watcher);
        server.join().unwrap();
    }
}

#[cfg(feature = "pipewire")]
#[test]
fn pipewire_coverage_tracks_socket_presence_and_ignores_stream_nodes() {
    use std::os::unix::net::UnixListener;

    for device_class in [
        "Audio/Sink",
        "Audio/Source",
        "Audio/Duplex",
        "Audio/Sink/Internal",
        "Audio/Source/Internal",
        "Audio/Duplex/Internal",
    ] {
        assert!(
            super::pipewire::is_audio_device_class(Some(device_class)),
            "{device_class} must be watched as an audio device"
        );
    }
    for non_device in [
        Some("Stream/Output/Audio"),
        Some("Stream/Input/Audio"),
        Some("Video/Source"),
        None,
    ] {
        assert!(
            !super::pipewire::is_audio_device_class(non_device),
            "{non_device:?} must not trigger audio device re-enumeration"
        );
    }

    let temp = tempfile::tempdir().unwrap();
    let watched_dir = temp.path().join("watched");
    let unwatched_dir = temp.path().join("unwatched");
    fs::create_dir_all(&watched_dir).unwrap();
    fs::create_dir_all(&unwatched_dir).unwrap();
    let pw_sock = unwatched_dir.join("pipewire-0");

    let notifications = Notifications::start(
        std::thread::current(),
        vec![WatchSpec::new(watched_dir, WatchKind::AudioSockets)],
        WorkerOptions {
            enable_servers: false,
            #[cfg(feature = "pulseaudio")]
            pulse_socket: None,
            pw_socket: Some(pw_sock.clone()),
        },
    )
    .unwrap();

    // A machine without a PipeWire socket is covered and produces 0 wakeups.
    std::thread::sleep(Duration::from_millis(80));
    assert!(notifications.poll_coverage());
    assert_eq!(notifications.wake_count(), 0);

    // Force a retry check after a silent socket appears without any inotify event.
    let silent = UnixListener::bind(&pw_sock).unwrap();
    notifications.coverage.request_retry();
    wait_for(
        "unsubscribed existing PipeWire socket must mark coverage false",
        Duration::from_millis(500),
        || !notifications.poll_coverage(),
    );

    // Removing the socket restores coverage via poll_coverage() retries without file events.
    drop(silent);
    fs::remove_file(&pw_sock).unwrap();
    wait_for(
        "removing PipeWire socket must restore coverage",
        Duration::from_secs(2),
        || notifications.poll_coverage(),
    );
}
