use super::*;

fn item(name: &str, width: u32, height: u32) -> SpriteItem {
    SpriteItem {
        id_basis: name.to_string(),
        name: name.to_string(),
        width,
        height,
        rgba: vec![255; (width * height * 4) as usize],
        pivot: [0.5, 0.5],
        border: None,
    }
}

#[test]
fn packing_is_deterministic_and_spills_to_pages() {
    let items = vec![
        item("a", 2, 2),
        item("b", 2, 2),
        item("c", 2, 2),
        item("d", 2, 2),
        item("e", 2, 2),
    ];
    let pages = pack_items(&items, 8, 1).unwrap();
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].placements.len(), 4);
    assert_eq!(pages[1].placements.len(), 1);
    assert_eq!(pages[0].placements[0].item, 0);
    assert_eq!(pages[0].placements[1].item, 1);
}
