use glam::{Affine3A, Mat3, Vec2, Vec3};

use crate::face::Face;
use crate::space;

const FLAT_ORIENTATION: f32 = 1.0e-6;

#[derive(Clone, Debug, PartialEq)]
pub struct BakedGeometry {
    pub identifier: String,
    pub texture_size: Vec2,
    pub bones: Vec<BakedBone>,
    pub cubes: Vec<BakedCube>,
    pub locators: Vec<BakedLocator>,
    pub visible_bounds: VisibleBounds,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BakedBone {
    pub name: String,
    pub parent: Option<usize>,
    pub pivot: Vec3,
    pub rotation: Vec3,
    pub file_rotation: Vec3,
    pub never_render: bool,
    pub binding: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BakedCube {
    pub bone: usize,
    pub shape: CuboidShape,
    pub faces: Vec<BakedFace>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CuboidShape {
    pub origin: Vec3,
    pub size: Vec3,
    pub inflate: f32,
    pub rotation: Vec3,
    pub pivot: Vec3,
    pub box_uv: Option<BoxUv>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxUv {
    pub origin: Vec2,
    pub mirror: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakedFace {
    pub face: Face,
    pub corners: [Vec3; 4],
    pub normal: Vec3,
    pub uvs: [Vec2; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct BakedLocator {
    pub name: String,
    pub bone: usize,
    pub position: Vec3,
    pub rotation: Vec3,
    pub ignore_inherited_scale: bool,
}

impl BakedLocator {
    #[must_use]
    pub fn transform(&self, bone: Affine3A) -> Option<Affine3A> {
        let turn = Affine3A::from_mat3(space::euler(self.rotation));
        if !self.ignore_inherited_scale {
            return Some(bone * Affine3A::from_translation(self.position) * turn);
        }
        let axes = Mat3::from(bone.matrix3);
        let unscaled = Mat3::from_cols(
            axes.x_axis.try_normalize()?,
            axes.y_axis.try_normalize()?,
            axes.z_axis.try_normalize()?,
        );
        (unscaled.determinant().abs() > FLAT_ORIENTATION).then(|| {
            Affine3A::from_translation(bone.transform_point3(self.position))
                * Affine3A::from_mat3(unscaled)
                * turn
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisibleBounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl BakedGeometry {
    #[must_use]
    pub fn bone_index(&self, name: &str) -> Option<usize> {
        self.bones
            .iter()
            .position(|bone| bone.name.eq_ignore_ascii_case(name))
    }

    #[must_use]
    pub fn locator_index(&self, name: &str) -> Option<usize> {
        self.locators
            .iter()
            .position(|locator| locator.name.eq_ignore_ascii_case(name))
    }

    pub fn faces(&self) -> impl Iterator<Item = &BakedFace> {
        self.cubes.iter().flat_map(|cube| &cube.faces)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BonePose {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
}

impl BonePose {
    #[must_use]
    pub fn rest(bone: &BakedBone) -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: bone.rotation,
            scale: Vec3::ONE,
        }
    }

    #[must_use]
    pub fn local_transform(&self, pivot: Vec3) -> Affine3A {
        Affine3A::from_translation(self.position)
            * space::about(
                pivot,
                Affine3A::from_mat3(space::euler(self.rotation)) * Affine3A::from_scale(self.scale),
            )
    }
}

impl BakedGeometry {
    #[must_use]
    pub fn model_transforms(&self, poses: &[BonePose]) -> Vec<Affine3A> {
        let mut transforms: Vec<Affine3A> = Vec::with_capacity(self.bones.len());
        for (index, bone) in self.bones.iter().enumerate() {
            let pose = poses
                .get(index)
                .copied()
                .unwrap_or_else(|| BonePose::rest(bone));
            let local = pose.local_transform(bone.pivot);
            let parent = bone
                .parent
                .and_then(|parent| transforms.get(parent))
                .copied()
                .unwrap_or(Affine3A::IDENTITY);
            transforms.push(parent * local);
        }
        transforms
    }
}
