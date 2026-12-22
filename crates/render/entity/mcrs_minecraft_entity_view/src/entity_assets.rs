use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::num::NonZero;
use std::ops::Range;

use bevy::log::warn;
use bevy::prelude::Resource;
use glam::Vec3;
use mcrs_minecraft_entity_animation::{EntityProperties, EntityQuery, PropertyDeclarations};
use mcrs_minecraft_entity_kind::{EntitySize, has_kind};
use mcrs_minecraft_entity_type_key::entity_type_keys::EntityType;
use mcrs_minecraft_entity_visual::VariantId;
use mcrs_minecraft_registries::Registries;
use mcrs_minecraft_render_controller::RenderQuery;
use mcrs_minecraft_resource::ResourceLocation;
use mcrs_minecraft_resource_pack::{MISSING_SIZE, PackError, missing_pixels, pack_path};
use mcrs_minecraft_resource_set::resource_set::ResourceSet;
use mcrs_molang::string_hash;
use serde::Deserialize;

use mcrs_minecraft_entity_library::{
    EntityLibrary, EntityPack, SKIN_SIDE, TextureImage, VARIANT_REGISTRIES, VariantInfo, Variants,
};

pub const SKIN_SLOTS: u16 = 256;

pub(crate) const MISSING_TEXTURE: &str = "mcrs:missing";

#[derive(Clone, Debug, Default, Resource)]
pub struct EntityAssets {
    pub generation: u32,
    pub pack: EntityPack,
    pub library: EntityLibrary,
    pub kinds: HashMap<EntityType, usize>,
    pub(crate) variants: Variants,
    pub equipment_textures: HashMap<(String, String), String>,
    pub radii: Vec<f32>,
    texture_hashes: HashMap<u64, u16>,
}

impl EntityAssets {
    pub fn index_textures(&mut self) {
        self.texture_hashes = self
            .library
            .textures
            .iter()
            .map(|(identifier, variant)| (string_hash(identifier), *variant))
            .collect();
    }

    #[must_use]
    pub fn texture(&self, hash: u64) -> u16 {
        self.texture_hashes
            .get(&hash)
            .or_else(|| self.texture_hashes.get(&string_hash(MISSING_TEXTURE)))
            .copied()
            .unwrap_or(0)
    }

    #[must_use]
    pub fn variant(&self, kind: EntityType, variant: Option<VariantId>) -> Option<&VariantInfo> {
        self.variants.get(kind, variant)
    }

    #[must_use]
    pub fn equipment_texture(&self, asset: String, layer: String) -> Option<&str> {
        self.equipment_textures
            .get(&(asset, layer))
            .map(String::as_str)
    }

    pub(crate) fn layers_read_newer(
        &self,
        definition: u16,
        properties: &EntityProperties,
        seen: Option<u64>,
    ) -> bool {
        self.pack
            .entities
            .get(usize::from(definition))
            .is_some_and(|entity| {
                entity.controllers.queries().any(|query| match query {
                    RenderQuery::Entity(
                        EntityQuery::Property(id) | EntityQuery::HasProperty(Some(id)),
                    ) => seen.is_none_or(|seen| properties.changed_since(*id, seen)),
                    _ => false,
                })
            })
    }

    pub fn log_built(&self) {
        bevy::log::info!(
            definitions = self.library.definitions.len(),
            textures = self.library.textures.len(),
            diagnostics = self.pack.diagnostics.len(),
            "entity assets built"
        );
        for diagnostic in &self.pack.diagnostics {
            bevy::log::warn!("{diagnostic}");
        }
    }
}

#[must_use]
pub(crate) fn texture_identifier(path: &str) -> String {
    match path.strip_prefix("textures/") {
        Some(rest) => format!("minecraft:{rest}"),
        None if path.contains(':') => path.to_owned(),
        None => format!("minecraft:{path}"),
    }
}

pub(crate) fn skin_identifier(slot: u16) -> String {
    format!("mcrs:skin/{slot}")
}

pub(crate) fn skin_textures() -> impl Iterator<Item = TextureImage> {
    (0..SKIN_SLOTS).map(|slot| TextureImage {
        identifier: skin_identifier(slot),
        width: SKIN_WIDTH,
        height: SKIN_SIDE,
        rgba: Vec::new(),
    })
}

const MAX_ARRAY_LAYERS: u32 = 2048;

const SKIN_WIDTH: NonZero<u32> = NonZero::new(SKIN_SIDE).unwrap();

const MISSING_WIDTH: NonZero<u32> = NonZero::new(MISSING_SIZE).unwrap();

impl EntityAssets {
    #[must_use]
    pub fn build(
        resources: &ResourceSet,
        registries: &Registries,
        properties: &PropertyDeclarations,
        array_layers: u32,
        generation: u32,
    ) -> Self {
        let pack = EntityPack::repository(properties);
        let mut assets = Self {
            generation,
            ..Self::default()
        };
        let mut identifiers: BTreeSet<String> = BTreeSet::new();
        for registry in &VARIANT_REGISTRIES {
            (registry.add)(registries, registry, &mut assets.variants, &mut identifiers);
        }
        add_equipment(resources, &mut assets.equipment_textures, &mut identifiers);
        for entity in &pack.entities {
            identifiers.extend(
                entity
                    .resources
                    .textures
                    .iter()
                    .map(|(_, path)| texture_identifier(path)),
            );
        }
        let textures = textures(resources, identifiers);
        assets.add_pack(pack, textures, array_layers);
        assets
    }

    pub(crate) fn add_pack(
        &mut self,
        pack: EntityPack,
        mut textures: Vec<TextureImage>,
        array_layers: u32,
    ) {
        textures.extend(skin_textures());
        self.add_kinds(&pack);
        self.library = EntityLibrary::build(
            &pack.sources(),
            &textures,
            array_layers.min(MAX_ARRAY_LAYERS),
        );
        self.library.skin_variants = skin_variants(&self.library);
        self.pack = pack;
        self.index_textures();
    }
    fn add_kinds(&mut self, pack: &EntityPack) {
        self.radii = pack
            .entities
            .iter()
            .enumerate()
            .map(|(index, entity)| {
                let kind = EntityType::read(&entity.resources.identifier);
                if let Some(kind) = kind {
                    self.kinds.insert(kind, index);
                }
                let size = kind
                    .filter(|kind| has_kind(*kind))
                    .map_or(EntitySize::default(), EntitySize::of);
                let half = size.width / 2.0 + 0.5;
                let box_radius = Vec3::new(half, (size.height + 0.5).max(0.5), half).length();
                let bounds = entity
                    .geometries
                    .iter()
                    .flatten()
                    .map(|geometry| {
                        let bounds = geometry.visible_bounds;
                        bounds.min.abs().max(bounds.max.abs()).length()
                    })
                    .fold(0.0f32, f32::max);
                box_radius.max(bounds)
            })
            .collect();
    }
}

fn skin_variants(library: &EntityLibrary) -> Range<u16> {
    let variant = |slot: u16| library.textures.get(&skin_identifier(slot)).copied();
    match (variant(0), variant(SKIN_SLOTS - 1)) {
        (Some(first), Some(last)) if last.checked_sub(first) == Some(SKIN_SLOTS - 1) => {
            first..last + 1
        }
        _ => {
            warn!("the skin layers do not fit in the entity textures; players draw default skins");
            0..0
        }
    }
}

#[derive(Deserialize)]
struct EquipmentAsset {
    #[serde(default)]
    layers: BTreeMap<String, Vec<EquipmentLayer>>,
}

#[derive(Deserialize)]
struct EquipmentLayer {
    texture: String,
}

fn add_equipment(
    resources: &ResourceSet,
    equipment_textures: &mut HashMap<(String, String), String>,
    identifiers: &mut BTreeSet<String>,
) {
    for (asset, bytes) in resources.entries("equipment", "json") {
        let file = match serde_json::from_slice::<EquipmentAsset>(bytes) {
            Ok(file) => file,
            Err(error) => {
                warn!("equipment asset {asset}: {error}");
                continue;
            }
        };
        for (layer, entries) in file.layers {
            let Some(texture) = entries.first().map(|entry| entry.texture.as_str()) else {
                continue;
            };
            let Ok(location) = ResourceLocation::read(texture) else {
                warn!("equipment asset {asset}: texture {texture:?} is not a resource location");
                continue;
            };
            let identifier = format!(
                "{}:entity/equipment/{layer}/{}",
                location.namespace(),
                location.path()
            );
            identifiers.insert(identifier.clone());
            equipment_textures.insert((asset.clone(), layer), identifier);
        }
    }
}

fn textures(resources: &ResourceSet, identifiers: BTreeSet<String>) -> Vec<TextureImage> {
    let mut textures = vec![TextureImage {
        identifier: MISSING_TEXTURE.to_owned(),
        width: MISSING_WIDTH,
        height: MISSING_SIZE,
        rgba: missing_pixels(),
    }];
    for identifier in identifiers {
        let location = match ResourceLocation::read(&identifier) {
            Ok(location) => location,
            Err(error) => {
                warn!("{error}");
                continue;
            }
        };
        let path = pack_path(location, "textures", "png");
        let image = match resources.files().image(&path) {
            Ok(image) => image,
            Err(PackError::Missing { .. }) => continue,
            Err(error) => {
                warn!("{error}");
                continue;
            }
        };
        if let Some(width) = NonZero::new(image.width) {
            textures.push(TextureImage {
                identifier,
                width,
                height: image.height,
                rgba: image.rgba,
            });
        } else {
            warn!("{path} is an entity texture of zero width");
        }
    }
    textures
}
