use std::collections::HashMap;

use mcrs_minecraft_pack_file::{Json, JsonObject, PackFileError};

#[derive(Clone, Debug, Default)]
pub struct ClipLibrary {
    clips: HashMap<String, JsonObject>,
}

impl ClipLibrary {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_file(&mut self, text: &str) -> Result<(), PackFileError> {
        read_objects(text, "animations", &mut self.clips)
    }

    #[must_use]
    pub fn get(&self, identifier: &str) -> Option<&JsonObject> {
        self.clips.get(identifier)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.clips.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.clips.is_empty()
    }
}

pub(crate) fn read_objects(
    text: &str,
    member: &'static str,
    objects: &mut HashMap<String, JsonObject>,
) -> Result<(), PackFileError> {
    let root = Json::parse_lenient(text).map_err(PackFileError::Syntax)?;
    let members = root
        .as_object()
        .and_then(|root| root.get(member))
        .and_then(Json::as_object)
        .ok_or(PackFileError::NoRoot(member))?;
    for (identifier, value) in members.iter() {
        if let Some(object) = value.as_object() {
            objects.insert(identifier.into(), object.clone());
        }
    }
    Ok(())
}
