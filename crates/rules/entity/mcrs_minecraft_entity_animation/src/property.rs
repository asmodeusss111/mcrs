use core::fmt;

use mcrs_minecraft_numeric as numeric;
use mcrs_molang::{
    Arguments, Literal, LiteralKey, QueryDeclaration, QueryRegistry, Rate, Value, ValueType,
    string_hash,
};

pub(crate) const PROPERTY_QUERY: &str = "property";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PropertyKind {
    InterpolatedNumber,
    SteppedNumber,
    Flag,
    Text(Vec<String>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum ValueKind {
    InterpolatedNumber,
    SteppedNumber,
    Flag,
    Text,
}

impl ValueKind {
    const fn value_type(self) -> ValueType {
        match self {
            Self::InterpolatedNumber | Self::SteppedNumber | Self::Flag => ValueType::Number,
            Self::Text => ValueType::String,
        }
    }

    const fn rate(self) -> Rate {
        match self {
            Self::InterpolatedNumber => Rate::EntityFrame,
            Self::SteppedNumber | Self::Flag | Self::Text => Rate::EntityTick,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PropertyId {
    index: u16,
    kind: ValueKind,
}

impl PropertyId {
    #[must_use]
    pub fn default_value(self) -> Value {
        match self.kind.value_type() {
            ValueType::String => Value::String(string_hash("")),
            ValueType::Number | ValueType::Resource => Value::Number(0.0),
        }
    }

    pub(crate) const fn rate(self) -> Rate {
        self.kind.rate()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropertyError {
    NameWithoutNamespace,
    AlreadyDeclared,
    TooManyProperties,
    KindMismatch,
    Undeclared,
    NotFinite,
    UnknownText,
}

impl fmt::Display for PropertyError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NameWithoutNamespace => "a property name is not `namespace:name`",
            Self::AlreadyDeclared => "the property is already declared",
            Self::TooManyProperties => "too many properties are declared",
            Self::KindMismatch => "the value is not of the declared kind of the property",
            Self::Undeclared => "no property has this id",
            Self::NotFinite => "the number is not finite",
            Self::UnknownText => "the text is not in the list of the property",
        })
    }
}

impl core::error::Error for PropertyError {}

#[cfg_attr(feature = "bevy", derive(bevy_ecs::resource::Resource))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PropertyDeclarations {
    declared: Vec<DeclaredProperty>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeclaredProperty {
    name: Box<str>,
    id: PropertyId,
    kind: PropertyKind,
}

impl PropertyDeclarations {
    pub fn declare(&mut self, name: &str, kind: PropertyKind) -> Result<PropertyId, PropertyError> {
        if !name
            .split_once(':')
            .is_some_and(|(namespace, path)| !namespace.is_empty() && !path.is_empty())
        {
            return Err(PropertyError::NameWithoutNamespace);
        }
        if self.id(name).is_some() {
            return Err(PropertyError::AlreadyDeclared);
        }
        let index =
            u16::try_from(self.declared.len()).map_err(|_| PropertyError::TooManyProperties)?;
        let value_kind = match kind {
            PropertyKind::InterpolatedNumber => ValueKind::InterpolatedNumber,
            PropertyKind::SteppedNumber => ValueKind::SteppedNumber,
            PropertyKind::Flag => ValueKind::Flag,
            PropertyKind::Text(_) => ValueKind::Text,
        };
        let id = PropertyId {
            index,
            kind: value_kind,
        };
        self.declared.push(DeclaredProperty {
            name: name.into(),
            id,
            kind,
        });
        Ok(id)
    }

    fn value(&self, id: PropertyId, literal: Literal<'_>) -> Result<Value, PropertyError> {
        let declared = self
            .declared
            .get(usize::from(id.index))
            .filter(|declared| declared.id == id)
            .ok_or(PropertyError::Undeclared)?;
        match (&declared.kind, literal) {
            (
                PropertyKind::InterpolatedNumber | PropertyKind::SteppedNumber,
                Literal::Number(number),
            ) => {
                if number.is_finite() {
                    Ok(Value::Number(number))
                } else {
                    Err(PropertyError::NotFinite)
                }
            }
            (PropertyKind::Flag, Literal::Bool(flag)) => {
                Ok(Value::Number(if flag { 1.0 } else { 0.0 }))
            }
            (PropertyKind::Text(texts), Literal::String(text)) => {
                if texts.iter().any(|declared| declared == text) {
                    Ok(Value::String(string_hash(text)))
                } else {
                    Err(PropertyError::UnknownText)
                }
            }
            _ => Err(PropertyError::KindMismatch),
        }
    }

    pub(crate) fn id(&self, name: &str) -> Option<PropertyId> {
        self.declared
            .iter()
            .find(|property| &*property.name == name)
            .map(|property| property.id)
    }

    pub(crate) fn declare_queries(&self, registry: &mut QueryRegistry) {
        registry.declare_family(PROPERTY_QUERY, Arguments::Strings(1));
        for DeclaredProperty { name, id, .. } in &self.declared {
            registry.declare_case(
                QueryDeclaration::entity(
                    PROPERTY_QUERY,
                    id.kind.value_type(),
                    Arguments::Strings(1),
                    id.kind.rate(),
                ),
                vec![LiteralKey::String(name.clone())],
            );
        }
    }
}

#[cfg_attr(feature = "bevy", derive(bevy_ecs::component::Component))]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityProperties {
    values: Vec<PropertyEntry>,
    revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PropertyEntry {
    id: PropertyId,
    previous: Value,
    current: Value,
    age: u32,
    next: Option<NextValue>,
    changed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct NextValue {
    value: Value,
    age: u32,
}

impl PropertyEntry {
    fn newest(&self) -> Value {
        self.next.map_or(self.current, |next| next.value)
    }
}

impl EntityProperties {
    pub fn set_at_age(
        &mut self,
        declarations: &PropertyDeclarations,
        id: PropertyId,
        value: Literal<'_>,
        age: u32,
    ) -> Result<(), PropertyError> {
        let value = declarations.value(id, value)?;
        let Some(held) = self.values.iter_mut().find(|held| held.id == id) else {
            self.push(id, value, age);
            return Ok(());
        };
        if held.newest() != value {
            self.revision = self.revision.wrapping_add(1);
            held.changed = self.revision;
        }
        if let Some(next) = held.next
            && next.age < age
        {
            held.previous = held.current;
            held.current = next.value;
            held.age = next.age;
            held.next = None;
        }
        if held.age == age {
            held.current = value;
        } else {
            held.next = Some(NextValue { value, age });
        }
        Ok(())
    }

    pub fn snap(
        &mut self,
        declarations: &PropertyDeclarations,
        id: PropertyId,
        value: Literal<'_>,
    ) -> Result<(), PropertyError> {
        let value = declarations.value(id, value)?;
        let Some(held) = self.values.iter_mut().find(|held| held.id == id) else {
            self.push(id, value, 0);
            return Ok(());
        };
        if held.newest() != value {
            self.revision = self.revision.wrapping_add(1);
            held.changed = self.revision;
        }
        held.previous = value;
        held.current = value;
        held.age = 0;
        held.next = None;
        Ok(())
    }

    fn push(&mut self, id: PropertyId, value: Value, age: u32) {
        self.revision = self.revision.wrapping_add(1);
        self.values.push(PropertyEntry {
            id,
            previous: value,
            current: value,
            age,
            next: None,
            changed: self.revision,
        });
    }

    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[must_use]
    pub fn changed_since(&self, id: PropertyId, revision: u64) -> bool {
        self.entry(id).is_some_and(|entry| entry.changed > revision)
    }

    #[must_use]
    pub fn has(&self, id: PropertyId) -> bool {
        self.entry(id).is_some()
    }

    #[must_use]
    pub fn current(&self, id: PropertyId) -> Value {
        self.entry(id)
            .map_or_else(|| id.default_value(), PropertyEntry::newest)
    }

    #[must_use]
    pub fn at_frame(&self, id: PropertyId, age: u32, partial_tick: f32) -> Value {
        let Some(entry) = self.entry(id) else {
            return id.default_value();
        };
        let (previous, current, at) = match entry.next {
            Some(next) if next.age <= age => (entry.current, next.value, next.age),
            _ => (entry.previous, entry.current, entry.age),
        };
        match (id.kind, previous, current) {
            (ValueKind::InterpolatedNumber, Value::Number(previous), Value::Number(current))
                if at == age =>
            {
                Value::Number(numeric::lerp(partial_tick, previous, current))
            }
            _ => current,
        }
    }

    fn entry(&self, id: PropertyId) -> Option<&PropertyEntry> {
        self.values.iter().find(|entry| entry.id == id)
    }
}
