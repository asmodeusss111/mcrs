use mcrs_molang::{
    Arguments, LiteralKey, Milestone, QueryDeclaration, QueryRegistry, QueryScope, Rate,
    UseContext, ValueType,
};

use crate::property::{PROPERTY_QUERY, PropertyDeclarations, PropertyId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EntityQuery {
    LifeTime,
    DeltaTime,
    FrameAlpha,
    TimeOfDay,
    ModifiedDistanceMoved,
    ModifiedMoveSpeed,
    GroundSpeed,
    VerticalSpeed,
    IsMoving,
    IsOnGround,
    IsInWater,
    TargetXRotation,
    TargetYRotation,
    BodyYRotation,
    HeadXRotation(Option<u8>),
    HeadYRotation(Option<u8>),
    IsBaby,
    IsAlive,
    HurtTime,
    DeathTicks,
    Variant,
    VariantIdentifier,
    VariantAsset,
    VariantModel,
    ModelScale,
    IsSaddled,
    Pose,
    IsOnFire,
    IsSneaking,
    IsSprinting,
    IsSwimming,
    IsInvisible,
    IsFallFlying,
    IsSpinAttacking,
    IsUsingItem,
    SwimAmount,
    FallFlyingTicks,
    VelocityX,
    VelocityZ,
    TickVelocityLengthSquared,
    BedYRotation,
    HasBed,
    IsRiding,
    HasRider,
    AnimTime,
    KeyFrameLerpTime,
    AllAnimationsFinished,
    AnyAnimationFinished,
    Property(PropertyId),
    HasProperty(Option<PropertyId>),
}

struct Row {
    name: &'static str,
    query: EntityQuery,
    result: ValueType,
    rate: Rate,
    scope: QueryScope,
    milestone: Milestone,
}

const fn row(name: &'static str, query: EntityQuery, rate: Rate) -> Row {
    Row {
        name,
        query,
        result: ValueType::Number,
        rate,
        scope: QueryScope::Entity,
        milestone: Milestone::One,
    }
}

const fn text(name: &'static str, query: EntityQuery) -> Row {
    Row {
        result: ValueType::String,
        ..row(name, query, Rate::EntityTick)
    }
}

const fn any(name: &'static str, query: EntityQuery, rate: Rate) -> Row {
    Row {
        scope: QueryScope::Any,
        ..row(name, query, rate)
    }
}

const fn later(row: Row, milestone: Milestone) -> Row {
    Row { milestone, ..row }
}

use EntityQuery as Q;
use Rate::{AnimationFrame, EntityFrame, EntityTick, Frame};

const ROWS: [Row; 49] = [
    row("has_property", Q::HasProperty(None), EntityTick),
    row("life_time", Q::LifeTime, EntityFrame),
    any("delta_time", Q::DeltaTime, EntityFrame),
    any("frame_alpha", Q::FrameAlpha, Frame),
    any("time_of_day", Q::TimeOfDay, Frame),
    row(
        "modified_distance_moved",
        Q::ModifiedDistanceMoved,
        EntityFrame,
    ),
    row("modified_move_speed", Q::ModifiedMoveSpeed, EntityFrame),
    later(
        row("ground_speed", Q::GroundSpeed, EntityTick),
        Milestone::Two,
    ),
    later(
        row("vertical_speed", Q::VerticalSpeed, EntityTick),
        Milestone::Two,
    ),
    later(row("is_moving", Q::IsMoving, EntityTick), Milestone::Two),
    later(
        row("is_on_ground", Q::IsOnGround, EntityTick),
        Milestone::Two,
    ),
    later(row("is_in_water", Q::IsInWater, EntityTick), Milestone::Two),
    row("target_x_rotation", Q::TargetXRotation, EntityFrame),
    row("target_y_rotation", Q::TargetYRotation, EntityFrame),
    row("body_y_rotation", Q::BodyYRotation, EntityFrame),
    row("head_x_rotation", Q::HeadXRotation(None), EntityFrame),
    row("head_y_rotation", Q::HeadYRotation(None), EntityFrame),
    row("is_baby", Q::IsBaby, EntityTick),
    row("is_alive", Q::IsAlive, EntityTick),
    row("hurt_time", Q::HurtTime, EntityTick),
    row("death_ticks", Q::DeathTicks, EntityFrame),
    row("variant", Q::Variant, EntityTick),
    text("variant_identifier", Q::VariantIdentifier),
    text("variant_asset", Q::VariantAsset),
    text("variant_model", Q::VariantModel),
    row("model_scale", Q::ModelScale, EntityTick),
    row("is_saddled", Q::IsSaddled, EntityTick),
    text("pose", Q::Pose),
    row("is_on_fire", Q::IsOnFire, EntityTick),
    row("is_sneaking", Q::IsSneaking, EntityTick),
    row("is_sprinting", Q::IsSprinting, EntityTick),
    row("is_swimming", Q::IsSwimming, EntityTick),
    row("is_invisible", Q::IsInvisible, EntityTick),
    row("is_fall_flying", Q::IsFallFlying, EntityTick),
    row("is_spin_attacking", Q::IsSpinAttacking, EntityTick),
    row("is_using_item", Q::IsUsingItem, EntityTick),
    row("swim_amount", Q::SwimAmount, EntityFrame),
    row("fall_flying_ticks", Q::FallFlyingTicks, EntityTick),
    row("velocity_x", Q::VelocityX, EntityFrame),
    row("velocity_z", Q::VelocityZ, EntityFrame),
    row(
        "tick_velocity_length_squared",
        Q::TickVelocityLengthSquared,
        EntityTick,
    ),
    row("bed_y_rotation", Q::BedYRotation, EntityFrame),
    row("has_bed", Q::HasBed, EntityTick),
    row("is_riding", Q::IsRiding, EntityTick),
    row("has_rider", Q::HasRider, EntityTick),
    row("anim_time", Q::AnimTime, AnimationFrame),
    row("key_frame_lerp_time", Q::KeyFrameLerpTime, AnimationFrame),
    row(
        "all_animations_finished",
        Q::AllAnimationsFinished,
        AnimationFrame,
    ),
    row(
        "any_animation_finished",
        Q::AnyAnimationFinished,
        AnimationFrame,
    ),
];

impl EntityQuery {
    fn row(self) -> Option<&'static Row> {
        let base = match self {
            Self::HeadXRotation(_) => Self::HeadXRotation(None),
            Self::HeadYRotation(_) => Self::HeadYRotation(None),
            Self::HasProperty(_) => Self::HasProperty(None),
            other => other,
        };
        ROWS.iter().find(|row| row.query == base)
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Property(_) => PROPERTY_QUERY,
            query => query.row().map_or("", |row| row.name),
        }
    }

    #[must_use]
    pub fn rate(self) -> Rate {
        match self {
            Self::Property(id) => id.rate(),
            query => query.row().map_or(Rate::EntityFrame, |row| row.rate),
        }
    }

    #[must_use]
    pub fn registry(properties: &PropertyDeclarations) -> QueryRegistry {
        let mut registry = QueryRegistry::new(UseContext::Entity);
        for row in &ROWS {
            let arguments = match row.query {
                Self::HeadXRotation(_) | Self::HeadYRotation(_) => Arguments::Literals(1),
                Self::HasProperty(_) => Arguments::Strings(1),
                _ => Arguments::None,
            };
            registry.declare(QueryDeclaration {
                name: row.name.into(),
                arguments,
                result: row.result,
                rate: row.rate,
                scope: row.scope,
                milestone: row.milestone,
            });
        }
        properties.declare_queries(&mut registry);
        registry
    }

    #[must_use]
    pub fn from_declaration(
        name: &str,
        arguments: &[LiteralKey],
        properties: &PropertyDeclarations,
    ) -> Option<Self> {
        if name == PROPERTY_QUERY {
            let [LiteralKey::String(property)] = arguments else {
                return None;
            };
            return properties.id(property).map(Self::Property);
        }
        let query = ROWS.iter().find(|row| row.name == name)?.query;
        let head = || match arguments.first() {
            Some(LiteralKey::Number(bits)) => {
                let value = f32::from_bits(*bits);
                (value.fract() == 0.0 && (0.0..=255.0).contains(&value)).then_some(value as u8)
            }
            _ => None,
        };
        Some(match query {
            Self::HeadXRotation(_) => Self::HeadXRotation(head()),
            Self::HeadYRotation(_) => Self::HeadYRotation(head()),
            Self::HasProperty(_) => Self::HasProperty(match arguments {
                [LiteralKey::String(property)] => properties.id(property),
                _ => None,
            }),
            other => other,
        })
    }

    #[must_use]
    pub const fn is_animation_supplied(self) -> bool {
        matches!(
            self,
            Self::DeltaTime
                | Self::AnimTime
                | Self::KeyFrameLerpTime
                | Self::AllAnimationsFinished
                | Self::AnyAnimationFinished
        )
    }
}
