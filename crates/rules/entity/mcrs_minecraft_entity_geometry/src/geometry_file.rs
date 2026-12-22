use core::str::FromStr;

use glam::{Vec2, Vec3};

use crate::cube::{Cube, CubeUv, FaceUv, PerFaceUv, UvRotation};
use crate::diagnostic::Diagnostic;
use crate::format_version::{FormatVersion, Shape};
use crate::geometry::{Bone, Geometry, Locator};
use crate::geometry_error::GeometryError;
use crate::load_error::LoadError;
use mcrs_minecraft_entity_model::Face;
use mcrs_minecraft_pack_file::{Json, JsonObject};

const CURRENT_ROOT_FIELDS: [&str; 2] = ["format_version", "minecraft:geometry"];
const CURRENT_GEOMETRY_FIELDS: [&str; 2] = ["description", "bones"];
const DESCRIPTION_FIELDS: [&str; 6] = [
    "identifier",
    "texture_width",
    "texture_height",
    "visible_bounds_width",
    "visible_bounds_height",
    "visible_bounds_offset",
];
const LEGACY_GEOMETRY_FIELDS: [&str; 6] = [
    "texturewidth",
    "textureheight",
    "visible_bounds_width",
    "visible_bounds_height",
    "visible_bounds_offset",
    "bones",
];
const LEGACY_PREFIX: &str = "geometry.";

const CURRENT_BONE_FIELDS: [&str; 12] = [
    "name",
    "parent",
    "pivot",
    "rotation",
    "mirror",
    "inflate",
    "cubes",
    "locators",
    "binding",
    "render_group_id",
    "texture_meshes",
    "poly_mesh",
];
const LEGACY_BONE_FIELDS: [&str; 11] = [
    "name",
    "parent",
    "pivot",
    "rotation",
    "mirror",
    "inflate",
    "cubes",
    "locators",
    "bind_pose_rotation",
    "neverRender",
    "reset",
];
const CURRENT_CUBE_FIELDS: [&str; 7] = [
    "origin", "size", "rotation", "pivot", "inflate", "mirror", "uv",
];
const LEGACY_CUBE_FIELDS: [&str; 5] = ["origin", "size", "uv", "inflate", "mirror"];
const FACE_UV_FIELDS: [&str; 4] = ["uv", "uv_size", "uv_rotation", "material_instance"];
const LOCATOR_FIELDS: [&str; 3] = ["offset", "rotation", "ignore_inherited_scale"];
const MESH_FIELDS: [&str; 2] = ["texture_meshes", "poly_mesh"];

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct GeometryFile {
    pub format: FormatVersion,
    pub geometries: Vec<Geometry>,
    pub diagnostics: Vec<Diagnostic>,
}

impl FromStr for GeometryFile {
    type Err = LoadError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let json = Json::parse_lenient(text)?;
        let root = json.as_object().ok_or(LoadError::NotAnObject)?;
        let version_text = root
            .get("format_version")
            .and_then(Json::as_str)
            .ok_or(LoadError::MissingFormatVersion)?;
        let unsupported = || LoadError::UnsupportedFormat {
            version: version_text.to_owned(),
        };
        let format: FormatVersion = version_text.parse().map_err(|_| unsupported())?;
        let shape = format.shape().ok_or_else(unsupported)?;
        let mut reader = Reader::new(format, shape);
        let geometries = match shape {
            Shape::Current => reader.read_current(root)?,
            Shape::Legacy => reader.read_legacy(root),
        };
        Ok(GeometryFile {
            format,
            geometries,
            diagnostics: reader.diagnostics,
        })
    }
}

struct Reader {
    format: FormatVersion,
    shape: Shape,
    diagnostics: Vec<Diagnostic>,
    logged_fields: Vec<String>,
    logged_material_instance: bool,
    logged_cube_pivot: bool,
    logged_mesh: bool,
}

impl Reader {
    fn new(format: FormatVersion, shape: Shape) -> Self {
        let mut diagnostics = Vec::new();
        if format > FormatVersion::NEWEST_KNOWN {
            diagnostics.push(Diagnostic::NewerFormat { version: format });
        }
        Self {
            format,
            shape,
            diagnostics,
            logged_fields: Vec::new(),
            logged_material_instance: false,
            logged_cube_pivot: false,
            logged_mesh: false,
        }
    }

    fn check_fields(&mut self, object: &JsonObject, known: &[&str]) {
        for (key, _) in object.iter() {
            if !known.contains(&key) {
                self.log_field(key);
            }
        }
    }

    fn log_field(&mut self, field: &str) {
        if self.logged_fields.iter().any(|logged| logged == field) {
            return;
        }
        self.logged_fields.push(field.to_owned());
        self.diagnostics.push(Diagnostic::UnknownField {
            field: field.to_owned(),
        });
    }

    fn log_material_instance(&mut self) {
        if !self.logged_material_instance {
            self.logged_material_instance = true;
            self.diagnostics.push(Diagnostic::IgnoredMaterialInstance);
        }
    }

    fn log_mesh(&mut self, bone: &str) {
        if !self.logged_mesh {
            self.logged_mesh = true;
            self.diagnostics.push(Diagnostic::IgnoredMesh {
                bone: bone.to_owned(),
            });
        }
    }

    fn log_cube_pivot(&mut self, geometry: &str) {
        if !self.logged_cube_pivot {
            self.logged_cube_pivot = true;
            self.diagnostics.push(Diagnostic::CubePivotInOldFormat {
                geometry: geometry.to_owned(),
            });
        }
    }

    fn read_current(&mut self, root: &JsonObject) -> Result<Vec<Geometry>, LoadError> {
        self.check_fields(root, &CURRENT_ROOT_FIELDS);
        let entries = root
            .get("minecraft:geometry")
            .and_then(Json::as_array)
            .ok_or(LoadError::MissingGeometries)?;
        let mut geometries = Vec::with_capacity(entries.len());
        for entry in entries {
            match self.read_current_geometry(entry) {
                Ok(geometry) => geometries.push(geometry),
                Err(rejected) => self.diagnostics.push(rejected),
            }
        }
        Ok(geometries)
    }

    fn read_current_geometry(&mut self, entry: &Json) -> Result<Geometry, Diagnostic> {
        let reject = |identifier: Option<&str>, error| Diagnostic::RejectedGeometry {
            identifier: identifier.map(str::to_owned),
            error,
        };
        let object = entry.as_object().ok_or_else(|| {
            reject(
                None,
                GeometryError::InvalidField {
                    field: "minecraft:geometry",
                },
            )
        })?;
        self.check_fields(object, &CURRENT_GEOMETRY_FIELDS);
        let description = object
            .get("description")
            .and_then(Json::as_object)
            .ok_or_else(|| {
                reject(
                    None,
                    GeometryError::MissingField {
                        field: "description",
                    },
                )
            })?;
        self.check_fields(description, &DESCRIPTION_FIELDS);
        let identifier = string(description, "identifier")
            .map_err(|error| reject(None, error))?
            .ok_or_else(|| {
                reject(
                    None,
                    GeometryError::MissingField {
                        field: "identifier",
                    },
                )
            })?;
        let mut geometry = Geometry::new(identifier.to_owned(), self.format);
        self.read_description(
            &mut geometry,
            description,
            ["texture_width", "texture_height"],
        )
        .and_then(|()| self.read_bones(&mut geometry, object))
        .map_err(|error| reject(Some(identifier), error))?;
        Ok(geometry)
    }

    fn read_legacy(&mut self, root: &JsonObject) -> Vec<Geometry> {
        let mut geometries = Vec::new();
        for (key, value) in root.iter() {
            if key == "format_version" {
                continue;
            }
            if !key.starts_with(LEGACY_PREFIX) {
                self.log_field(key);
                continue;
            }
            let (identifier, parent) = match key.split_once(':') {
                Some((identifier, parent)) => (identifier, Some(parent)),
                None => (key, None),
            };
            match self.read_legacy_geometry(identifier, parent, value) {
                Ok(geometry) => geometries.push(geometry),
                Err(error) => self.diagnostics.push(Diagnostic::RejectedGeometry {
                    identifier: Some(identifier.to_owned()),
                    error,
                }),
            }
        }
        geometries
    }

    fn read_legacy_geometry(
        &mut self,
        identifier: &str,
        parent: Option<&str>,
        value: &Json,
    ) -> Result<Geometry, GeometryError> {
        let object = value
            .as_object()
            .ok_or(GeometryError::InvalidField { field: "geometry" })?;
        self.check_fields(object, &LEGACY_GEOMETRY_FIELDS);
        let mut geometry = Geometry::new(identifier.to_owned(), self.format);
        geometry.parent = parent.map(str::to_owned);
        self.read_description(&mut geometry, object, ["texturewidth", "textureheight"])?;
        self.read_bones(&mut geometry, object)?;
        Ok(geometry)
    }

    fn read_description(
        &mut self,
        geometry: &mut Geometry,
        object: &JsonObject,
        [width_field, height_field]: [&'static str; 2],
    ) -> Result<(), GeometryError> {
        let positive = |value: Option<f32>| value.filter(|value| *value > 0.0);
        geometry.texture_width = positive(number(object, width_field)?);
        geometry.texture_height = positive(number(object, height_field)?);
        geometry.visible_bounds_width = number(object, "visible_bounds_width")?;
        geometry.visible_bounds_height = number(object, "visible_bounds_height")?;
        geometry.visible_bounds_offset = vec3(object, "visible_bounds_offset")?;
        Ok(())
    }

    fn read_bones(
        &mut self,
        geometry: &mut Geometry,
        object: &JsonObject,
    ) -> Result<(), GeometryError> {
        let Some(entries) = object.get("bones") else {
            return Ok(());
        };
        let entries = entries
            .as_array()
            .ok_or(GeometryError::InvalidField { field: "bones" })?;
        self.logged_mesh = false;
        for entry in entries {
            let bone = self.read_bone(&geometry.identifier, entry)?;
            geometry.bones.push(bone);
        }
        Ok(())
    }

    fn read_bone(&mut self, geometry: &str, entry: &Json) -> Result<Bone, GeometryError> {
        let object = entry
            .as_object()
            .ok_or(GeometryError::InvalidField { field: "bones" })?;
        let legacy = self.shape == Shape::Legacy;
        self.check_fields(
            object,
            if legacy {
                &LEGACY_BONE_FIELDS
            } else {
                &CURRENT_BONE_FIELDS
            },
        );
        let name = string(object, "name")?.ok_or(GeometryError::MissingField { field: "name" })?;
        let mut bone = Bone::new(name.to_owned());
        bone.parent = string(object, "parent")?.map(str::to_owned);
        bone.pivot = vec3(object, "pivot")?.unwrap_or(Vec3::ZERO);
        bone.rotation = vec3(object, "rotation")?.unwrap_or(Vec3::ZERO);
        bone.mirror = boolean(object, "mirror")?.unwrap_or(false);
        bone.inflate = number(object, "inflate")?.unwrap_or(0.0);
        if legacy {
            bone.never_render = boolean(object, "neverRender")?.unwrap_or(false);
            if object.get("bind_pose_rotation").is_some() {
                self.diagnostics.push(Diagnostic::IgnoredBindPoseRotation {
                    bone: bone.name.clone(),
                });
            }
        } else {
            bone.binding = string(object, "binding")?.map(str::to_owned);
            if MESH_FIELDS.iter().any(|field| object.get(field).is_some()) {
                self.log_mesh(&bone.name);
            }
        }
        if let Some(cubes) = object.get("cubes") {
            let cubes = cubes
                .as_array()
                .ok_or(GeometryError::InvalidField { field: "cubes" })?;
            for cube in cubes {
                let cube = self.read_cube(geometry, &bone.name, cube)?;
                bone.cubes.push(cube);
            }
        }
        if let Some(locators) = object.get("locators") {
            bone.locators = self.read_locators(locators)?;
        }
        Ok(bone)
    }

    fn read_cube(
        &mut self,
        geometry: &str,
        bone: &str,
        entry: &Json,
    ) -> Result<Cube, GeometryError> {
        let object = entry
            .as_object()
            .ok_or(GeometryError::InvalidField { field: "cubes" })?;
        let legacy = self.shape == Shape::Legacy;
        self.check_fields(
            object,
            if legacy {
                &LEGACY_CUBE_FIELDS
            } else {
                &CURRENT_CUBE_FIELDS
            },
        );
        let origin =
            vec3(object, "origin")?.ok_or(GeometryError::MissingField { field: "origin" })?;
        let size = vec3(object, "size")?.ok_or(GeometryError::MissingField { field: "size" })?;
        if size.min_element() < 0.0 {
            self.diagnostics.push(Diagnostic::NegativeSize {
                geometry: geometry.to_owned(),
                bone: bone.to_owned(),
            });
        }
        let uv = match object.get("uv") {
            None => CubeUv::Box(Vec2::ZERO),
            Some(Json::Object(faces)) if !legacy => {
                CubeUv::PerFace(self.read_per_face(geometry, faces)?)
            }
            Some(value) => CubeUv::Box(
                numbers::<2>(value)
                    .map(Vec2::from)
                    .ok_or(GeometryError::InvalidField { field: "uv" })?,
            ),
        };
        let mut cube = Cube::new(origin, size.max(Vec3::ZERO), uv);
        cube.inflate = number(object, "inflate")?;
        cube.mirror = boolean(object, "mirror")?;
        if !legacy {
            cube.rotation = vec3(object, "rotation")?.unwrap_or(Vec3::ZERO);
            cube.pivot = vec3(object, "pivot")?;
            if cube.pivot.is_some() && self.format == FormatVersion::V1_12_0 {
                self.log_cube_pivot(geometry);
            }
        }
        Ok(cube)
    }

    fn read_per_face(
        &mut self,
        geometry: &str,
        faces: &JsonObject,
    ) -> Result<PerFaceUv, GeometryError> {
        let mut per_face = PerFaceUv::default();
        for (key, value) in faces.iter() {
            let Ok(face) = key.parse::<Face>() else {
                self.log_field(key);
                continue;
            };
            let object = value
                .as_object()
                .ok_or(GeometryError::InvalidField { field: "uv" })?;
            self.check_fields(object, &FACE_UV_FIELDS);
            let uv = vec2(object, "uv")?.ok_or(GeometryError::MissingField { field: "uv" })?;
            let mut face_uv = FaceUv::new(uv);
            face_uv.uv_size = vec2(object, "uv_size")?;
            if let Some(degrees) = object.get("uv_rotation") {
                match degrees.as_f64().and_then(UvRotation::from_degrees) {
                    Some(rotation) => face_uv.rotation = rotation,
                    None => self.diagnostics.push(Diagnostic::InvalidUvRotation {
                        geometry: geometry.to_owned(),
                    }),
                }
            }
            if object.get("material_instance").is_some() {
                self.log_material_instance();
            }
            per_face.set(face, face_uv);
        }
        Ok(per_face)
    }

    fn read_locators(&mut self, value: &Json) -> Result<Vec<Locator>, GeometryError> {
        let invalid = GeometryError::InvalidField { field: "locators" };
        let entries = value.as_object().ok_or(invalid.clone())?;
        let mut locators = Vec::with_capacity(entries.len());
        for (name, entry) in entries.iter() {
            if let Some(offset) = numbers::<3>(entry) {
                locators.push(Locator::new(name.to_owned(), Vec3::from(offset)));
                continue;
            }
            let object = match entry {
                Json::Object(object) if self.shape == Shape::Current => object,
                _ => return Err(invalid),
            };
            self.check_fields(object, &LOCATOR_FIELDS);
            let offset =
                vec3(object, "offset")?.ok_or(GeometryError::MissingField { field: "offset" })?;
            let mut locator = Locator::new(name.to_owned(), offset);
            locator.rotation = vec3(object, "rotation")?.unwrap_or(Vec3::ZERO);
            locator.ignore_inherited_scale =
                boolean(object, "ignore_inherited_scale")?.unwrap_or(false);
            locators.push(locator);
        }
        Ok(locators)
    }
}

fn string<'a>(
    object: &'a JsonObject,
    field: &'static str,
) -> Result<Option<&'a str>, GeometryError> {
    object
        .get(field)
        .map(|value| value.as_str().ok_or(GeometryError::InvalidField { field }))
        .transpose()
}

fn boolean(object: &JsonObject, field: &'static str) -> Result<Option<bool>, GeometryError> {
    object
        .get(field)
        .map(|value| value.as_bool().ok_or(GeometryError::InvalidField { field }))
        .transpose()
}

fn number(object: &JsonObject, field: &'static str) -> Result<Option<f32>, GeometryError> {
    object
        .get(field)
        .map(|value| {
            value
                .as_f64()
                .map(|number| number as f32)
                .ok_or(GeometryError::InvalidField { field })
        })
        .transpose()
}

fn vec3(object: &JsonObject, field: &'static str) -> Result<Option<Vec3>, GeometryError> {
    object
        .get(field)
        .map(|value| {
            numbers::<3>(value)
                .map(Vec3::from)
                .ok_or(GeometryError::InvalidField { field })
        })
        .transpose()
}

fn vec2(object: &JsonObject, field: &'static str) -> Result<Option<Vec2>, GeometryError> {
    object
        .get(field)
        .map(|value| {
            numbers::<2>(value)
                .map(Vec2::from)
                .ok_or(GeometryError::InvalidField { field })
        })
        .transpose()
}

fn numbers<const N: usize>(value: &Json) -> Option<[f32; N]> {
    let elements = value.as_array()?;
    if elements.len() != N {
        return None;
    }
    let mut out = [0.0; N];
    for (slot, element) in out.iter_mut().zip(elements) {
        *slot = element.as_f64()? as f32;
    }
    Some(out)
}
