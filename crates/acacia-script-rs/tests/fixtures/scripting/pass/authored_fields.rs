use acacia_script_host::export::DeserializeFields;
use acacia_script_rs::script::{data, inspector_attribute, script};
use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use acacia_script_fields::AuthoredScriptFields;

#[inspector_attribute]
struct Slider {
    max: f32,
    label: &'static str,
    snap: bool,
}

#[script(execution_order(-10), access(read(game::Position), write(game::Velocity)))]
#[derive(Clone, Default)]
struct Motion {
    #[field(inspector = Slider { max: 5.0, label: "Speed" })]
    speed: f32,
    #[field]
    #[field]
    waypoints: Vec<f32>,
    transient: Option<String>,
}

#[data]
#[derive(Default)]
struct Settings {
    #[field]
    label: String,
    #[field]
    active: bool,
    #[field]
    counts: Vec<u32>,
}

fn main() {
    fn require_enablement<T: acacia_ecs::EnableableComponent>() {}
    require_enablement::<Motion>();
    let payload = encode_table(&Table::from([
        ("speed".into(), Value::Float(2.5)),
        (
            "waypoints".into(),
            Value::Array(vec![Value::Float(4.0)]),
        ),
    ])).unwrap();
    let fields = AuthoredScriptFields::parse(&payload).unwrap();
    let mut motion = Motion::default();
    motion.acacia_deserialize_fields(&fields).unwrap();
    assert_eq!(motion.speed, 2.5);
    assert_eq!(motion.waypoints, [4.0]);
    assert_eq!(motion.transient, None);

    let payload = encode_table(&Table::from([
        ("label".into(), Value::String("configured".into())),
        ("active".into(), Value::Boolean(true)),
        (
            "counts".into(),
            Value::Array(vec![Value::Integer(3)]),
        ),
    ])).unwrap();
    let fields = AuthoredScriptFields::parse(&payload).unwrap();
    let mut settings = Settings::default();
    settings.acacia_deserialize_fields(&fields).unwrap();
    assert_eq!(settings.label, "configured");
    assert!(settings.active);
    assert_eq!(settings.counts, [3]);
}
