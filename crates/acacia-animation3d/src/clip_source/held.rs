use std::collections::HashMap;

use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton};

/// One sampler of a graph evaluation: a clip sampler by the state-blob offset
/// of its cursor, a montage by its slot. Samplers of one clip hold poses
/// independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipSampler<'a> {
    Cursor(u32),
    Montage(&'a str),
}

/// The last pose each sampler produced, shown while its next pose segment
/// streams in. Presentation scratch only: entries a frame does not use are
/// dropped, and a different evaluation skeleton or bone LOD drops them all.
#[derive(Default)]
pub(super) struct HeldPoses {
    skeleton: usize,
    cursors: HashMap<u32, HeldPose>,
    montages: HashMap<String, HeldPose>,
}

#[derive(Default)]
struct HeldPose {
    transforms: Vec<BoneTransform>,
    used: bool,
}

impl HeldPoses {
    pub(super) fn reset_cursor(&mut self, offset: u32) {
        self.cursors.remove(&offset);
    }

    pub(super) fn begin_frame(&mut self) {
        for held in self.cursors.values_mut().chain(self.montages.values_mut()) {
            held.used = false;
        }
    }

    pub(super) fn finish_frame(&mut self) {
        self.cursors.retain(|_, held| held.used);
        self.montages.retain(|_, held| held.used);
    }

    pub(super) fn store(
        &mut self,
        sampler: ClipSampler<'_>,
        skeleton: &Skeleton,
        pose: &PoseBuffer,
    ) {
        self.bind(skeleton);
        let held = match sampler {
            ClipSampler::Cursor(offset) => self.cursors.entry(offset).or_default(),
            ClipSampler::Montage(slot) => {
                if !self.montages.contains_key(slot) {
                    self.montages.insert(slot.to_owned(), HeldPose::default());
                }
                self.montages.get_mut(slot).expect("slot inserted above")
            }
        };
        held.transforms.clone_from(&pose.transforms);
        held.used = true;
    }

    /// Writes the held pose into `pose`; false when this sampler holds none
    /// for the current layout.
    pub(super) fn restore(
        &mut self,
        sampler: ClipSampler<'_>,
        skeleton: &Skeleton,
        pose: &mut PoseBuffer,
    ) -> bool {
        self.bind(skeleton);
        let held = match sampler {
            ClipSampler::Cursor(offset) => self.cursors.get_mut(&offset),
            ClipSampler::Montage(slot) => self.montages.get_mut(slot),
        };
        match held {
            Some(held) if held.transforms.len() == pose.transforms.len() => {
                pose.transforms.copy_from_slice(&held.transforms);
                held.used = true;
                true
            }
            _ => false,
        }
    }

    fn bind(&mut self, skeleton: &Skeleton) {
        let identity = std::ptr::from_ref(skeleton).addr();
        if identity != self.skeleton {
            self.skeleton = identity;
            self.cursors.clear();
            self.montages.clear();
        }
    }
}

impl super::ClipSamplingScratch {
    /// A fresh scratch that keeps only this one's held poses.
    pub(crate) fn held_poses_only(self) -> Self {
        Self {
            held: self.held,
            ..Self::default()
        }
    }
}
