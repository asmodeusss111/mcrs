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

    pub(crate) fn fade_from(&mut self, outgoing: &Self, incoming: f32, shortest_path: bool) {
        let turn = self.rotation - outgoing.rotation;
        let turn = if shortest_path {
            turn - 360.0 * ((turn + 180.0) / 360.0).floor()
        } else {
            turn
        };
        self.rotation = outgoing.rotation + incoming * turn;
        self.position = outgoing.position + incoming * (self.position - outgoing.position);
        self.scale = outgoing.scale + incoming * (self.scale - outgoing.scale);
        self.relative_to_entity |= outgoing.relative_to_entity;
    }
}

#[derive(Clone, Debug, Default)]
pub struct Pose {
    pub bones: Vec<PoseBone>,
    pub(crate) scratch: Vec<PoseBone>,
}

impl PartialEq for Pose {
    fn eq(&self, other: &Self) -> bool {
        self.bones == other.bones
    }
}

pub(crate) struct PoseTarget<'a> {
    pub bones: &'a mut [PoseBone],
    pub scratch: &'a mut [PoseBone],
}

impl Pose {
    #[must_use]
    pub fn new(rig: &Rig) -> Self {
        let bones = rig.bones.len();
        Self {
            bones: vec![PoseBone::REST; bones],
            scratch: vec![PoseBone::REST; bones * rig.tree.depth],
        }
    }

    pub(crate) fn begin(&mut self, rig: &Rig) -> PoseTarget<'_> {
        let bones = rig.bones.len();
        self.bones.clear();
        self.bones.resize(bones, PoseBone::REST);
        let scratch = bones * rig.tree.depth;
        if self.scratch.len() < scratch {
            self.scratch.resize(scratch, PoseBone::REST);
        }
        PoseTarget {
            bones: &mut self.bones,
            scratch: &mut self.scratch,
        }
    }
}
