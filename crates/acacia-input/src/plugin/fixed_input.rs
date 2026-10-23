//! `FixedInput<M>`: each user's frame of one map at a fixed step.

use std::any::TypeId;

use acacia_ecs::{Access, FixedTimestep, SystemParam, World, WorldAccess};

use super::InputResource;
use crate::fixed::FrameCursor;
use crate::{InputMapFrame, InputUser};

/// Each user's frame of map `M` for this fixed step.
///
/// Every system that takes it has its own cursor, so a press reaches each
/// system once, on the first step it runs after the press. Delta controls
/// are summed since that step; other values are taken at its end. A user
/// whose map is not active gets a neutral frame. The frame's `tick` is
/// `FixedTimestep::tick_count`, or 0 in an app without a fixed clock.
pub struct FixedInput<'w, M> {
    frames: &'w [(InputUser, M)],
}

impl<M> FixedInput<'_, M> {
    /// Each user's frame, in user order.
    pub fn iter(&self) -> impl Iterator<Item = (InputUser, &M)> + '_ {
        self.frames.iter().map(|(user, frame)| (*user, frame))
    }

    /// One user's frame, when the user exists.
    pub fn get(&self, user: InputUser) -> Option<&M> {
        self.frames
            .iter()
            .find_map(|(candidate, frame)| (*candidate == user).then_some(frame))
    }
}

#[doc(hidden)]
pub struct FixedInputState<M> {
    /// The input frame this system last sampled through. A user it has not
    /// seen yet starts here, so every user's frame covers the same span.
    last_frame: Option<u64>,
    cursors: Vec<(InputUser, FrameCursor)>,
    frames: Vec<(InputUser, M)>,
}

impl<M: InputMapFrame + Send + Sync> SystemParam for FixedInput<'_, M> {
    type State = FixedInputState<M>;
    type Item<'w> = FixedInput<'w, M>;

    fn init_state(world: &mut World) -> Self::State {
        FixedInputState {
            last_frame: world
                .get_resource::<InputResource>()
                .map(|input| input.frame),
            cursors: Vec::new(),
            frames: Vec::new(),
        }
    }

    fn update_access(_state: &Self::State, access: &mut Access) {
        access.add_resource_read(TypeId::of::<InputResource>());
        access.add_resource_read(TypeId::of::<FixedTimestep>());
    }

    fn get_param<'w>(state: &'w mut Self::State, world: WorldAccess<'w>) -> Self::Item<'w> {
        let input = world
            .get_resource::<InputResource>()
            .expect("resource InputResource not found");
        let tick = world
            .get_resource::<FixedTimestep>()
            .map_or(0, |fixed| fixed.tick_count as u32);
        let start = *state.last_frame.get_or_insert(input.frame);
        state.cursors.retain(|(user, _)| input.user(*user).is_ok());
        state.frames.clear();
        for user in input.users() {
            let index = match state.cursors.iter().position(|(seen, _)| *seen == user) {
                Some(index) => index,
                None => {
                    let cursor = FrameCursor { last_frame: start };
                    state.cursors.push((user, cursor));
                    state.cursors.len() - 1
                }
            };
            let cursor = &mut state.cursors[index].1;
            // A map the loaded assets no longer have gives no frame.
            if let Ok(sample) = input.sample_fixed_frame(user, M::MAP, cursor, tick) {
                state.frames.push((user, M::from_sample(&sample)));
            }
        }
        state.last_frame = Some(input.frame);
        FixedInput {
            frames: &state.frames,
        }
    }
}
