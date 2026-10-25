use acacia_light3d::ReflectionProbeUpdate;
use glam::Vec3;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct CaptureKey {
    pub position: Vec3,
    pub culling_mask: u32,
}

#[derive(Default)]
pub(super) struct Cycle {
    key: Option<CaptureKey>,
    face: u32,
    active: bool,
    queued: bool,
    has_image: bool,
}

impl Cycle {
    pub fn plan(&mut self, key: CaptureKey, update: ReflectionProbeUpdate, request: bool) -> bool {
        self.queued |= request;
        if self.active && self.key != Some(key) {
            self.key = Some(key);
            self.face = 0;
        }
        if !self.active
            && (self.queued
                || update == ReflectionProbeUpdate::EveryFrame
                || (update == ReflectionProbeUpdate::OnLoad && !self.has_image))
        {
            self.key = Some(key);
            self.active = true;
            self.face = 0;
            self.queued = false;
        }
        self.active
    }

    pub fn next_face(&self) -> Option<u32> {
        (self.active && self.face < 6).then_some(self.face)
    }
    pub fn face_completed(&mut self) {
        assert!(self.next_face().is_some());
        self.face += 1;
    }
    pub fn ready_to_filter(&self) -> bool {
        self.active && self.face == 6
    }
    pub fn published(&mut self) {
        assert!(self.ready_to_filter());
        self.active = false;
        self.has_image = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key() -> CaptureKey {
        CaptureKey {
            position: Vec3::ZERO,
            culling_mask: u32::MAX,
        }
    }
    fn finish(cycle: &mut Cycle) {
        for face in 0..6 {
            assert_eq!(cycle.next_face(), Some(face));
            cycle.face_completed();
        }
        assert!(cycle.ready_to_filter());
        cycle.published();
    }
    #[test]
    fn policies_and_coalesced_requests_preserve_complete_cycles() {
        let mut cycle = Cycle::default();
        assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
        assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
        assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
        assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, true));
        finish(&mut cycle);
        assert!(cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
        finish(&mut cycle);
        assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnDemand, false));
        assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnLoad, false));
        assert!(cycle.plan(key(), ReflectionProbeUpdate::EveryFrame, false));
    }
    #[test]
    fn sliced_faces_restart_after_position_or_mask_change_and_publish_only_at_six() {
        let mut cycle = Cycle::default();
        assert!(cycle.plan(key(), ReflectionProbeUpdate::OnLoad, false));
        cycle.face_completed();
        assert!(!cycle.ready_to_filter());
        assert!(cycle.plan(
            CaptureKey {
                position: Vec3::X,
                ..key()
            },
            ReflectionProbeUpdate::OnLoad,
            false
        ));
        assert_eq!(cycle.next_face(), Some(0));
        cycle.face_completed();
        assert!(cycle.plan(
            CaptureKey {
                position: Vec3::X,
                culling_mask: 1
            },
            ReflectionProbeUpdate::OnLoad,
            false
        ));
        finish(&mut cycle);
        assert!(!cycle.plan(key(), ReflectionProbeUpdate::OnLoad, false));
    }
}
