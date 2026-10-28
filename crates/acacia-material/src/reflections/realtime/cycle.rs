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

    /// Retain the faces this attempt may finish without advancing its cycle.
    pub fn planned_faces(&self, budget: u32) -> std::ops::Range<u32> {
        if self.active {
            self.face..self.face.saturating_add(budget).min(6)
        } else {
            0..0
        }
    }

    pub fn restart(&mut self, key: CaptureKey) {
        self.key = Some(key);
        self.face = 0;
        self.active = true;
        self.queued = false;
    }

    pub fn completed_faces(&self) -> u8 {
        self.face as u8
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
#[path = "../../tests/reflections/realtime/cycle/mod.rs"]
mod tests;
