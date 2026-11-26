use super::*;

pub trait GraphLayoutPresetInternal {
    fn replace_sends(
        &mut self,
        source: BusId,
        sends: &[acacia_audio_voice::voice::routing::VoiceSend],
    ) -> bool;
}
impl<R, S> GraphLayoutPresetInternal for GraphLayout<R, S>
where
    R: DerefMut<Target = [BusRoute]>,
    S: DerefMut<Target = [Option<BusSend>]>,
{
    fn replace_sends(
        &mut self,
        source: BusId,
        sends: &[acacia_audio_voice::voice::routing::VoiceSend],
    ) -> bool {
        let Some(source_index) = self.index(source) else {
            return false;
        };
        let mut routes = [BusRoute {
            id: BusId(0),
            parent: None,
            vca: None,
            sidechain: None,
        }; MAX_BUSES];
        let mut values = [None; MAX_CONFIG_SENDS + MAX_DYNAMIC_SENDS];
        routes[..self.routes.len()].copy_from_slice(&self.routes);
        values[..self.sends.len()].copy_from_slice(&self.sends);
        let mut proposed = GraphLayout {
            routes: &mut routes[..self.routes.len()],
            sends: &mut values[..self.sends.len()],
            order: self.order,
        };
        for slot in proposed.sends.iter_mut() {
            if slot.is_some_and(|old| {
                old.source as usize == source_index
                    && !sends.iter().any(|next| {
                        next.level > 0.0
                            && next.bus == self.routes[old.target as usize].id
                            && next.tap == old.tap
                    })
            }) {
                *slot = None;
            }
        }
        for (index, send) in sends.iter().enumerate() {
            if sends[..index]
                .iter()
                .any(|old| old.bus == send.bus && old.tap == send.tap)
                || !proposed.set_send(source, send.bus, send.level, send.tap)
            {
                return false;
            }
        }
        if !proposed.reorder() {
            return false;
        }
        self.sends.copy_from_slice(proposed.sends);
        self.order = proposed.order;
        true
    }
}

pub fn same_send(a: Option<BusSend>, b: Option<BusSend>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.source == b.source && a.target == b.target && a.tap == b.tap,
        (None, None) => true,
        _ => false,
    }
}
