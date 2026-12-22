use glam::Vec3;
use mcrs_minecraft_pack_file::{DiagnosticKind, FieldCompiler, Json};
use mcrs_molang::Expression;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LoopMode {
    #[default]
    Once,
    Loop,
    HoldOnLastFrame,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LerpMode {
    #[default]
    Linear,
    CatmullRom,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VectorValue {
    Uniform(Expression),
    Axes(Box<[Expression; 3]>),
}

impl VectorValue {
    #[must_use]
    pub fn axes(&self) -> [&Expression; 3] {
        match self {
            Self::Uniform(all) => [all; 3],
            Self::Axes(axes) => axes.each_ref(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Keyframe {
    pub time: f32,
    pub pre: VectorValue,
    pub post: VectorValue,
    pub lerp_mode: LerpMode,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Channel {
    pub keyframes: Vec<Keyframe>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Segment {
    Pre(usize),
    Post(usize),
    Linear { from: usize, alpha: f32 },
    CatmullRom { from: usize, alpha: f32 },
}

impl Segment {
    #[must_use]
    pub const fn alpha(self) -> f32 {
        match self {
            Self::Pre(_) | Self::Post(_) => 0.0,
            Self::Linear { alpha, .. } | Self::CatmullRom { alpha, .. } => alpha,
        }
    }
}

impl Channel {
    #[must_use]
    pub fn segment(&self, time: f32) -> Option<Segment> {
        let after = self.keyframes.partition_point(|key| key.time <= time);
        let Some(from) = after.checked_sub(1) else {
            return (!self.keyframes.is_empty()).then_some(Segment::Pre(0));
        };
        let (Some(a), Some(b)) = (self.keyframes.get(from), self.keyframes.get(after)) else {
            return Some(Segment::Post(from));
        };
        let alpha = (time - a.time) / (b.time - a.time);
        let catmull_rom =
            a.lerp_mode == LerpMode::CatmullRom || b.lerp_mode == LerpMode::CatmullRom;
        Some(if catmull_rom {
            Segment::CatmullRom { from, alpha }
        } else {
            Segment::Linear { from, alpha }
        })
    }

    #[must_use]
    pub fn neighbours(&self, from: usize, loop_mode: LoopMode) -> [Option<usize>; 2] {
        let count = self.keyframes.len();
        let seam = loop_mode == LoopMode::Loop && count >= 3;
        let before = from
            .checked_sub(1)
            .or_else(|| seam.then(|| count.saturating_sub(2)));
        let after = match from.saturating_add(2) {
            next if next < count => Some(next),
            next => (seam && next == count).then_some(1),
        };
        [before, after]
    }

    pub fn sample(
        &self,
        segment: Segment,
        loop_mode: LoopMode,
        mut evaluate: impl FnMut(&VectorValue) -> Vec3,
    ) -> Vec3 {
        let keys = &self.keyframes;
        let (from, alpha, curved) = match segment {
            Segment::Pre(index) => {
                return keys.get(index).map_or(Vec3::ZERO, |key| evaluate(&key.pre));
            }
            Segment::Post(index) => {
                return keys
                    .get(index)
                    .map_or(Vec3::ZERO, |key| evaluate(&key.post));
            }
            Segment::Linear { from, alpha } => (from, alpha, false),
            Segment::CatmullRom { from, alpha } => (from, alpha, true),
        };
        let (Some(a), Some(b)) = (keys.get(from), keys.get(from + 1)) else {
            return Vec3::ZERO;
        };
        let p1 = evaluate(&a.post);
        let p2 = evaluate(&b.pre);
        if !curved {
            return p1 + (p2 - p1) * alpha;
        }
        let [before, after] = self.neighbours(from, loop_mode);
        let p0 = before
            .and_then(|index| keys.get(index))
            .map_or(p1, |key| evaluate(&key.post));
        let p3 = after
            .and_then(|index| keys.get(index))
            .map_or(p2, |key| evaluate(&key.pre));
        catmull_rom([p0, p1, p2, p3], alpha)
    }

    pub(crate) fn compile(
        json: &Json,
        compiler: &mut FieldCompiler<'_>,
        context: &str,
    ) -> Option<Self> {
        let Json::Object(object) = json else {
            let value = vector(json, compiler, context)?;
            return Some(Self {
                keyframes: vec![Keyframe {
                    time: 0.0,
                    pre: value.clone(),
                    post: value,
                    lerp_mode: LerpMode::Linear,
                }],
            });
        };
        let mut keyframes = Vec::with_capacity(object.len());
        for (key, value) in object.iter() {
            let context = format!("{context}/{key}");
            let Some(time) = key_time(key) else {
                compiler.report(
                    DiagnosticKind::ContentError,
                    &context,
                    "a keyframe time is not a number of seconds",
                );
                continue;
            };
            if let Some(keyframe) = keyframe(time, value, compiler, &context) {
                keyframes.push(keyframe);
            }
        }
        keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        Some(Self { keyframes })
    }

    #[must_use]
    pub fn end(&self) -> f32 {
        self.keyframes.last().map_or(0.0, |key| key.time)
    }
}

pub(crate) fn key_time(key: &str) -> Option<f32> {
    key.trim()
        .parse::<f32>()
        .ok()
        .filter(|time| time.is_finite() && *time >= 0.0)
}

fn catmull_rom([p0, p1, p2, p3]: [Vec3; 4], alpha: f32) -> Vec3 {
    let alpha2 = alpha * alpha;
    let alpha3 = alpha2 * alpha;
    0.5 * (2.0 * p1
        + (p2 - p0) * alpha
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * alpha2
        + (3.0 * p1 - p0 - 3.0 * p2 + p3) * alpha3)
}

fn keyframe(
    time: f32,
    json: &Json,
    compiler: &mut FieldCompiler<'_>,
    context: &str,
) -> Option<Keyframe> {
    let Json::Object(object) = json else {
        let value = vector(json, compiler, context)?;
        return Some(Keyframe {
            time,
            pre: value.clone(),
            post: value,
            lerp_mode: LerpMode::Linear,
        });
    };
    let pre = object
        .get("pre")
        .and_then(|value| vector(value, compiler, &format!("{context}/pre")));
    let post = object
        .get("post")
        .and_then(|value| vector(value, compiler, &format!("{context}/post")));
    let lerp_mode = match object.get("lerp_mode") {
        None => LerpMode::Linear,
        Some(Json::String(mode)) if mode == "linear" => LerpMode::Linear,
        Some(Json::String(mode)) if mode == "catmullrom" => LerpMode::CatmullRom,
        Some(_) => {
            compiler.report(
                DiagnosticKind::ContentError,
                context,
                "`lerp_mode` is not `linear` or `catmullrom`",
            );
            LerpMode::Linear
        }
    };
    let (pre, post) = match (pre, post) {
        (Some(pre), Some(post)) => (pre, post),
        (Some(value), None) | (None, Some(value)) => (value.clone(), value),
        (None, None) => {
            compiler.report(
                DiagnosticKind::ContentError,
                context,
                "a keyframe object has no `pre` and no `post`",
            );
            return None;
        }
    };
    Some(Keyframe {
        time,
        pre,
        post,
        lerp_mode,
    })
}

fn vector(json: &Json, compiler: &mut FieldCompiler<'_>, context: &str) -> Option<VectorValue> {
    let elements = match json {
        Json::Array(elements) => elements.as_slice(),
        single => core::slice::from_ref(single),
    };
    match elements {
        [one] if is_scalar(one) => {
            let expression = compiler.compile(one, context);
            Some(if expression.accesses().reads_this {
                VectorValue::Axes(Box::new([
                    expression.clone(),
                    expression.clone(),
                    expression,
                ]))
            } else {
                VectorValue::Uniform(expression)
            })
        }
        [x, y, z] if is_scalar(x) && is_scalar(y) && is_scalar(z) => {
            Some(VectorValue::Axes(Box::new([
                compiler.compile(x, &format!("{context}/x")),
                compiler.compile(y, &format!("{context}/y")),
                compiler.compile(z, &format!("{context}/z")),
            ])))
        }
        _ => {
            compiler.report(
                DiagnosticKind::ContentError,
                context,
                "a value is not a number, an expression or an array of one or three",
            );
            None
        }
    }
}

fn is_scalar(json: &Json) -> bool {
    matches!(json, Json::Number(_) | Json::String(_) | Json::Bool(_))
}
