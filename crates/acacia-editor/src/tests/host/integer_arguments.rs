use super::*;
use crate::host::route_args::{host_integer, integer_arg, optional_integer_arg};

const STEP_FRAME: &str = "Acacia.Editor.Session.Application.StepFrame";
const RENDER_FRAME: &str = "Acacia.Editor.Session.Application.RenderFrame";

/// Asserts that `response` refuses `argument` as an invalid argument and
/// names it.
fn assert_refuses(response: &EditorHostResponse, argument: &str) {
    let error = response
        .error
        .as_ref()
        .unwrap_or_else(|| panic!("the route took a bad '{argument}': {response:?}"));
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{}", error.message);
    assert!(error.message.contains(&format!("'{argument}'")), "{}", error.message);
}

#[test]
fn host_integer_reads_whole_numbers_the_target_type_holds() {
    assert_eq!(host_integer::<usize>(&EditorHostValue::U64(3)), Some(3));
    assert_eq!(host_integer::<usize>(&EditorHostValue::I64(3)), Some(3));
    assert_eq!(host_integer::<usize>(&EditorHostValue::F64(3.0)), Some(3));
    assert_eq!(host_integer::<u32>(&EditorHostValue::F64(-0.0)), Some(0));
    assert_eq!(host_integer::<i32>(&EditorHostValue::I64(-7)), Some(-7));
    assert_eq!(host_integer::<i32>(&EditorHostValue::F64(-7.0)), Some(-7));
    assert_eq!(host_integer::<u16>(&EditorHostValue::U64(65_535)), Some(u16::MAX));
    assert_eq!(host_integer::<i64>(&EditorHostValue::U64(1 << 62)), Some(1 << 62));
    assert_eq!(
        host_integer::<i64>(&EditorHostValue::F64(-(2f64.powi(63)))),
        Some(i64::MIN)
    );
    assert_eq!(host_integer::<u64>(&EditorHostValue::F64(2f64.powi(63))), Some(1 << 63));
}

#[test]
fn host_integer_refuses_what_the_target_type_cannot_hold_exactly() {
    for value in [
        EditorHostValue::I64(-1),
        EditorHostValue::F64(-1.0),
        EditorHostValue::F64(1.7),
        EditorHostValue::F64(f64::NAN),
        EditorHostValue::F64(f64::INFINITY),
        EditorHostValue::U64(u64::from(u32::MAX) + 1),
        EditorHostValue::F64(2f64.powi(32)),
        EditorHostValue::String("3".into()),
        EditorHostValue::Bool(true),
        EditorHostValue::Null,
    ] {
        assert_eq!(host_integer::<u32>(&value), None, "{value:?}");
    }
    assert_eq!(
        host_integer::<i32>(&EditorHostValue::I64(i64::from(i32::MIN) - 1)),
        None
    );
    assert_eq!(host_integer::<i64>(&EditorHostValue::U64(u64::MAX)), None);
    assert_eq!(host_integer::<i64>(&EditorHostValue::F64(f64::NEG_INFINITY)), None);
    // 2^64 is the first whole `f64` past `u64`, and -2^63 - 2048 the first
    // one below `i64`.
    assert_eq!(host_integer::<u64>(&EditorHostValue::F64(2f64.powi(64))), None);
    assert_eq!(
        host_integer::<i64>(&EditorHostValue::F64(-(2f64.powi(63) + 2048.0))),
        None
    );
}

#[test]
fn integer_arguments_name_what_they_refuse() {
    let request = EditorHostRequest::new("Acacia.Test.Integers")
        .with_argument("index", EditorHostValue::U64(2))
        .with_argument("negative", EditorHostValue::I64(-2))
        .with_argument("nothing", EditorHostValue::Null);
    assert_eq!(integer_arg::<usize>(&request, "index").unwrap(), 2);
    assert_eq!(optional_integer_arg::<usize>(&request, "index").unwrap(), Some(2));
    assert_eq!(optional_integer_arg::<usize>(&request, "absent").unwrap(), None);
    assert_eq!(optional_integer_arg::<usize>(&request, "nothing").unwrap(), None);
    for (name, refusal) in [
        ("negative", integer_arg::<usize>(&request, "negative").unwrap_err()),
        (
            "negative",
            optional_integer_arg::<usize>(&request, "negative").unwrap_err(),
        ),
        ("absent", integer_arg::<usize>(&request, "absent").unwrap_err()),
        ("nothing", integer_arg::<usize>(&request, "nothing").unwrap_err()),
    ] {
        assert_refuses(&refusal, name);
    }
}

#[test]
fn play_routes_refuse_frame_counts_and_sizes_their_type_cannot_hold() {
    let mut host = EditorFixture::new();
    for frames in [
        EditorHostValue::I64(-1),
        EditorHostValue::F64(2.5),
        EditorHostValue::U64(u64::from(u32::MAX) + 1),
    ] {
        let step = EditorHostRequest::new(STEP_FRAME).with_argument("frames", frames);
        assert_refuses(&host.dispatch(step), "frames");
    }
    for (argument, size) in [
        ("width", EditorHostValue::I64(-1)),
        ("height", EditorHostValue::F64(1.5)),
    ] {
        let render = EditorHostRequest::new(RENDER_FRAME)
            .with_argument("path", "frame.png".into())
            .with_argument(argument, size);
        assert_refuses(&host.dispatch(render), argument);
    }
}

#[test]
fn play_routes_refuse_frame_counts_and_sizes_outside_their_range() {
    let mut host = EditorFixture::new();
    let step = |frames: u64| EditorHostRequest::new(STEP_FRAME).with_argument("frames", frames.into());
    let render = |argument: &str, size: u64| {
        EditorHostRequest::new(RENDER_FRAME)
            .with_argument("path", "frame.png".into())
            .with_argument(argument, size.into())
    };
    let step_range = format!("from 1 to {}", u32::MAX);
    for (request, argument, range) in [
        (step(0), "frames", step_range.as_str()),
        (render("width", 0), "width", "from 1 to 8192"),
        (render("width", 8193), "width", "from 1 to 8192"),
        (render("height", 0), "height", "from 1 to 8192"),
        (render("height", 8193), "height", "from 1 to 8192"),
    ] {
        let response = host.dispatch(request);
        assert_refuses(&response, argument);
        let message = &response.error.as_ref().unwrap().message;
        assert!(message.contains(range), "{message}");
    }
    // The ends of each range reach the play backend, which the fixture
    // lacks, rather than being refused as arguments.
    for request in [
        step(1),
        step(u64::from(u32::MAX)),
        render("width", 1),
        render("width", 8192),
        render("height", 1),
        render("height", 8192),
    ] {
        let response = host.dispatch(request);
        let error = response.error.expect("the fixture has no play backend");
        assert_eq!(error.kind, EditorHostErrorKind::State, "{}", error.message);
    }
}
