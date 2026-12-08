use std::io;
use std::process::{Command, Stdio};
use std::time::Duration;

use acacia_rhi::SharedTextureMemory;

use crate::FrameDescriptor;
use crate::frame_handles::{FRAME_HANDLES_ENV, FrameHandleReceiver, FrameHandleSender, SharedFrameSlots};

/// Marks this test binary, started again by a test here, as the child.
const CHILD_ENV: &str = "ACACIA_FRAME_HANDLES_TEST_CHILD";
const CHILD_TEST: &str = "tests::frame_handles::the_child_side_of_a_frame_handle_test";
const TIMEOUT: Duration = Duration::from_secs(10);

/// This test binary as the child of a frame handle test.
fn child_command() -> Command {
    let mut command = Command::new(std::env::current_exe().expect("the test binary"));
    command
        .args([CHILD_TEST, "--exact", "--ignored", "--nocapture", "--test-threads=1"])
        .env(CHILD_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    command
}

/// What the child printed, line by line, once it exited successfully.
fn child_report(child: std::process::Child) -> Vec<String> {
    let output = child.wait_with_output().expect("wait for the child");
    let stdout = String::from_utf8(output.stdout).expect("the child prints text");
    assert!(output.status.success(), "the child failed: {stdout}");
    // The harness prints the test's name on the line the first report starts.
    stdout
        .lines()
        .filter_map(|line| line.split_once("frame-handles: ").map(|(_, report)| report))
        .map(str::to_string)
        .collect()
}

fn shared(generation: u64, memories: Vec<SharedTextureMemory>) -> SharedFrameSlots {
    SharedFrameSlots {
        descriptor: FrameDescriptor::new(generation, 64, 32).unwrap(),
        memories,
    }
}

fn layouts(prefix: &str) -> Vec<Vec<u8>> {
    (0..3).map(|index| format!("{prefix}-{index}").into_bytes()).collect()
}

#[test]
#[ignore = "the child process of the frame handle tests"]
fn the_child_side_of_a_frame_handle_test() {
    if std::env::var_os(CHILD_ENV).is_none() {
        return;
    }
    let mut receiver = FrameHandleReceiver::from_env()
        .expect("take the frame handle channel")
        .expect("the editor gave this child a channel");
    let slots = receiver
        .receive(FrameDescriptor::new(2, 64, 32).unwrap(), TIMEOUT)
        .expect("receive generation 2");
    assert_eq!(slots.descriptor.generation(), 2);
    for memory in &slots.memories {
        println!("frame-handles: layout {}", String::from_utf8_lossy(&memory.layout));
    }
    platform::report_memories(slots.memories);
    let late = receiver
        .receive(FrameDescriptor::new(3, 64, 32).unwrap(), Duration::from_millis(300))
        .expect_err("nothing was sent for generation 3");
    println!("frame-handles: generation 3 {:?}", late.kind());
}

#[test]
fn slot_memories_reach_the_child_that_was_spawned_for_them() {
    let mut command = child_command();
    let mut sender = FrameHandleSender::for_child(&mut command).expect("a frame handle channel");
    let child = command.spawn().expect("spawn the child");
    sender.spawned(child.id());
    let slots = platform::Slots::new();

    sender
        .send(&shared(1, slots.memories(&layouts("old"))), TIMEOUT)
        .expect("send generation 1");
    sender
        .send(&shared(2, slots.memories(&layouts("layout"))), TIMEOUT)
        .expect("send generation 2");
    slots.check_reached();
    let report = child_report(child);

    let mut expected = vec![
        "layout layout-0".to_string(),
        "layout layout-1".to_string(),
        "layout layout-2".to_string(),
    ];
    expected.extend(platform::expected_reports());
    expected.push(format!("generation 3 {:?}", io::ErrorKind::TimedOut));
    assert_eq!(report, expected);
}

#[test]
fn a_process_started_without_a_channel_has_none() {
    assert!(std::env::var_os(FRAME_HANDLES_ENV).is_none());
    assert!(
        FrameHandleReceiver::from_env()
            .expect("no channel is no error")
            .is_none()
    );
}

#[test]
fn more_slots_than_a_ring_holds_are_refused() {
    let mut sender = FrameHandleSender::for_child(&mut Command::new("true")).expect("a frame handle channel");
    let slots = platform::Slots::new();
    let mut memories = slots.memories(&layouts("slot"));
    memories.push(memories[0].try_clone().expect("clone a slot memory"));

    let refused = sender
        .send(&shared(1, memories), Duration::from_millis(100))
        .expect_err("four slots are one too many");
    assert_eq!(refused.kind(), io::ErrorKind::InvalidData);
}

/// Marks this test binary, started again by the test it names, as running
/// that test alone.
#[cfg(target_os = "linux")]
const ALONE_ENV: &str = "ACACIA_FRAME_HANDLES_TEST_ALONE";

/// Whether the test named `name` runs here alone, else its outcome there.
/// A child another test here forks while a channel's child end is open
/// holds a copy of it until its own exec, so a check that the end closes
/// runs in a test process of its own, where nothing else starts children.
#[cfg(target_os = "linux")]
fn alone(name: &str) -> bool {
    if std::env::var_os(ALONE_ENV).is_some() {
        return true;
    }
    let output = Command::new(std::env::current_exe().expect("the test binary"))
        .args([name, "--exact", "--test-threads=1"])
        .env(ALONE_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run the test alone");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("1 passed"), "{stdout}");
    false
}

#[cfg(target_os = "linux")]
#[test]
fn spawned_closes_the_hosts_copy_of_the_child_socket() {
    if !alone("tests::frame_handles::spawned_closes_the_hosts_copy_of_the_child_socket") {
        return;
    }
    let mut command = Command::new("true");
    let mut sender = FrameHandleSender::for_child(&mut command).expect("a frame handle channel");
    let mut child = command.spawn().expect("spawn the child");
    sender.spawned(child.id());
    assert!(child.wait().expect("reap the child").success());

    let error = sender
        .send(&shared(1, Vec::new()), Duration::from_millis(50))
        .expect_err("closing the host's child end exposes child exit as broken pipe");
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
}

#[cfg(target_os = "macos")]
#[test]
fn a_hello_from_another_process_than_the_child_is_refused() {
    let mut command = child_command();
    let mut sender = FrameHandleSender::for_child(&mut command).expect("a frame handle channel");
    let mut child = command.spawn().expect("spawn the child");
    // This test process is not the child, so the child's hello is not taken.
    sender.spawned(std::process::id());
    let slots = platform::Slots::new();

    let refused = sender
        .send(&shared(2, slots.memories(&layouts("layout"))), Duration::from_secs(2))
        .expect_err("the child's hello is not this process's");

    assert_eq!(refused.kind(), io::ErrorKind::TimedOut);
    child.kill().expect("stop the child");
    child.wait().expect("reap the child");
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs::File;
    use std::io::{Read, Seek, Write};
    use std::os::fd::{AsFd, OwnedFd};

    use acacia_rhi::{SharedMemoryHandle, SharedTextureMemory};
    use rustix::net::SocketType;

    /// Files standing in for slot memory: the child reads what each holds.
    pub(super) struct Slots(Vec<File>);

    impl Slots {
        pub(super) fn new() -> Self {
            Self(
                (0..3)
                    .map(|index| {
                        let mut file = tempfile::tempfile().expect("a slot file");
                        write!(file, "slot-{index}").expect("fill a slot file");
                        file
                    })
                    .collect(),
            )
        }

        pub(super) fn memories(&self, layouts: &[Vec<u8>]) -> Vec<SharedTextureMemory> {
            self.0
                .iter()
                .zip(layouts)
                .map(|(file, layout)| SharedTextureMemory {
                    layout: layout.clone(),
                    handle: SharedMemoryHandle::Fd(OwnedFd::from(file.try_clone().expect("a second descriptor"))),
                })
                .collect()
        }

        pub(super) fn check_reached(&self) {}
    }

    pub(super) fn report_memories(memories: Vec<SharedTextureMemory>) {
        for memory in memories {
            let SharedMemoryHandle::Fd(fd) = memory.handle;
            let mut file = File::from(fd);
            file.rewind().expect("rewind a slot file");
            let mut contents = String::new();
            file.read_to_string(&mut contents).expect("read a slot file");
            println!("frame-handles: holds {contents}");
        }
        // The editor's end of the pair must not have come along.
        let fds = std::fs::read_dir("/proc/self/fd")
            .expect("list this process's descriptors")
            .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<i32>().ok())
            .collect::<Vec<_>>();
        let sockets = fds
            .into_iter()
            .filter_map(|fd| {
                // SAFETY: only asks what kind of socket the descriptor is; one
                // the listing closed meanwhile is no socket.
                let borrowed = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
                rustix::net::sockopt::socket_type(borrowed.as_fd()).ok()
            })
            .filter(|kind| *kind == SocketType::SEQPACKET)
            .count();
        println!("frame-handles: sequenced sockets {sockets}");
    }

    pub(super) fn expected_reports() -> Vec<String> {
        vec![
            "holds slot-0".to_string(),
            "holds slot-1".to_string(),
            "holds slot-2".to_string(),
            "sequenced sockets 1".to_string(),
        ]
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::mem::size_of;

    use acacia_rhi::{MachSendRight, SharedMemoryHandle, SharedTextureMemory};
    use mach2::kern_return::KERN_SUCCESS;
    use mach2::mach_port::{mach_port_allocate, mach_port_insert_right, mach_port_mod_refs};
    use mach2::message::{
        MACH_MSG_SUCCESS, MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND, MACH_MSGH_BITS, MACH_RCV_MSG,
        MACH_RCV_TIMEOUT, MACH_SEND_MSG, MACH_SEND_TIMEOUT, mach_msg, mach_msg_header_t, mach_msg_trailer_t,
    };
    use mach2::port::{MACH_PORT_NULL, MACH_PORT_RIGHT_RECEIVE, mach_port_t};
    use mach2::traps::mach_task_self;

    /// A message with no body as it is received, with room to spare.
    #[repr(C)]
    #[derive(Default)]
    struct Ping {
        header: mach_msg_header_t,
        trailer: mach_msg_trailer_t,
        slack: [u32; 16],
    }

    /// Ports standing in for slot memory: the child sends a message through
    /// each send right it got, and this side receives them.
    pub(super) struct Slots(Vec<mach_port_t>);

    impl Slots {
        pub(super) fn new() -> Self {
            Self(
                (0..3)
                    .map(|_| {
                        let mut port = MACH_PORT_NULL;
                        // SAFETY: allocates a receive right into `port`.
                        let status =
                            unsafe { mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &mut port) };
                        assert_eq!(status, KERN_SUCCESS);
                        port
                    })
                    .collect(),
            )
        }

        pub(super) fn memories(&self, layouts: &[Vec<u8>]) -> Vec<SharedTextureMemory> {
            self.0
                .iter()
                .zip(layouts)
                .map(|(&port, layout)| {
                    // SAFETY: makes one send right from the receive right
                    // this test holds.
                    let status =
                        unsafe { mach_port_insert_right(mach_task_self(), port, port, MACH_MSG_TYPE_MAKE_SEND) };
                    assert_eq!(status, KERN_SUCCESS);
                    SharedTextureMemory {
                        layout: layout.clone(),
                        // SAFETY: the reference inserted just above.
                        handle: SharedMemoryHandle::MachPort(unsafe { MachSendRight::from_raw(port) }),
                    }
                })
                .collect()
        }

        /// Each port gets the child's message, whose id is the port's index.
        pub(super) fn check_reached(&self) {
            for (index, &port) in self.0.iter().enumerate() {
                let mut message = Ping::default();
                // SAFETY: the buffer holds a header and its trailer, and the
                // receive right outlives the call.
                let status = unsafe {
                    mach_msg(
                        &mut message.header,
                        MACH_RCV_MSG | MACH_RCV_TIMEOUT,
                        0,
                        size_of::<Ping>() as u32,
                        port,
                        10_000,
                        MACH_PORT_NULL,
                    )
                };
                assert_eq!(status, MACH_MSG_SUCCESS, "slot {index} got no message");
                assert_eq!(message.header.msgh_id, 100 + index as i32);
            }
        }
    }

    impl Drop for Slots {
        fn drop(&mut self) {
            for &port in &self.0 {
                // SAFETY: this test owns each receive right.
                unsafe { mach_port_mod_refs(mach_task_self(), port, MACH_PORT_RIGHT_RECEIVE, -1) };
            }
        }
    }

    pub(super) fn report_memories(memories: Vec<SharedTextureMemory>) {
        for (index, memory) in memories.into_iter().enumerate() {
            let SharedMemoryHandle::MachPort(port) = memory.handle else {
                panic!("a slot memory on macOS is a Mach port");
            };
            let mut header = mach_msg_header_t {
                msgh_bits: MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0),
                msgh_size: size_of::<mach_msg_header_t>() as u32,
                msgh_remote_port: port.as_raw(),
                msgh_local_port: MACH_PORT_NULL,
                msgh_voucher_port: MACH_PORT_NULL,
                msgh_id: 100 + index as i32,
            };
            // SAFETY: a complete message sent to a send right this child holds.
            let status = unsafe {
                mach_msg(
                    &mut header,
                    MACH_SEND_MSG | MACH_SEND_TIMEOUT,
                    size_of::<mach_msg_header_t>() as u32,
                    0,
                    MACH_PORT_NULL,
                    10_000,
                    MACH_PORT_NULL,
                )
            };
            println!(
                "frame-handles: sent through slot {index}: {}",
                status == MACH_MSG_SUCCESS
            );
        }
    }

    pub(super) fn expected_reports() -> Vec<String> {
        (0..3).map(|index| format!("sent through slot {index}: true")).collect()
    }
}
