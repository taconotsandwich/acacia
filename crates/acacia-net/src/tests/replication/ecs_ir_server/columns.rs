use super::super::columns::FollowedColumn;
use super::*;
use crate::authority::NetworkOwner;
use acacia_core::ComponentTypeId;
use acacia_ecs::ChangeReader;

/// A column that is followed without its writes, and one that is followed with them.
struct Followed {
    world: World,
    changes: ChangeReader,
    columns: [FollowedColumn; 2],
}

impl Followed {
    /// The entities each column names, in order, and the holders both walked.
    fn follow(&mut self) -> ([Vec<Entity>; 2], usize) {
        let read = self.world.change_read(&self.changes);
        let mut work = ServerEmitWork::default();
        let [structure, writes] = &mut self.columns;
        let touched = [(structure, false), (writes, true)].map(|(column, writes)| {
            let mut touched = column.follow(&self.world, read, writes, &mut work);
            touched.sort_unstable();
            touched
        });
        self.changes.commit(read);
        (touched, work.column_holders_walked)
    }
}

#[test]
fn a_followed_column_names_the_entities_that_gained_lost_or_wrote_the_component() {
    let mut world = World::new();
    world.register_component::<NetworkOwner>("NetworkOwner");
    let entities = [(); 6].map(|()| world.spawn());
    let owner = NetworkOwner(ConnectionId(1));
    for entity in &entities[..5] {
        world.add_component(*entity, owner);
    }
    let component = ComponentTypeId::of::<NetworkOwner>();
    let mut followed = Followed {
        world,
        changes: ChangeReader::from_start(),
        columns: [(); 2].map(|()| FollowedColumn::new(component)),
    };
    let all = entities[..5].to_vec();
    assert_eq!(followed.follow(), ([all.clone(), all], 0));
    assert_eq!(followed.follow(), ([vec![], vec![]], 0));

    followed.world.get_component_mut::<NetworkOwner>(entities[0]).unwrap().0 = ConnectionId(2);
    assert_eq!(followed.follow(), ([vec![], vec![entities[0]]], 0));

    followed.world.despawn(entities[1]);
    let lost = vec![entities[1]];
    assert_eq!(followed.follow(), ([lost.clone(), lost], 0));

    followed.world.despawn(entities[2]);
    followed.world.swap_events();
    followed.world.swap_events();
    let lost = vec![entities[2]];
    assert_eq!(followed.follow(), ([lost.clone(), lost], 2 * 4));

    followed.world.remove_component::<NetworkOwner>(entities[3]);
    followed.world.add_component(entities[5], owner);
    let changed = vec![entities[3], entities[5]];
    assert_eq!(followed.follow(), ([changed.clone(), changed], 2 * 4));

    followed.world.remove_component::<NetworkOwner>(entities[4]);
    followed.world.add_component(entities[4], owner);
    let again = vec![entities[4]];
    assert_eq!(followed.follow(), ([again.clone(), again], 0));
}
