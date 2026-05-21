//! Guards the opt-in contract: `Light2DPlugin` must NOT be part of `Plugins2D`.

use acacia::Plugins2D;
use acacia_app::App;
use acacia_light2d::Light2DActive;

#[test]
fn plugins_2d_does_not_include_light2d() {
    let mut app = App::new();
    app.add_plugins(Plugins2D);
    assert!(
        app.world.get_resource::<Light2DActive>().is_none(),
        "Light2DActive must not be present when only Plugins2D is added — Light2DPlugin is opt-in"
    );
}
