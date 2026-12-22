use std::path::PathBuf;

use mcrs_minecraft_entity_animation::{ClipLibrary, ControllerLibrary, PropertyDeclarations, Rig};
use mcrs_minecraft_entity_geometry::GeometryFile;
use mcrs_minecraft_entity_model::BakedGeometry;
use mcrs_minecraft_pack_file::ClientEntityFile;

pub fn entity_pack() -> PathBuf {
    std::fs::canonicalize("../../../..")
        .unwrap()
        .join("assets/mcrs/entity")
}

pub fn read(path: &str) -> String {
    std::fs::read_to_string(entity_pack().join(path)).unwrap()
}

pub fn rig(mob: &str) -> Rig {
    let definition = ClientEntityFile::parse(&read(&format!("entity/{mob}.entity.json"))).unwrap();
    let mut library = ClipLibrary::new();
    library
        .add_file(&read(&format!("animations/{mob}.animation.json")))
        .unwrap();
    let mut diagnostics = Vec::new();
    let rig = Rig::compile(
        &definition,
        &library,
        &ControllerLibrary::new(),
        &PropertyDeclarations::default(),
        &mut diagnostics,
    );
    assert!(diagnostics.is_empty(), "{mob}: {diagnostics:#?}");
    rig
}

pub fn geometries(file: &str) -> Vec<BakedGeometry> {
    let file: GeometryFile = read(&format!("geometry/{file}.json")).parse().unwrap();
    let mut diagnostics = file.diagnostics.clone();
    file.geometries
        .iter()
        .map(|geometry| geometry.bake(&mut diagnostics).unwrap())
        .collect()
}
