use super::*;

#[test]
fn sort_layer_and_order_wrap_their_raw_values() {
    assert_eq!(SortLayer::new(7).index(), 7);
    assert_eq!(SortLayer::default(), SortLayer::new(0));
    assert_eq!(SortOrder::new(-12).value(), -12);
    assert_eq!(SortOrder::default(), SortOrder::new(0));
}

#[test]
fn sort_layers_and_orders_compare_as_their_raw_values() {
    assert!(SortLayer::new(0) < SortLayer::new(1));
    assert!(SortLayer::new(1) < SortLayer::new(u8::MAX));
    assert!(SortOrder::new(i16::MIN) < SortOrder::new(-1));
    assert!(SortOrder::new(-1) < SortOrder::new(0));
    assert!(SortOrder::new(0) < SortOrder::new(i16::MAX));
    assert!((SortLayer::new(0), SortOrder::new(i16::MAX)) < (SortLayer::new(1), SortOrder::new(i16::MIN)));
}

#[test]
fn sort_layer_and_order_serialize_as_integers() {
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Probe {
        layer: SortLayer,
        order: SortOrder,
    }
    let probe = Probe {
        layer: SortLayer::new(2),
        order: SortOrder::new(-3),
    };
    let text = toml::to_string(&probe).unwrap();
    assert_eq!(text, "layer = 2\norder = -3\n");
    assert_eq!(toml::from_str::<Probe>(&text).unwrap(), probe);
    assert!(toml::from_str::<Probe>("layer = 256\norder = 0\n").is_err());
    assert!(toml::from_str::<Probe>("layer = 0\norder = 32768\n").is_err());
}
