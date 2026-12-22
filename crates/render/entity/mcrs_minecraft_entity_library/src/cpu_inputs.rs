use glam::Vec3;
use mcrs_minecraft_entity_animation::{ChannelKind, ChannelSampling, EntityAnimation, Pose, Rig};
use mcrs_molang_vm::ScalarVm;

use crate::pose_program::{ClipTime, EntryInputs, InputLayout, SAMPLE_LIMIT};
use crate::records::StateRecord;

#[derive(Clone, Copy, Debug)]
pub struct InputFrame<'a> {
    pub layout: &'a InputLayout,
    pub rig: &'a Rig,
    pub state: &'a StateRecord,
    pub clock: f32,
}

pub fn input_record(
    frame: InputFrame<'_>,
    animation: &mut EntityAnimation,
    vm: &mut ScalarVm,
    pose: &mut Pose,
    record: &mut Vec<f32>,
) {
    let InputFrame {
        layout,
        rig,
        state,
        clock,
    } = frame;
    record.clear();
    record.resize(layout.values as usize, 0.0);
    let mut samples_state = false;
    for (index, (entry, inputs)) in rig.animate.iter().zip(&layout.entries).enumerate() {
        let (Some(clip), Some(instance)) = (rig.clips.get(entry.clip), animation.instance(index))
        else {
            continue;
        };
        let adds = |weight: f32| weight.is_finite() && weight != 0.0;
        if !adds(instance.weight) || instance.sample_time(clip).is_none() {
            continue;
        }
        samples_state |= layout.channels.iter().any(|channel| channel.entry == index);
        let weight = animation.summed_weight(rig, index);
        if !adds(weight) {
            continue;
        }
        if let Some(value) = inputs.weight.and_then(|at| record.get_mut(at)) {
            *value = weight;
        }
        let time = match inputs.time {
            ClipTime::Start(at) => Some((at, clock - instance.time * 20.0)),
            ClipTime::Value(at) => Some((at, instance.time)),
            ClipTime::Clock | ClipTime::Expression | ClipTime::Unread => None,
        };
        if let Some((at, time)) = time
            && let Some(value) = record.get_mut(at)
        {
            *value = time;
        }
    }
    for input in &layout.blends {
        let Some(running) = animation.controller_state(rig, input.controller) else {
            continue;
        };
        for (at, value) in [
            (input.state, (running.state + 1) as f32),
            (
                input.outgoing,
                running.outgoing.map_or(0.0, |state| (state + 1) as f32),
            ),
            (input.incoming, running.incoming),
        ] {
            if let Some(held) = record.get_mut(at) {
                *held = value;
            }
        }
    }
    for input in &layout.queries {
        if let Some(value) = record.get_mut(input.value) {
            *value = animation
                .query_number(input.slot)
                .filter(|number| number.is_finite())
                .unwrap_or(0.0);
        }
    }
    for input in &layout.variables {
        if let Some(value) = record.get_mut(input.value) {
            *value = animation
                .variable_number(input.slot)
                .filter(|number| number.is_finite())
                .unwrap_or(0.0);
        }
    }
    if samples_state {
        let rest = |bone: usize| {
            state
                .drawn_models()
                .filter_map(|model| layout.rest.iter().find(|rest| rest.model == model))
                .find_map(|rest| rest.rotations.get(bone).copied()?)
                .unwrap_or(Vec3::ZERO)
        };
        let sampling = ChannelSampling {
            rest,
            samples: |entry, bone, kind| {
                layout
                    .entries
                    .get(entry)
                    .is_some_and(|inputs: &EntryInputs| inputs.samples(bone, kind))
            },
        };
        animation.sample_channels(rig, vm, sampling, pose, |entry, bone, kind, sample| {
            let axes = layout.state_axes(entry, bone, kind);
            for (slot, raw) in axes.into_iter().zip(sample.to_array()) {
                if let Some(value) = slot.and_then(|at| record.get_mut(at)) {
                    *value = state_value(kind, raw);
                }
            }
        });
    }
}

fn state_value(kind: ChannelKind, raw: f32) -> f32 {
    if raw.is_finite() {
        raw.clamp(-SAMPLE_LIMIT, SAMPLE_LIMIT)
    } else if kind == ChannelKind::Scale {
        1.0
    } else {
        0.0
    }
}
