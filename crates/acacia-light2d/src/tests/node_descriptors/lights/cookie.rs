//! The saved `Cookie` key of the point and the spot light.

use acacia_api_desc::{DescriptorKey, DescriptorRef, FieldType};
use acacia_binary::{Table, Value};
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::{Component, World};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use crate::components::{PointLight2D, SpotLight2D};
use crate::node_descriptors::lights::{register_point_light_2d_descriptor, register_spot_light_2d_descriptor};

/// A light kind that carries a cookie, so one body proves both.
trait CookieLight: Component + NodeComponent + Default {
    const NAME: &'static str;
    fn register(registry: &mut NodeComponentRegistry);
    fn lit_by(cookie: TextureRef) -> Self;
    fn shape(&self) -> TextureRef;
}

impl CookieLight for PointLight2D {
    const NAME: &'static str = "PointLight2D";
    fn register(registry: &mut NodeComponentRegistry) {
        register_point_light_2d_descriptor(registry);
    }
    fn lit_by(cookie: TextureRef) -> Self {
        Self::default().with_cookie(cookie)
    }
    fn shape(&self) -> TextureRef {
        self.cookie()
    }
}

impl CookieLight for SpotLight2D {
    const NAME: &'static str = "SpotLight2D";
    fn register(registry: &mut NodeComponentRegistry) {
        register_spot_light_2d_descriptor(registry);
    }
    fn lit_by(cookie: TextureRef) -> Self {
        Self::default().with_cookie(cookie)
    }
    fn shape(&self) -> TextureRef {
        self.cookie()
    }
}

struct Saved {
    world: World,
    registry: NodeComponentRegistry,
}

impl Saved {
    fn of<L: CookieLight>() -> Self {
        let mut world = World::new();
        world.register_component::<L>(L::NAME);
        let mut registry = NodeComponentRegistry::new();
        L::register(&mut registry);
        Self { world, registry }
    }

    /// The table a light with `cookie` saves.
    fn save<L: CookieLight>(&mut self, cookie: TextureRef) -> Value {
        let entity = self.world.spawn();
        self.world.add_component(entity, L::lit_by(cookie));
        let descriptor = self.registry.get_by_name(L::NAME).unwrap();
        (descriptor.serialize_fn.as_ref().unwrap())(&self.world, entity)
            .unwrap()
            .expect("the light is present")
    }

    /// The cookie of the light `value` loads, or the load's refusal.
    fn load<L: CookieLight>(&mut self, value: &Value) -> Result<TextureRef, String> {
        let entity = self.world.spawn();
        let descriptor = self.registry.get_by_name(L::NAME).unwrap();
        (descriptor.deserialize_fn)(&mut self.world, entity, value).map_err(|error| error.to_string())?;
        Ok(self.world.get_component::<L>(entity).unwrap().shape())
    }
}

fn the_cookie_key_is_a_texture_asset_reference<L: CookieLight>() {
    let descriptor = L::component_descriptor();
    let field = descriptor
        .fields
        .iter()
        .find(|field| field.name == "Cookie")
        .unwrap_or_else(|| panic!("{} has no Cookie field", L::NAME));
    assert_eq!(
        field.ty,
        FieldType::AssetRef {
            asset_type: Some(DescriptorRef::new(DescriptorKey::new("acacia.image.texture").unwrap())),
        },
        "{}.Cookie",
        L::NAME
    );
    assert_eq!(
        descriptor.fields.last().map(|field| field.name.as_str()),
        Some("Cookie"),
        "{} keeps every older field id by adding Cookie last",
        L::NAME
    );
}

fn a_texture_asset_cookie_round_trips<L: CookieLight>() {
    let mut saved = Saved::of::<L>();
    let id = AssetId::from_stable_name("light2d-cookie");
    let cookie = texture_ref_from_parts(TextureRefParts::Texture(id));

    let value = saved.save::<L>(cookie);
    assert_eq!(value["Cookie"].as_str(), Some(id.to_string().as_str()), "{}", L::NAME);
    assert_eq!(saved.load::<L>(&value), Ok(cookie), "{}", L::NAME);
}

fn a_cookie_no_file_can_name_saves_as_none<L: CookieLight>() {
    let mut saved = Saved::of::<L>();
    let id = AssetId::from_stable_name("light2d-cookie-target");
    for parts in [
        TextureRefParts::Nil,
        TextureRefParts::RenderTexture(id),
        TextureRefParts::RuntimeTexture(7),
        TextureRefParts::RuntimeRenderTexture(9),
    ] {
        let value = saved.save::<L>(texture_ref_from_parts(parts));
        assert_eq!(value["Cookie"].as_str(), Some(""), "{} {parts:?}", L::NAME);
        assert_eq!(saved.load::<L>(&value), Ok(TextureRef::nil()), "{} {parts:?}", L::NAME);
    }
}

fn a_file_without_the_key_or_with_a_nil_one_loads_no_cookie<L: CookieLight>() {
    let mut saved = Saved::of::<L>();
    assert_eq!(saved.load::<L>(&Value::Table(Table::new())), Ok(TextureRef::nil()));
    for none in [
        Value::String(String::new()),
        Value::String(AssetId::NIL.to_string()),
        Value::Integer(0),
    ] {
        let mut table = Table::new();
        table.insert("Cookie".into(), none.clone());
        assert_eq!(
            saved.load::<L>(&Value::Table(table)),
            Ok(TextureRef::nil()),
            "{} {none:?}",
            L::NAME
        );
    }
}

fn a_cookie_that_is_no_asset_id_is_refused<L: CookieLight>() {
    let mut saved = Saved::of::<L>();
    for bad in [Value::String("not an id".into()), Value::Boolean(true)] {
        let mut table = Table::new();
        table.insert("Cookie".into(), bad.clone());
        let refusal = saved
            .load::<L>(&Value::Table(table))
            .expect_err("a cookie that names no asset must not load");
        assert!(
            refusal.contains("Cookie") && refusal.contains(L::NAME),
            "{} {bad:?}: {refusal}",
            L::NAME
        );
    }
}

macro_rules! for_both_lights {
    ($($name:ident),* $(,)?) => {
        mod point {
            $(#[test]
            fn $name() {
                super::$name::<super::PointLight2D>();
            })*
        }
        mod spot {
            $(#[test]
            fn $name() {
                super::$name::<super::SpotLight2D>();
            })*
        }
    };
}

for_both_lights!(
    the_cookie_key_is_a_texture_asset_reference,
    a_texture_asset_cookie_round_trips,
    a_cookie_no_file_can_name_saves_as_none,
    a_file_without_the_key_or_with_a_nil_one_loads_no_cookie,
    a_cookie_that_is_no_asset_id_is_refused,
);
