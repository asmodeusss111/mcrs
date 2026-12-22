use glam::{Affine3A, Vec3};
use mcrs_minecraft_entity_model::{BakedBone, BakedGeometry, BonePose, space};

use crate::pose::{Pose, PoseBone};
use crate::rig::Rig;

#[derive(Clone, Debug, PartialEq)]
pub struct PoseBinding {
    rest: Vec<Vec3>,
    rig_bones: Vec<Option<usize>>,
}

impl PoseBinding {
    #[must_use]
    pub fn new(rig: &Rig, geometry: &BakedGeometry) -> Self {
        let rig_bones: Vec<Option<usize>> = geometry
            .bones
            .iter()
            .map(|bone| rig.bone(&bone.name))
            .collect();
        let mut rest = vec![Vec3::ZERO; rig.bones.len()];
        for (bone, rig_bone) in geometry.bones.iter().zip(&rig_bones) {
            if let Some(held) = rig_bone.and_then(|index| rest.get_mut(index)) {
                *held = bone.file_rotation;
            }
        }
        Self { rest, rig_bones }
    }

    #[must_use]
    pub fn rest_rotation(&self, rig_bone: usize) -> Vec3 {
        self.rest.get(rig_bone).copied().unwrap_or(Vec3::ZERO)
    }

    #[must_use]
    pub fn model_transforms(&self, geometry: &BakedGeometry, pose: &Pose) -> Vec<Affine3A> {
        let mut transforms: Vec<Affine3A> = Vec::with_capacity(geometry.bones.len());
        for (index, bone) in geometry.bones.iter().enumerate() {
            let parent = bone
                .parent
                .and_then(|parent| transforms.get(parent))
                .copied()
                .unwrap_or(Affine3A::IDENTITY);
            transforms.push(self.placed(index, bone, pose, parent));
        }
        transforms
    }

    #[must_use]
    pub fn bone_transform(
        &self,
        geometry: &BakedGeometry,
        pose: &Pose,
        bone: usize,
    ) -> Option<Affine3A> {
        let baked = geometry.bones.get(bone)?;
        let parent = baked
            .parent
            .filter(|parent| *parent < bone)
            .and_then(|parent| self.bone_transform(geometry, pose, parent))
            .unwrap_or(Affine3A::IDENTITY);
        Some(self.placed(bone, baked, pose, parent))
    }

    #[must_use]
    pub fn locator_transform(
        &self,
        geometry: &BakedGeometry,
        pose: &Pose,
        locator: usize,
    ) -> Option<Affine3A> {
        let locator = geometry.locators.get(locator)?;
        let bone = self.bone_transform(geometry, pose, locator.bone)?;
        locator.transform(bone)
    }

    fn animated<'a>(&self, bone: usize, pose: &'a Pose) -> Option<&'a PoseBone> {
        let rig_bone = self.rig_bones.get(bone).copied().flatten()?;
        pose.bones.get(rig_bone)
    }

    fn bone_pose(&self, index: usize, bone: &BakedBone, pose: &Pose) -> BonePose {
        self.animated(index, pose).map_or_else(
            || BonePose::rest(bone),
            |animated| BonePose {
                position: space::internal_point(animated.position),
                rotation: space::internal_rotation(bone.file_rotation + animated.rotation),
                scale: animated.scale,
            },
        )
    }

    fn placed(&self, index: usize, bone: &BakedBone, pose: &Pose, parent: Affine3A) -> Affine3A {
        let bone_pose = self.bone_pose(index, bone, pose);
        if !self
            .animated(index, pose)
            .is_some_and(|animated| animated.relative_to_entity)
        {
            return parent * bone_pose.local_transform(bone.pivot);
        }
        let pivot = parent.transform_point3(bone_pose.position + bone.pivot);
        let turn = Affine3A::from_mat3(space::euler(bone_pose.rotation))
            * Affine3A::from_scale(bone_pose.scale);
        Affine3A::from_translation(pivot) * turn * Affine3A::from_translation(-bone.pivot)
    }
}
