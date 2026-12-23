use std::sync::{Arc, Mutex};

use tracing_subscriber::layer::SubscriberExt;

use super::*;

const SECRET: &str = "hunter2";

fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs.iter().map(|(name, value)| (name.into(), value.into())).collect()
}

/// The arguments of a process, its program name first.
fn args(arguments: &[&str]) -> Vec<OsString> {
    std::iter::once("game")
        .chain(arguments.iter().copied())
        .map(OsString::from)
        .collect()
}

fn from_args(arguments: &[&str]) -> LaunchValues {
    launch_values([], args(arguments)).unwrap()
}

#[test]
fn an_argument_beats_the_environment_and_the_last_argument_wins() {
    let environment = vars(&[
        ("ACACIA_NET_LISTEN", "from-env"),
        ("ACACIA_DATA_DIR", " /packed/data "),
        ("PATH", "/bin"),
    ]);

    let values = launch_values(environment.clone(), args(&[])).unwrap();
    assert_eq!(values.get("net.listen"), Some("from-env"));
    assert_eq!(values.get("data.dir"), Some("/packed/data"));

    let values = launch_values(environment.clone(), args(&["--set", "net.listen=first"])).unwrap();
    assert_eq!(values.get("net.listen"), Some("first"));
    assert_eq!(values.get("data.dir"), Some("/packed/data"));

    let both = ["--set=net.listen=first", "--set", "net.listen=second"];
    let values = launch_values(environment.clone(), args(&both)).unwrap();
    assert_eq!(values.get("net.listen"), Some("second"));

    let both = ["--set", "net.listen=first", "--set=net.listen=second"];
    let values = launch_values(environment, args(&both)).unwrap();
    assert_eq!(values.get("net.listen"), Some("second"));
}

#[test]
fn a_set_value_is_everything_after_the_first_equals_sign() {
    let values = from_args(&["--set", "game.query= a=b ", "--set=game.mode="]);
    assert_eq!(values.get("game.query"), Some(" a=b "));
    assert_eq!(values.get("game.mode"), Some(""));
}

#[test]
fn an_unknown_argument_is_left_alone_and_the_program_name_is_not_read() {
    let values = from_args(&[
        "level.one=1",
        "--settings",
        "game.mode=x",
        "-v",
        "--set",
        "net.listen=here",
        "--inspector=x",
    ]);
    assert_eq!(values.get("net.listen"), Some("here"));
    for key in ["level.one", "game.mode", "inspect.listen"] {
        assert_eq!(values.get(key), None, "{key}");
    }

    let program = vec!["--set=net.listen=here".into()];
    assert_eq!(launch_values([], program).unwrap().get("net.listen"), None);
}

#[test]
fn a_malformed_set_fails_and_names_the_key_at_most() {
    for (arguments, expected) in [
        (&["--set"][..], LaunchValueError::MissingKey),
        (&["--set="], LaunchValueError::MissingKey),
        (&["--set", SECRET], LaunchValueError::MissingKey),
        (
            &["--set", "inspect.token"],
            LaunchValueError::MissingValue {
                key: "inspect.token".to_owned(),
            },
        ),
        (
            &["--set=Inspect.Token=hunter2"],
            LaunchValueError::InvalidKey {
                key: "Inspect.Token".to_owned(),
            },
        ),
        (
            &["--set", "net.listen=fine", "--set", "token=hunter2"],
            LaunchValueError::InvalidKey {
                key: "token".to_owned(),
            },
        ),
    ] {
        let error = launch_values([], args(arguments)).unwrap_err();
        assert_eq!(error, expected, "{arguments:?}");
        assert!(!format!("{error} {error:?}").contains(SECRET), "{error:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_set_value_that_is_not_utf8_fails_and_names_its_key() {
    use std::os::unix::ffi::OsStringExt;

    let raw = |text: &[u8]| OsString::from_vec(text.to_vec());
    for arguments in [
        vec!["game".into(), "--set".into(), raw(b"inspect.token=hunter2\xff")],
        vec!["game".into(), raw(b"--set=inspect.token=hunter2\xff")],
    ] {
        let error = launch_values([], arguments).unwrap_err();
        assert_eq!(
            error,
            LaunchValueError::NotUtf8 {
                key: "inspect.token".to_owned()
            }
        );
        assert!(!format!("{error} {error:?}").contains(SECRET), "{error:?}");
    }

    let error = launch_values([], vec!["game".into(), "--set".into(), raw(b"inspect\xff=hunter2")]).unwrap_err();
    assert!(matches!(error, LaunchValueError::InvalidKey { .. }), "{error:?}");
    assert!(!format!("{error} {error:?}").contains(SECRET), "{error:?}");
}

#[test]
fn inspect_sets_its_listen_address() {
    for (arguments, address) in [
        (&["--inspect"][..], "127.0.0.1:0"),
        (&["--inspect="], "127.0.0.1:0"),
        (&["--inspect", " "], "127.0.0.1:0"),
        (&["--inspect", "--other"], "127.0.0.1:0"),
        (&["--inspect", "127.0.0.1:9200"], "127.0.0.1:9200"),
        (&["--inspect=127.0.0.1:9100"], "127.0.0.1:9100"),
        (&["--inspect", "127.0.0.1:1", "--inspect=127.0.0.1:2"], "127.0.0.1:2"),
        (
            &["--set", "inspect.listen=127.0.0.1:1", "--inspect", "127.0.0.1:2"],
            "127.0.0.1:2",
        ),
        (&["--set=inspect.listen=127.0.0.1:1", "--inspect"], "127.0.0.1:0"),
        (
            &["--inspect", "127.0.0.1:2", "--set", "inspect.listen=127.0.0.1:1"],
            "127.0.0.1:1",
        ),
    ] {
        let environment = vars(&[("ACACIA_INSPECT_LISTEN", "127.0.0.1:7")]);
        let values = launch_values(environment, args(arguments)).unwrap();
        assert_eq!(values.get(INSPECT_LISTEN), Some(address), "{arguments:?}");
    }
}

#[test]
fn an_argument_after_a_bare_inspect_is_still_read() {
    let values = from_args(&["--inspect", "--set", "net.listen=here"]);
    assert_eq!(values.get(INSPECT_LISTEN), Some("127.0.0.1:0"));
    assert_eq!(values.get("net.listen"), Some("here"));
}

/// What `key` is for a process with `values` once its build's one packed value,
/// `net.listen=packed`, is under them.
fn over_packed(mut values: LaunchValues) -> Option<String> {
    let packed = [(LaunchKey::new("net.listen").unwrap(), "packed".to_owned())];
    add_packed_launch_values(&mut values, &packed);
    values.get("net.listen").map(str::to_owned)
}

#[test]
fn a_packed_value_counts_when_the_process_says_nothing_about_its_key() {
    let values = launch_values(
        vars(&[("ACACIA_NET_CONNECT", "env")]),
        args(&["--set", "game.mode=set"]),
    )
    .unwrap();
    assert_eq!(over_packed(values.clone()).as_deref(), Some("packed"));

    let packed =
        [("net.listen", "a"), ("test.mode", "b")].map(|(key, value)| (LaunchKey::new(key).unwrap(), value.to_owned()));
    let mut both = values;
    add_packed_launch_values(&mut both, &packed);
    for (key, value) in [
        ("net.listen", "a"),
        ("test.mode", "b"),
        ("net.connect", "env"),
        ("game.mode", "set"),
    ] {
        assert_eq!(both.get(key), Some(value), "{key}");
    }
}

#[test]
fn the_environment_beats_a_packed_value() {
    let values = launch_values(vars(&[("ACACIA_NET_LISTEN", "env")]), args(&[])).unwrap();
    assert_eq!(over_packed(values).as_deref(), Some("env"));
}

#[test]
fn an_argument_beats_a_packed_value() {
    assert_eq!(
        over_packed(from_args(&["--set", "net.listen=set"])).as_deref(),
        Some("set")
    );
}

#[test]
fn a_blank_argument_turns_a_packed_value_off() {
    assert_eq!(over_packed(from_args(&["--set", "net.listen="])).as_deref(), Some(""));
}

#[test]
fn a_blank_variable_is_no_value_and_leaves_the_packed_one() {
    let values = launch_values(vars(&[("ACACIA_NET_LISTEN", " ")]), args(&[])).unwrap();
    assert_eq!(over_packed(values).as_deref(), Some("packed"));
}

/// The WARN lines a subscriber saw.
#[derive(Clone, Default)]
struct Warnings(Arc<Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Warnings {
    fn on_event(&self, event: &tracing::Event<'_>, _context: tracing_subscriber::layer::Context<'_, S>) {
        struct Message<'a>(&'a mut String);
        impl tracing::field::Visit for Message<'_> {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0.push_str(&format!("{}={value:?};", field.name()));
            }
        }

        if *event.metadata().level() == tracing::Level::WARN {
            let mut line = String::new();
            event.record(&mut Message(&mut line));
            self.0.lock().unwrap().push(line);
        }
    }
}

#[test]
fn a_launch_file_beats_the_environment_and_skips_a_malformed_line() {
    let environment = vars(&[
        ("ACACIA_INSPECT_LISTEN", "127.0.0.1:7"),
        ("ACACIA_NET_LISTEN", "from-env"),
        ("ACACIA_GAME_MODE", "from-env"),
    ]);
    let file = "\n inspect.listen=127.0.0.1:9001 \r\nhunter2\ngame.mode=\nToken=hunter2\n\
                game.name = Acacia\ngame.name= Acacia \nnet.listen=first\nnet.listen=last";
    let warnings = Warnings::default();
    let values = tracing::subscriber::with_default(tracing_subscriber::registry().with(warnings.clone()), || {
        launch_file_values(environment, file)
    });

    assert_eq!(values.get("inspect.listen"), Some("127.0.0.1:9001"));
    assert_eq!(values.get("net.listen"), Some("last"));
    assert_eq!(values.get("game.mode"), Some("from-env"));
    assert_eq!(values.get("game.name"), Some("Acacia"));
    assert_eq!(
        *warnings.0.lock().unwrap(),
        [3, 5, 6].map(|line| format!("message=skipped line {line} of the launch file: it is no `<key>=<value>`;"))
    );
}

/// The keys and values `address` sets, and the warnings that reading it logs.
fn from_page(address: &str, keys: &[&str]) -> (Vec<Option<String>>, Vec<String>) {
    let warnings = Warnings::default();
    let values = tracing::subscriber::with_default(tracing_subscriber::registry().with(warnings.clone()), || {
        page_launch_values(address)
    });
    let values = keys.iter().map(|key| values.get(key).map(str::to_owned)).collect();
    let warnings = warnings.0.lock().unwrap().clone();
    (values, warnings)
}

#[test]
fn a_page_address_sets_the_launch_keys_in_its_query() {
    let (values, warnings) = from_page(
        "https://example.com/play/index.html?net.connect=wss%3A%2F%2Fexample.com%2Facacia&instance.name=player-2",
        &["net.connect", "instance.name"],
    );
    assert_eq!(
        values,
        [Some("wss://example.com/acacia".to_owned()), Some("player-2".to_owned())]
    );
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_page_value_is_percent_encoded_text_with_plus_for_a_space() {
    for (encoded, value) in [
        ("a+b%20c%2Bd", "a b c+d"),
        ("a=b==", "a=b=="),
        ("a%3Db%26game.other%3D1", "a=b&game.other=1"),
        ("gr%C3%BC%c3%9fe%20%F0%9F%8C%B3", "gr\u{fc}\u{df}e \u{1f333}"),
        ("gr\u{fc}n", "gr\u{fc}n"),
        ("what?", "what?"),
        ("100%25", "100%"),
        ("%2525", "%25"),
        ("", ""),
    ] {
        let (values, warnings) = from_page(
            &format!("http://localhost/?game.value={encoded}"),
            &["game.value", "game.other"],
        );
        assert_eq!(values, [Some(value.to_owned()), None], "{encoded}");
        assert!(warnings.is_empty(), "{encoded}: {warnings:?}");
    }
    assert_eq!(
        from_page("http://localhost/?game.value", &["game.value"]).0,
        [Some(String::new())]
    );
}

#[test]
fn an_address_without_a_launch_key_sets_nothing_and_logs_nothing() {
    for address in [
        "",
        "?",
        "http://localhost/",
        "http://localhost/?",
        "http://localhost/?&&=&=x",
        "http://localhost/game.value=1&game.value=2",
        "http://localhost/#game.value=1",
        "http://localhost/#?game.value=1",
        "http://localhost/?utm_source=mail&fbclid=%ZZ&server=here&Game.Value=1&game%2Evalue=1",
    ] {
        let warnings = Warnings::default();
        let values = tracing::subscriber::with_default(tracing_subscriber::registry().with(warnings.clone()), || {
            page_launch_values(address)
        });
        assert_eq!(
            format!("{values:?}"),
            format!("{:?}", LaunchValues::default()),
            "{address}"
        );
        assert!(warnings.0.lock().unwrap().is_empty(), "{address}");
    }
}

#[test]
fn a_parameter_that_is_no_launch_key_leaves_the_others_in_place() {
    let (values, warnings) = from_page(
        "http://localhost/?utm_source=mail&game.first=1&&server=here&game.last=2#game.first=3",
        &["game.first", "game.last", "server", "utm_source"],
    );
    assert_eq!(values, [Some("1".to_owned()), Some("2".to_owned()), None, None]);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn the_later_of_two_page_parameters_with_one_key_counts() {
    let (values, _) = from_page("http://localhost/?game.value=1&game.value=2", &["game.value"]);
    assert_eq!(values, [Some("2".to_owned())]);
    let (values, _) = from_page("http://localhost/?game.value=1&game.value=", &["game.value"]);
    assert_eq!(values, [Some(String::new())]);
}

#[test]
fn a_page_value_that_cannot_be_decoded_is_skipped_and_the_warning_names_only_its_key() {
    for broken in [
        "hunter2%",
        "hunter2%4",
        "hunter2%4x",
        "hunter2%x4",
        "hunter2%+41",
        "hunter2%FF",
        "hunter2%C3",
    ] {
        let (values, warnings) = from_page(
            &format!("http://localhost/?game.first=1&inspect.token={broken}&game.last=2"),
            &["game.first", "inspect.token", "game.last"],
        );
        assert_eq!(values, [Some("1".to_owned()), None, Some("2".to_owned())], "{broken}");
        assert_eq!(
            warnings,
            ["message=skipped launch key `inspect.token` of the page address: its value is no percent-encoded UTF-8;"],
            "{broken}"
        );
    }

    let (values, warnings) = from_page("http://localhost/?game.value=1&game.value=%", &["game.value"]);
    assert_eq!(
        values,
        [Some("1".to_owned())],
        "a skipped value leaves the earlier one in place"
    );
    assert_eq!(warnings.len(), 1);
}

#[test]
fn a_setting_is_trimmed_and_blank_means_unset() {
    let values = from_args(&["--set", "data.dir= /packed/data ", "--set", "inspect.token= "]);
    assert_eq!(launch_value(&values, DATA_DIR), Some("/packed/data"));
    assert_eq!(launch_value(&values, "inspect.token"), None);
    assert_eq!(launch_value(&values, "inspect.listen"), None);
}

#[test]
fn published_values_are_taken_once_in_publish_order() {
    let mut world = World::new();
    assert!(take_published(&mut world).is_empty());

    world.insert_resource(LaunchValues::default());
    assert!(take_published(&mut world).is_empty());

    let values = world.resource_mut::<LaunchValues>();
    values.publish("net.bound.ws", "127.0.0.1:2").unwrap();
    values.publish("net.bound.quic", "127.0.0.1:1").unwrap();
    let lines: Vec<String> = take_published(&mut world).iter().map(ToString::to_string).collect();
    assert_eq!(
        lines,
        [
            "acacia:published net.bound.ws=127.0.0.1:2",
            "acacia:published net.bound.quic=127.0.0.1:1",
        ]
    );
    assert!(take_published(&mut world).is_empty());
    assert_eq!(
        world.resource::<LaunchValues>().get("net.bound.ws"),
        Some("127.0.0.1:2")
    );
}

#[cfg(not(feature = "server"))]
#[test]
fn a_client_shows_its_game_where_the_launch_says() {
    use crate::PlayerOutput;

    let set = |view: &str| from_args(&["--set", &format!("instance.view={view}")]);
    for runs_headless in [true, false] {
        for values in [from_args(&[]), set(""), set(" "), set("window"), set(" window ")] {
            assert_eq!(player_output(&values, runs_headless), Ok(PlayerOutput::Window));
        }
        for view in [SECRET, "Headless", "windowed"] {
            assert_eq!(
                player_output(&set(view), runs_headless),
                Err("instance.view: must be `window` or `headless`".to_owned())
            );
        }
    }
    for view in ["headless", " headless "] {
        assert_eq!(player_output(&set(view), true), Ok(PlayerOutput::Headless));
        assert_eq!(
            player_output(&set(view), false),
            Err("instance.view: must be `window`, because this platform has no `headless` client".to_owned())
        );
    }
}

#[test]
fn only_a_headless_view_runs_without_a_window() {
    for (view, headless) in [("headless", true), (" headless ", true), ("window", false), ("", false)] {
        let values = from_args(&["--set", &format!("instance.view={view}")]);
        assert_eq!(is_headless(&values), headless, "{view:?}");
    }
    assert!(!is_headless(&from_args(&[])));
}
