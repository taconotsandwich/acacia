use alloc::{string::String, vec::Vec};

use acacia_ecs::{Resource, World};

use crate::NodeError;

type ScenePreparer = fn(&mut World) -> Result<(), String>;

#[derive(Default)]
pub struct ScenePreparers {
    callbacks: Vec<ScenePreparer>,
}

impl Resource for ScenePreparers {}

impl ScenePreparers {
    pub fn register(world: &mut World, callback: fn(&mut World) -> Result<(), String>) {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::default());
        }
        let preparers = world.resource_mut::<Self>();
        if !preparers
            .callbacks
            .iter()
            .any(|existing| core::ptr::fn_addr_eq(*existing, callback))
        {
            preparers.callbacks.push(callback);
        }
    }

    pub fn prepare(world: &mut World) -> Result<(), NodeError> {
        let callbacks = world
            .get_resource::<Self>()
            .map(|preparers| preparers.callbacks.clone())
            .unwrap_or_default();
        for callback in callbacks {
            callback(world).map_err(NodeError::Preparation)?;
        }
        Ok(())
    }
}
