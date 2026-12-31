use super::*;
use acacia_app::engine::{LaunchKey, LaunchValuesState, PublishedValue};
use acacia_benchmark_support::{allocations_during, bytes_allocated_during};
use acacia_ecs::World;
use acacia_scripting_core::error_buffer::{peek_last_error, set_last_error};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    DeferredCommandScope, begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_core_commands,
};

const SECRET: &str = "s3cr3t-t0k3n";

/// Read `key` into `out` through the export.
fn get(key: &[u8], out: &mut [u8]) -> i32 {
    // SAFETY: `key` and `out` are slices passed with their own lengths.
    unsafe { acacia_launch_values_get(key.as_ptr(), key.len() as i32, out.as_mut_ptr(), out.len() as i32) }
}

/// Ask the export for the length of `key`'s value alone.
fn value_len(key: &str) -> i32 {
    // SAFETY: `key` is passed with its own length; a null buffer of length 0 is a size query.
    unsafe { acacia_launch_values_get(key.as_ptr(), key.len() as i32, std::ptr::null_mut(), 0) }
}

/// Read `key` as a caller does: ask for the length, then for the bytes.
fn read(key: &str) -> Option<String> {
    let len = value_len(key);
    if len == NO_VALUE {
        return None;
    }
    let mut bytes = vec![0; usize::try_from(len).expect("the call succeeds")];
    assert_eq!(get(key.as_bytes(), &mut bytes), len);
    Some(String::from_utf8(bytes).expect("a value is UTF-8"))
}

fn publish(key: &[u8], value: &[u8]) -> StatusCode {
    // SAFETY: `key` and `value` are slices passed with their own lengths.
    unsafe { acacia_launch_values_publish(key.as_ptr(), key.len() as i32, value.as_ptr(), value.len() as i32) }
}

fn world_with(values: &[(&str, &str)]) -> World {
    let mut launch = LaunchValues::default();
    for (key, value) in values {
        LaunchValuesState::of_mut(&mut launch).set(LaunchKey::new(key).expect("a valid key"), *value);
    }
    let mut world = World::new();
    world.insert_resource(launch);
    world
}

fn bound<R>(world: &mut World, f: impl FnOnce() -> R) -> R {
    set_last_error("");
    enter_world(world, |_| f()).expect("no world is bound")
}

fn drain(world: &mut World) -> Vec<String> {
    let mut values = world
        .get_resource_mut::<LaunchValues>()
        .expect("the world has launch values");
    LaunchValuesState::of_mut(&mut values)
        .drain_published()
        .map(|published: PublishedValue| published.to_string())
        .collect()
}

#[test]
fn get_reports_the_length_and_writes_only_into_a_buffer_that_holds_the_value() {
    let mut world = world_with(&[("net.listen", "127.0.0.1:0")]);
    bound(&mut world, || {
        assert_eq!(value_len("net.listen"), 11);
        let mut small = [b'#'; 10];
        assert_eq!(get(b"net.listen", &mut small), 11);
        assert_eq!(small, [b'#'; 10]);
        let mut exact = [b'#'; 11];
        assert_eq!(get(b"net.listen", &mut exact), 11);
        assert_eq!(&exact, b"127.0.0.1:0");
        let mut large = [b'#'; 13];
        assert_eq!(get(b"net.listen", &mut large), 11);
        assert_eq!(&large, b"127.0.0.1:0##");
        assert_eq!(peek_last_error(), "");
    });
}

#[test]
fn get_tells_an_absent_value_from_an_empty_one() {
    let mut world = world_with(&[("net.listen", "")]);
    bound(&mut world, || {
        assert_eq!(value_len("net.listen"), 0);
        assert_eq!(read("net.listen").as_deref(), Some(""));
        assert_eq!(value_len("net.connect"), -1);
        assert_eq!(read("net.connect"), None);
        assert_eq!(peek_last_error(), "");
    });
}

#[test]
fn get_reads_text_beyond_ascii() {
    let mut world = world_with(&[("player.name", "Zoë 木 🌳")]);
    bound(&mut world, || {
        assert_eq!(value_len("player.name"), 13);
        assert_eq!(read("player.name").as_deref(), Some("Zoë 木 🌳"));
    });
}

#[test]
fn get_answers_no_value_for_a_key_that_is_not_valid() {
    let mut world = world_with(&[("net.listen", SECRET)]);
    bound(&mut world, || {
        for key in ["", "net", "net.", ".listen", "Net.listen", "net listen", "nét.listen"] {
            assert_eq!(value_len(key), -1, "{key:?}");
        }
        assert_eq!(peek_last_error(), "");
    });
}

#[test]
fn get_answers_no_value_in_a_world_without_launch_values() {
    bound(&mut World::new(), || {
        assert_eq!(value_len("net.listen"), -1);
        assert_eq!(peek_last_error(), "");
    });
}

#[test]
fn get_fails_without_a_world() {
    set_last_error("");
    assert_eq!(value_len("net.listen"), i32::MIN);
    assert_eq!(peek_last_error(), "no world pointer set");
}

#[test]
fn get_refuses_bad_arguments() {
    let mut world = world_with(&[("net.listen", SECRET)]);
    bound(&mut world, || {
        assert_eq!(get(b"net.\xff", &mut [0; 16]), i32::MIN);
        assert!(peek_last_error().starts_with("key_ptr: "), "{}", peek_last_error());

        // SAFETY: a null key with a nonzero length is refused before it is read.
        let status = unsafe { acacia_launch_values_get(std::ptr::null(), 10, std::ptr::null_mut(), 0) };
        assert_eq!(status, i32::MIN);
        assert!(peek_last_error().starts_with("key_ptr: "), "{}", peek_last_error());

        let key = b"net.listen";
        let mut out = [b'#'; 16];
        // SAFETY: `key` is passed with its own length; a negative buffer length is refused before
        // the buffer is written.
        let status = unsafe { acacia_launch_values_get(key.as_ptr(), key.len() as i32, out.as_mut_ptr(), -1) };
        assert_eq!(status, i32::MIN);
        assert!(peek_last_error().starts_with("out_buf: "), "{}", peek_last_error());
        assert_eq!(out, [b'#'; 16]);
    });
}

#[test]
fn publish_sets_the_value_and_queues_it_for_the_host() {
    let mut world = world_with(&[("net.port", "1")]);
    bound(&mut world, || {
        assert_eq!(publish(b"net.port", b"40123"), StatusCode::Ok);
        assert_eq!(publish("player.name".as_bytes(), "Zoë 木".as_bytes()), StatusCode::Ok);
        assert_eq!(publish(b"net.join", b""), StatusCode::Ok);
        assert_eq!(read("net.port").as_deref(), Some("40123"));
        assert_eq!(read("player.name").as_deref(), Some("Zoë 木"));
        assert_eq!(read("net.join").as_deref(), Some(""));
        assert_eq!(peek_last_error(), "");
    });
    assert_eq!(
        drain(&mut world),
        [
            "acacia:published net.port=40123",
            "acacia:published player.name=Zoë 木",
            "acacia:published net.join=",
        ]
    );
}

#[test]
fn publish_refuses_a_key_that_is_not_valid_without_naming_the_value() {
    let mut world = world_with(&[]);
    bound(&mut world, || {
        for key in ["", "token", "Inspect.token"] {
            assert_eq!(publish(key.as_bytes(), SECRET.as_bytes()), StatusCode::InvalidArgument);
            let expected = LaunchKey::new(key).expect_err("not a valid key").to_string();
            assert_eq!(peek_last_error(), expected);
            assert!(!peek_last_error().contains(SECRET));
        }
    });
    assert_eq!(drain(&mut world), [] as [&str; 0]);
}

#[test]
fn publish_refuses_a_control_character_without_naming_the_value() {
    let mut world = world_with(&[("inspect.token", "old")]);
    bound(&mut world, || {
        for control in ["\n", "\r", "\0", "\u{7f}", "\u{85}"] {
            let value = format!("{SECRET}{control}");
            assert_eq!(
                publish(b"inspect.token", value.as_bytes()),
                StatusCode::InvalidArgument,
                "{control:?}"
            );
            assert_eq!(
                peek_last_error(),
                "the value of launch key `inspect.token` holds a control character: a published value is one line \
                 of plain text"
            );
        }
        assert_eq!(read("inspect.token").as_deref(), Some("old"));
    });
    assert_eq!(drain(&mut world), [] as [&str; 0]);
}

#[test]
fn publish_refuses_bad_arguments_without_naming_the_value() {
    let mut world = world_with(&[]);
    bound(&mut world, || {
        assert_eq!(publish(b"net.\xff", SECRET.as_bytes()), StatusCode::InvalidArgument);
        assert!(peek_last_error().starts_with("key_ptr: "), "{}", peek_last_error());

        let mut value = SECRET.as_bytes().to_vec();
        value.push(0xff);
        assert_eq!(publish(b"inspect.token", &value), StatusCode::InvalidArgument);
        assert!(peek_last_error().starts_with("value_ptr: "), "{}", peek_last_error());
        assert!(!peek_last_error().contains(SECRET));

        let key = b"inspect.token";
        // SAFETY: a null value with a nonzero length is refused before it is read.
        let status = unsafe { acacia_launch_values_publish(key.as_ptr(), key.len() as i32, std::ptr::null(), 4) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert!(peek_last_error().starts_with("value_ptr: "), "{}", peek_last_error());
        assert_eq!(read("inspect.token"), None);
    });
    assert_eq!(drain(&mut world), [] as [&str; 0]);
}

#[test]
fn publish_fails_in_a_world_without_launch_values_and_without_a_world() {
    bound(&mut World::new(), || {
        assert_eq!(publish(b"inspect.token", SECRET.as_bytes()), StatusCode::InternalError);
        assert_eq!(peek_last_error(), "LaunchValues resource not found");
        assert_eq!(value_len("inspect.token"), -1);
    });
    set_last_error("");
    assert_eq!(publish(b"inspect.token", SECRET.as_bytes()), StatusCode::InternalError);
    assert_eq!(peek_last_error(), "no world pointer set");
}

#[test]
fn a_deferred_publish_reads_back_at_once_and_reaches_the_world_at_the_flush() {
    let mut world = world_with(&[("net.port", "1"), ("net.listen", "127.0.0.1:0")]);
    enter_world(&mut world, |scope| {
        let deferred = scope.with_mut(|world| DeferredCommandScope::enter_without_write_access(world));
        begin_script_overlay();
        assert_eq!(read("net.port").as_deref(), Some("1"));
        assert_eq!(publish(b"net.port", b"2"), StatusCode::Ok);
        assert_eq!(publish(b"net.join", b"abc"), StatusCode::Ok);
        assert_eq!(publish(b"net.join", b"a\nb"), StatusCode::InvalidArgument);
        assert_eq!(read("net.port").as_deref(), Some("2"));
        assert_eq!(read("net.join").as_deref(), Some("abc"));
        assert_eq!(read("net.listen").as_deref(), Some("127.0.0.1:0"));
        // Another writer publishes to the live values before the flush.
        scope.with_mut(|world| {
            let mut values = world.get_resource_mut::<LaunchValues>().expect("launch values");
            assert_eq!(values.get("net.port"), Some("1"));
            assert_eq!(values.get("net.join"), None);
            values.publish("http.port", "8080").expect("a valid publish");
        });
        deferred.commit();
        end_script_overlay();
        assert_eq!(scope.with_mut(flush_core_commands), StatusCode::Ok);
        assert_eq!(read("net.port").as_deref(), Some("2"));
        assert_eq!(read("net.join").as_deref(), Some("abc"));
    })
    .expect("no world is bound");
    assert_eq!(
        drain(&mut world),
        [
            "acacia:published http.port=8080",
            "acacia:published net.port=2",
            "acacia:published net.join=abc",
        ]
    );
}

#[test]
fn a_dispatch_copies_the_launch_values_for_its_first_write_only() {
    let held = "v".repeat(4096);
    let mut world = world_with(&[("player.story", &held), ("net.port", "1")]);
    let read_without_allocating = |state: &str| {
        let mut out = [0; 8];
        let (length, allocations) = allocations_during(|| get(b"net.port", &mut out));
        assert_eq!(length, 1, "{state}");
        assert_eq!(allocations, 0, "{state}");
    };
    bound(&mut world, || {
        read_without_allocating("immediate");
        begin_script_overlay();
        enter_deferred();
        read_without_allocating("deferred");
        assert_eq!(publish(b"net.port", b"2"), StatusCode::Ok);
        read_without_allocating("after a deferred write");
        let (status, bytes) = bytes_allocated_during(|| publish(b"net.port", b"3"));
        assert_eq!(status, StatusCode::Ok);
        assert!(bytes < held.len(), "a second write allocated {bytes} bytes");
        assert_eq!(read("net.port").as_deref(), Some("3"));
        exit_deferred();
        end_script_overlay();
        clear_commands();
    });
}
