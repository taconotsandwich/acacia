use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};

use super::*;

const SECRET: &str = "s3cret-token";

const VALID_KEYS: [(&str, &str); 6] = [
    ("net.listen", "ACACIA_NET_LISTEN"),
    ("data.dir", "ACACIA_DATA_DIR"),
    ("net.quic.trust", "ACACIA_NET_QUIC_TRUST"),
    ("a.b", "ACACIA_A_B"),
    ("0.9", "ACACIA_0_9"),
    ("az09.z.a.0", "ACACIA_AZ09_Z_A_0"),
];

const INVALID_KEYS: [&str; 17] = [
    "",
    ".",
    "net",
    "net.",
    ".listen",
    "net..listen",
    "net.listen.",
    "net.Listen",
    "NET.LISTEN",
    "net.listen_addr",
    "net.listen-addr",
    "net.listen addr",
    " net.listen",
    "net.listen\n",
    "net/listen",
    "net.listen=",
    "net.\u{e9}t\u{e9}",
];

fn key(text: &str) -> LaunchKey {
    LaunchKey::new(text).unwrap()
}

fn set(values: &mut LaunchValues, name: &str, value: &str) {
    LaunchValuesState::of_mut(values).set(key(name), value);
}

fn drained(values: &mut LaunchValues) -> Vec<(String, String)> {
    LaunchValuesState::of_mut(values)
        .drain_published()
        .map(|published| (published.key.as_str().to_string(), published.value))
        .collect()
}

#[test]
fn a_key_is_two_or_more_lowercase_segments() {
    for (text, _) in VALID_KEYS {
        assert_eq!(key(text).as_str(), text);
        assert_eq!(key(text).to_string(), text);
    }
}

#[test]
fn an_invalid_key_is_refused_by_name() {
    for text in INVALID_KEYS {
        let error = LaunchKey::new(text).unwrap_err();

        assert_eq!(error, LaunchValueError::InvalidKey { key: text.to_string() });
        assert_eq!(
            error.to_string(),
            format!(
                "launch key {text:?} is not valid: a key is two or more segments joined by `.`, each one or more \
                 ASCII lowercase letters or digits, such as `net.listen`"
            )
        );
    }
}

#[test]
fn the_environment_name_and_the_key_are_exact_inverses() {
    for (text, name) in VALID_KEYS {
        assert_eq!(key(text).env_name(), name);
        assert_eq!(LaunchKey::from_env_name(name), Some(key(text)));
    }
}

#[test]
fn a_name_no_key_maps_to_is_no_key() {
    for name in [
        "",
        "ACACIA",
        "ACACIA_",
        "ACACIA_SERVER",
        "ACACIA__SERVER",
        "ACACIA_NET_",
        "ACACIA_NET__LISTEN",
        "ACACIA_NET_LISTEN_",
        "ACACIA_NET.LISTEN",
        "ACACIA_NET-QUIC_TRUST",
        "ACACIA_net_listen",
        "ACACIA_NET_LISTEn",
        "acacia_NET_LISTEN",
        "NET_LISTEN",
        "MY_ACACIA_NET_LISTEN",
        " ACACIA_NET_LISTEN",
        "ACACIA_NET_\u{c9}T\u{c9}",
    ] {
        assert_eq!(LaunchKey::from_env_name(name), None, "{name:?}");
    }
}

#[test]
fn a_later_set_replaces_an_earlier_one() {
    let mut values = LaunchValues::default();
    assert_eq!(values.get("net.listen"), None);

    set(&mut values, "net.listen", "from the environment");
    set(&mut values, "data.dir", "/data");
    LaunchValuesState::of_mut(&mut values).set(key("net.listen"), String::from("from --set"));

    assert_eq!(values.get("net.listen"), Some("from --set"));
    assert_eq!(values.get("data.dir"), Some("/data"));
    assert_eq!(values.get("net"), None);
    assert_eq!(values.get("NET.LISTEN"), None);
    assert!(drained(&mut values).is_empty());
}

#[test]
fn set_if_unset_sets_a_key_that_has_no_value() {
    let mut values = LaunchValues::default();
    set(&mut values, "data.dir", "/data");

    LaunchValuesState::of_mut(&mut values).set_if_unset(key("net.listen"), "from <name>.acaprj");

    assert_eq!(values.get("net.listen"), Some("from <name>.acaprj"));
    assert_eq!(values.get("data.dir"), Some("/data"));
    assert!(drained(&mut values).is_empty());
}

#[test]
fn set_if_unset_keeps_the_value_a_key_has() {
    for kept in ["from --set", ""] {
        let mut values = LaunchValues::default();
        set(&mut values, "net.listen", kept);

        LaunchValuesState::of_mut(&mut values).set_if_unset(key("net.listen"), "from <name>.acaprj");

        assert_eq!(values.get("net.listen"), Some(kept));
    }
}

#[test]
fn set_all_if_unset_puts_every_value_under_the_ones_that_are_set() {
    let mut values = LaunchValues::default();
    set(&mut values, "net.listen", "from --set");
    set(&mut values, "inspect.listen", "");

    LaunchValuesState::of_mut(&mut values).set_all_if_unset(
        ["data.dir", "inspect.listen", "net.connect", "net.listen"]
            .map(|name| (key(name), format!("{name} from <name>.acaprj"))),
    );

    assert_eq!(values.get("data.dir"), Some("data.dir from <name>.acaprj"));
    assert_eq!(values.get("inspect.listen"), Some(""));
    assert_eq!(values.get("net.connect"), Some("net.connect from <name>.acaprj"));
    assert_eq!(values.get("net.listen"), Some("from --set"));
    assert!(drained(&mut values).is_empty());
}

#[cfg(feature = "std")]
fn vars(vars: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    vars.iter()
        .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        .collect()
}

#[cfg(feature = "std")]
#[test]
fn read_env_sets_the_variables_that_name_a_key() {
    let mut values = LaunchValues::default();
    set(&mut values, "net.listen", "127.0.0.1:1");
    set(&mut values, "inspect.token", "kept");

    LaunchValuesState::of_mut(&mut values).read_env(vars(&[
        ("PATH", "/usr/bin"),
        ("ACACIA_SERVER", "1"),
        ("ACACIA_NET_LISTEN", " 127.0.0.1:2\t"),
        ("ACACIA_NET_QUIC_TRUST", "a b"),
        ("ACACIA_INSPECT_TOKEN", " \t\n"),
        ("ACACIA_DATA_DIR", ""),
    ]));

    assert_eq!(values.get("net.listen"), Some("127.0.0.1:2"));
    assert_eq!(values.get("net.quic.trust"), Some("a b"));
    assert_eq!(values.get("inspect.token"), Some("kept"));
    assert_eq!(values.get("data.dir"), None);
    assert_eq!(LaunchValuesState::of(&values).values.len(), 3);
    assert!(drained(&mut values).is_empty());
}

/// Keeps the text of every event of the thread it is the default on.
#[cfg(all(feature = "std", unix))]
#[derive(Clone, Default)]
struct Events(alloc::sync::Arc<std::sync::Mutex<Vec<String>>>);

#[cfg(all(feature = "std", unix))]
impl tracing::Subscriber for Events {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Text(String);
        impl tracing::field::Visit for Text {
            fn record_debug(&mut self, _: &tracing::field::Field, value: &dyn fmt::Debug) {
                self.0.push_str(&format!("{value:?}"));
            }
        }
        let mut text = Text(format!("{} ", event.metadata().level()));
        event.record(&mut text);
        self.0.lock().unwrap().push(text.0);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

#[cfg(all(feature = "std", unix))]
#[test]
fn read_env_skips_names_and_values_that_are_not_utf8() {
    use std::os::unix::ffi::OsStringExt;

    let not_utf8 = |prefix: &str| OsString::from_vec([prefix.as_bytes(), &[0xff]].concat());
    let mut values = LaunchValues::default();
    set(&mut values, "inspect.token", "kept");
    let events = Events::default();

    acacia_tracing_test_support::with_subscriber(events.clone(), || {
        LaunchValuesState::of_mut(&mut values).read_env([
            (not_utf8("ACACIA_NET_LISTEN"), OsString::from("name")),
            (OsString::from("PATH"), not_utf8("/bin")),
            (OsString::from("ACACIA_INSPECT_TOKEN"), not_utf8(SECRET)),
            (OsString::from("ACACIA_INSPECT_LISTEN"), OsString::from("read")),
        ]);
    });

    assert_eq!(values.get("inspect.listen"), Some("read"));
    assert_eq!(values.get("inspect.token"), Some("kept"));
    assert_eq!(LaunchValuesState::of(&values).values.len(), 2);
    assert_eq!(
        *events.0.lock().unwrap(),
        [
            "WARN ignored ACACIA_INSPECT_TOKEN: the value of launch key `inspect.token` is not UTF-8: a launch value \
          is text"
        ]
    );
}

#[test]
fn published_values_are_readable_and_drain_once_in_order() {
    let mut values = LaunchValues::default();
    set(&mut values, "net.port", "0");
    assert!(!LaunchValuesState::of(&values).has_published());

    values.publish("net.port", "4000").unwrap();
    values.publish("inspect.port", String::from("5000")).unwrap();
    values.publish("net.port", "4001").unwrap();

    assert_eq!(values.get("net.port"), Some("4001"));
    assert_eq!(values.get("inspect.port"), Some("5000"));
    assert!(LaunchValuesState::of(&values).has_published());
    let expected = [("net.port", "4000"), ("inspect.port", "5000"), ("net.port", "4001")];
    assert_eq!(
        drained(&mut values),
        expected.map(|(key, value)| (key.to_string(), value.to_string()))
    );
    assert!(!LaunchValuesState::of(&values).has_published());
    assert!(drained(&mut values).is_empty());
    assert_eq!(values.get("net.port"), Some("4001"));
}

#[test]
fn published_values_are_taken_once_in_publish_order() {
    let mut world = World::new();
    assert!(LaunchValuesState::take_published(&mut world).is_empty());

    world.insert_resource(LaunchValues::default());
    assert!(LaunchValuesState::take_published(&mut world).is_empty());

    let mut values = world.resource_mut::<LaunchValues>();
    values.publish("net.bound.ws", "127.0.0.1:2").unwrap();
    values.publish("net.bound.quic", "127.0.0.1:1").unwrap();
    let lines: Vec<String> = LaunchValuesState::take_published(&mut world)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        lines,
        [
            "acacia:published net.bound.ws=127.0.0.1:2",
            "acacia:published net.bound.quic=127.0.0.1:1",
        ]
    );
    assert!(LaunchValuesState::take_published(&mut world).is_empty());
    assert_eq!(
        world.resource::<LaunchValues>().get("net.bound.ws"),
        Some("127.0.0.1:2")
    );
}

#[test]
fn publish_refuses_an_invalid_key_and_a_control_character() {
    let mut values = LaunchValues::default();
    values.publish("net.port", "4000").unwrap();
    drained(&mut values);

    assert_eq!(
        values.publish("net_port", SECRET),
        Err(LaunchValueError::InvalidKey {
            key: "net_port".to_string()
        })
    );
    for control in ['\n', '\r', '\t', '\0', '\u{1b}', '\u{7f}', '\u{85}'] {
        let error = values.publish("net.port", format!("{SECRET}{control}")).unwrap_err();

        assert_eq!(
            error,
            LaunchValueError::ControlCharacter {
                key: "net.port".to_string()
            }
        );
        assert_eq!(
            error.to_string(),
            "the value of launch key `net.port` holds a control character: a published value is one line of plain text"
        );
    }
    assert_eq!(values.get("net.port"), Some("4000"));
    assert!(drained(&mut values).is_empty());
}

#[test]
fn a_published_line_reads_back() {
    for value in [
        "",
        "4000",
        "a b",
        " padded ",
        "a=b",
        "=",
        "k=v&x==",
        "\u{e9}t\u{e9} \u{1f680}",
    ] {
        let mut values = LaunchValues::default();
        values.publish("net.quic.trust", value).unwrap();
        let published = LaunchValuesState::of_mut(&mut values).drain_published().next().unwrap();
        let line = published.to_string();

        assert_eq!(line, format!("acacia:published net.quic.trust={value}"));
        for ending in ["", "\n", "\r", "\r\n"] {
            let read = PublishedValue::parse_line(&format!("{line}{ending}")).unwrap();
            assert_eq!(read.key.as_str(), "net.quic.trust");
            assert_eq!(read.value, value);
            assert!(read == published);
        }
    }
}

#[test]
fn any_other_line_is_no_published_value() {
    for line in [
        "",
        "\n",
        "net.port=4000",
        "acacia:published",
        "acacia:published ",
        "acacia:published net.port",
        "acacia:published =4000",
        "acacia:published port=4000",
        "acacia:published Net.Port=4000",
        "acacia:published  net.port=4000",
        "acacia:published net.port =4000",
        "acacia:published\tnet.port=4000",
        "acacia:publishednet.port=4000",
        "Acacia:published net.port=4000",
        " acacia:published net.port=4000",
        "INFO acacia:published net.port=4000",
        "acacia:published net.port=4000\n\n",
        "acacia:published net.port=4000\n\r",
        "acacia:published net.port=4000\r\r\n",
        "acacia:published net.port=4000\nacacia:published net.host=a",
        "acacia:published net.port=40\t00",
    ] {
        assert!(PublishedValue::parse_line(line).is_none(), "{line:?}");
    }
}

#[test]
fn an_assignment_splits_at_the_first_equals_sign() {
    for (text, name, value) in [
        ("net.listen=127.0.0.1:0", "net.listen", "127.0.0.1:0"),
        ("net.quic.trust=a=b c==", "net.quic.trust", "a=b c=="),
        ("data.dir= /data ", "data.dir", " /data "),
        ("data.dir=", "data.dir", ""),
        ("data.dir==", "data.dir", "="),
    ] {
        assert_eq!(parse_assignment(text), Ok((key(name), value.to_string())));
    }
}

#[test]
fn an_assignment_without_a_key_or_a_value_is_refused() {
    let missing_value = parse_assignment("net.listen").unwrap_err();
    assert_eq!(
        missing_value,
        LaunchValueError::MissingValue {
            key: "net.listen".to_string()
        }
    );
    assert_eq!(
        missing_value.to_string(),
        "launch key `net.listen` has no value: write `net.listen=<value>`"
    );

    for text in [
        "",
        "net",
        SECRET,
        "inspect.token s3cret-token",
        "inspect.token:s3cret-token",
    ] {
        let missing_key = parse_assignment(text).unwrap_err();
        assert_eq!(missing_key, LaunchValueError::MissingKey);
        assert_eq!(
            missing_key.to_string(),
            "a launch value needs a key: write `<key>=<value>`, such as `net.listen=127.0.0.1:0`"
        );
    }

    for (text, name) in [
        ("=a", ""),
        ("Net.Listen=a", "Net.Listen"),
        ("net.listen =a", "net.listen "),
    ] {
        assert_eq!(
            parse_assignment(text),
            Err(LaunchValueError::InvalidKey { key: name.to_string() })
        );
    }
}

#[test]
fn no_error_or_debug_output_holds_a_value() {
    let mut values = LaunchValues::default();
    set(&mut values, "inspect.token", SECRET);
    values.publish("inspect.key", SECRET).unwrap();
    assert_eq!(
        format!("{values:?}"),
        "LaunchValues { values: [LaunchKey(\"inspect.key\"), LaunchKey(\"inspect.token\")], \
         published: [PublishedValue { key: LaunchKey(\"inspect.key\"), .. }] }"
    );

    let errors = vec![
        values.publish("token", SECRET).unwrap_err(),
        values.publish("inspect.token", format!("{SECRET}\n")).unwrap_err(),
        parse_assignment(&format!("token={SECRET}")).unwrap_err(),
        parse_assignment(&format!("inspect.token {SECRET}")).unwrap_err(),
        parse_assignment(SECRET).unwrap_err(),
    ];
    for error in errors {
        assert!(!format!("{error} {error:?}").contains(SECRET), "{error}");
    }
}
