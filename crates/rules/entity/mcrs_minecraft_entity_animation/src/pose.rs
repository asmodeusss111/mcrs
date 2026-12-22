use glam::Vec3;

use crate::clip::{Clip, ClipBone};
use crate::rig::Rig;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseBone {
    pub rotation: Vec3,
    pub position: Vec3,
    pub scale: Vec3,
    pub relative_to_entity: bool,
}

impl PoseBone {
    pub const REST: Self = Self {
        rotation: Vec3::ZERO,
        position: Vec3::ZERO,
        scale: Vec3::ONE,
        relative_to_entity: false,
    };

    pub(crate) fn begin(&mut self, clip: &Clip, clip_bone: &ClipBone) {
        if clip.override_previous {
            self.rotation = Vec3::ZERO;
            self.position = Vec3::ZERO;
            if clip_bone.scale.is_some() {
                self.scale = Vec3::ONE;
            }
        }
        self.relative_to_entity |= clip_bone.relative_to_entity;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pose {
    pub bones: Vec<PoseBone>,
}

impl Pose {
    #[must_use]
    pub fn new(rig: &Rig) -> Self {
        Self {
            bones: vec![PoseBone::REST; rig.bones.len()],
        }
    }
}
