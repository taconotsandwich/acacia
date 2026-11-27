use acacia_app::App;

use super::{ViewportWorldPlugins, in_order};

fn add_nothing(_: &mut App) {}

fn plugins(package: &'static str, order: u16) -> ViewportWorldPlugins {
    ViewportWorldPlugins {
        package,
        order,
        add: add_nothing,
    }
}

#[test]
fn linked_packages_add_their_plugins_lowest_order_first_and_by_name_on_a_tie() {
    let linked = [
        plugins("acacia-a", 30),
        plugins("acacia-z", 10),
        plugins("acacia-b", 10),
        plugins("acacia-c", 20),
    ];
    let packages: Vec<&str> = in_order(&linked)
        .into_iter()
        .map(|plugins| plugins.package)
        .collect();
    assert_eq!(packages, ["acacia-b", "acacia-z", "acacia-c", "acacia-a"]);
}
