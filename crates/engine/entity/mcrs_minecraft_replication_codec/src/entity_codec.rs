use crate::delivery::Delivery;
use crate::delta_base::DeltaBase;
use crate::hold_set::HoldSet;
use crate::mob_trackers::MobTrackers;
use crate::motion::Motion;
use crate::player_input::PlayerInput;
use crate::subject_attributes::SubjectAttributes;
use bytes::{Bytes, BytesMut};
use glam::DVec3;
use mcrs_engine_tile_delta::{
    BlobKind, EntityEvent, Hold, ReplicationCodec, SubjectEvent, SubjectRange, Tier, TileBlob,
    TileDelta, ViewerBytes, ViewerId,
};
use mcrs_minecraft_entity_key::EntityId;
use mcrs_minecraft_entity_type_key::entity_type_keys::EntityType;
use mcrs_minecraft_protocol::game::ClientboundBundleDelimiter;
use mcrs_minecraft_protocol::{Result, VarInt};
use mcrs_minecraft_protocol_clientbound::clientbound::{
    ClientboundAddEntity, ClientboundRemoveEntities, ClientboundSetEntityData,
    ClientboundSwingAnimation,
};
use mcrs_minecraft_protocol_field::SwingAnimationKind;
use mcrs_minecraft_protocol_field::entity::Metadata;
use mcrs_minecraft_protocol_field::{Hand, LpVec3};
use mcrs_minecraft_replication::{
    MobReport, MobSignal, PlayerData, PlayerEntries, PlayerSpawn, ReplicationData, SwingRecipients,
    record, wire_id,
};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Default)]
pub struct EntityCodec {
    subjects: BTreeMap<EntityId, Subject>,
    owners: BTreeMap<ViewerId, EntityId>,
    holds: HoldSet,
    tick: u64,
    delimiter: Option<Bytes>,
    delivery: Delivery,
    mobs: MobTrackers,
    attributed: Vec<EntityId>,
    posed: Vec<EntityId>,
    swings: Vec<PendingSwing>,
    signals: Vec<PendingSignal>,
    hidden: BTreeMap<EntityId, Vec<ViewerId>>,
    hiding: Vec<EntityId>,
}

#[derive(Clone, Copy, Debug)]
struct PendingSignal {
    subject: EntityId,
    signal: MobSignal,
}

#[derive(Clone, Copy, Debug)]
struct PendingSwing {
    subject: EntityId,
    hand: Hand,
    animation: SwingAnimationKind,
    duration: i32,
    recipients: SwingRecipients,
}

#[derive(Debug)]
struct Subject {
    viewer: ViewerId,
    uuid: Uuid,
    motion: Motion,
    attributes: SubjectAttributes,
    entries: PlayerEntries,
    sent_entries: PlayerEntries,
}

impl EntityCodec {
    fn delimiter(&mut self) -> Result<Bytes> {
        if let Some(delimiter) = &self.delimiter {
            return Ok(delimiter.clone());
        }
        Ok(self
            .delimiter
            .insert(record(&ClientboundBundleDelimiter)?)
            .clone())
    }

    fn join(&mut self, subject: EntityId, spawn: &PlayerSpawn) {
        self.owners.insert(spawn.viewer, subject);
        self.delivery.remember(spawn.viewer);
        self.subjects.insert(
            subject,
            Subject {
                viewer: spawn.viewer,
                uuid: spawn.uuid,
                motion: Motion::new(&spawn.pose, self.tick),
                attributes: SubjectAttributes::with_stored(
                    mcrs_minecraft_entity::attribute_bases(EntityType::Player),
                    spawn.attributes.clone(),
                ),
                entries: spawn.entries,
                sent_entries: spawn.entries,
            },
        );
    }

    fn despawn(&mut self, subject: EntityId) {
        let Some(state) = self.subjects.remove(&subject) else {
            return;
        };
        let viewer = state.viewer;
        if self.owners.get(&viewer) == Some(&subject) {
            self.owners.remove(&viewer);
            self.delivery.remember(viewer);
            let mobs = &self.mobs;
            self.holds
                .release_where(viewer, |held| !mobs.contains(held));
        }
        self.holds.remove_subject(subject);
        if self.hidden.get(&subject).is_some_and(Vec::is_empty) {
            self.hidden.remove(&subject);
        }
    }

    fn apply_events(&mut self, delta: &TileDelta<ReplicationData>) -> Result<()> {
        let mut entered = Vec::new();
        for SubjectEvent { subject, event } in &delta.events {
            let subject = *subject;
            match event {
                EntityEvent::Spawn(ReplicationData::Player(PlayerData::Spawn(spawn))) => {
                    self.join(subject, spawn);
                }
                EntityEvent::Spawn(ReplicationData::Mob(MobReport::Spawn(spawn))) => {
                    self.mobs.spawn(subject, spawn, self.tick);
                }
                EntityEvent::Data(ReplicationData::Mob(MobReport::Signal(signal))) => {
                    self.mobs.signal(subject, *signal, &self.holds)?;
                }
                EntityEvent::Move(ReplicationData::Mob(MobReport::Move(state))) => {
                    self.mobs.record(subject, *state);
                }
                EntityEvent::Data(ReplicationData::Mob(MobReport::Stack(stack))) => {
                    self.mobs.record_stack(subject, stack);
                }
                EntityEvent::Data(ReplicationData::Mob(MobReport::Entries(entries))) => {
                    self.mobs.record_entries(subject, entries);
                }
                EntityEvent::Data(ReplicationData::Mob(MobReport::Attribute(attribute))) => {
                    self.mobs.record_attribute(subject, attribute);
                }
                EntityEvent::Enter { .. } | EntityEvent::Despawn if self.mobs.contains(subject) => {
                    if matches!(event, EntityEvent::Despawn) {
                        self.mobs.despawn(subject, &mut self.holds);
                    }
                }
                EntityEvent::Move(ReplicationData::Player(PlayerData::Pose(pose))) => {
                    if let Some(state) = self.subjects.get_mut(&subject) {
                        state.motion.record(self.tick, pose);
                    }
                }
                EntityEvent::Data(ReplicationData::Player(PlayerData::Attribute(attribute))) => {
                    if let Some(state) = self.subjects.get_mut(&subject) {
                        state.attributes.record(attribute);
                        self.attributed.push(subject);
                    }
                }
                EntityEvent::Data(ReplicationData::Player(PlayerData::Entries(entries))) => {
                    if let Some(state) = self.subjects.get_mut(&subject) {
                        state.entries = *entries;
                        self.posed.push(subject);
                    }
                }
                EntityEvent::Data(ReplicationData::Player(PlayerData::Swing {
                    hand,
                    animation,
                    duration,
                    recipients,
                })) => {
                    self.swings.push(PendingSwing {
                        subject,
                        hand: *hand,
                        animation: *animation,
                        duration: *duration,
                        recipients: *recipients,
                    });
                }
                EntityEvent::Data(ReplicationData::Player(PlayerData::Signal(signal))) => {
                    self.signals.push(PendingSignal {
                        subject,
                        signal: *signal,
                    });
                }
                EntityEvent::Data(ReplicationData::Player(PlayerData::Hide)) => {
                    self.hide(subject);
                }
                EntityEvent::Data(ReplicationData::Player(PlayerData::Show)) => {
                    self.show(subject)?;
                }
                EntityEvent::Enter { .. } => entered.push(subject),
                EntityEvent::Despawn => self.despawn(subject),
                _ => {}
            }
        }
        for subject in entered {
            self.refresh(subject);
        }
        Ok(())
    }

    fn send_signals(&mut self) {
        let Self {
            subjects,
            holds,
            delivery,
            signals,
            ..
        } = self;
        for PendingSignal { subject, signal } in signals.drain(..) {
            let Some(owner) = subjects.get(&subject).map(|state| state.viewer) else {
                continue;
            };
            let to_owner = matches!(signal, MobSignal::Hurt { .. });
            let observers = holds.holders(subject);
            if !to_owner && !observers.iter().any(|&viewer| viewer != owner) {
                continue;
            }
            let packet = match signal.encode(subject) {
                Ok(Some(packet)) => packet,
                Ok(None) => continue,
                Err(error) => {
                    tracing::warn!("a player signal did not encode: {error:#}");
                    continue;
                }
            };
            for &viewer in observers {
                if viewer != owner {
                    delivery.owe(viewer, packet.clone());
                }
            }
            if to_owner {
                delivery.owe(owner, packet);
            }
        }
    }

    fn hide(&mut self, subject: EntityId) {
        if self.subjects.contains_key(&subject) && !self.hidden.contains_key(&subject) {
            self.hidden.insert(subject, Vec::new());
            self.hiding.push(subject);
        }
    }

    fn show(&mut self, subject: EntityId) -> Result<()> {
        let Some(watchers) = self.hidden.remove(&subject) else {
            return Ok(());
        };
        if let Some(state) = self.subjects.get_mut(&subject) {
            state.motion.refresh();
        }
        let mut chunks = Vec::new();
        for viewer in watchers {
            self.spawn_chunks(viewer, subject, Tier::NEAREST, &mut chunks)?;
            for chunk in chunks.drain(..) {
                self.delivery.owe(viewer, chunk);
            }
        }
        Ok(())
    }

    fn send_hides(&mut self) {
        let Self {
            hidden,
            hiding,
            holds,
            delivery,
            ..
        } = self;
        for subject in hiding.drain(..) {
            let Some(watchers) = hidden.get_mut(&subject) else {
                continue;
            };
            let removed = holds.remove_subject(subject);
            if removed.is_empty() {
                continue;
            }
            watchers.extend_from_slice(&removed);
            let removal = match record(&ClientboundRemoveEntities {
                entity_ids: vec![wire_id(subject)],
            }) {
                Ok(removal) => removal,
                Err(error) => {
                    tracing::warn!("the removal of a hidden player did not encode: {error:#}");
                    continue;
                }
            };
            for &viewer in &removed {
                delivery.owe(viewer, removal.clone());
            }
        }
    }

    fn send_swings(&mut self) {
        let Self {
            subjects,
            holds,
            delivery,
            swings,
            ..
        } = self;
        for swing in swings.drain(..) {
            let Some(owner) = subjects.get(&swing.subject).map(|state| state.viewer) else {
                continue;
            };
            let observers = holds.holders(swing.subject);
            let include_self = swing.recipients == SwingRecipients::SelfAndObservers;
            if !include_self && !observers.iter().any(|&viewer| viewer != owner) {
                continue;
            }
            let packet = match record(&ClientboundSwingAnimation {
                entity_id: wire_id(swing.subject),
                hand: swing.hand,
                animation: swing.animation,
                duration: VarInt(swing.duration),
            }) {
                Ok(packet) => packet,
                Err(error) => {
                    tracing::warn!("a player swing did not encode: {error:#}");
                    continue;
                }
            };
            for &viewer in observers {
                if viewer != owner {
                    delivery.owe(viewer, packet.clone());
                }
            }
            if include_self {
                delivery.owe(owner, packet);
            }
        }
    }

    fn write_blob(
        &mut self,
        subjects: &[EntityId],
        mut write: impl FnMut(&mut Motion, VarInt, &mut BytesMut) -> Result<()>,
    ) -> Result<TileBlob> {
        let mut bytes = BytesMut::new();
        let mut ranges = Vec::new();
        for &subject in subjects {
            if self.hidden.contains_key(&subject) {
                continue;
            }
            let Some(state) = self.subjects.get_mut(&subject) else {
                continue;
            };
            let start = bytes.len();
            write(&mut state.motion, wire_id(subject), &mut bytes)?;
            if bytes.len() > start {
                ranges.push(SubjectRange {
                    subject,
                    range: start..bytes.len(),
                });
            }
        }
        Ok(TileBlob {
            bytes: bytes.freeze(),
            ranges,
        })
    }

    fn is_hidden_from(&self, viewer: ViewerId, subject: EntityId) -> bool {
        self.hidden.contains_key(&subject) && !self.holds.contains(viewer, subject)
    }

    fn release_all(&mut self, viewer: ViewerId, subjects: &[EntityId]) -> Option<Bytes> {
        let entity_ids: Vec<VarInt> = subjects
            .iter()
            .filter(|&&subject| !self.is_hidden_from(viewer, subject))
            .map(|&subject| wire_id(subject))
            .collect();
        for &subject in subjects {
            let hidden = self.is_hidden_from(viewer, subject);
            self.holds.remove(viewer, subject);
            if hidden {
                if let Some(watchers) = self.hidden.get_mut(&subject) {
                    watchers.retain(|&watcher| watcher != viewer);
                    if watchers.is_empty() && !self.subjects.contains_key(&subject) {
                        self.hidden.remove(&subject);
                    }
                }
                continue;
            }
            self.mobs.lose(viewer, subject);
        }
        if entity_ids.is_empty() {
            return None;
        }
        match record(&ClientboundRemoveEntities { entity_ids }) {
            Ok(removal) => Some(removal),
            Err(error) => {
                tracing::warn!("a removal did not encode: {error:#}");
                None
            }
        }
    }

    fn spawn_chunks(
        &mut self,
        viewer: ViewerId,
        subject: EntityId,
        tier: Tier,
        chunks: &mut Vec<Bytes>,
    ) -> Result<()> {
        let delimiter = self.delimiter()?;
        let Some(state) = self.subjects.get_mut(&subject) else {
            return Ok(());
        };
        let uuid = state.uuid;
        let Some(add_player) = state
            .motion
            .spawn(tier, |base| add_player(wire_id(subject), uuid, base))?
        else {
            return Ok(());
        };
        chunks.push(delimiter.clone());
        chunks.push(add_player);
        let entries = state.entries.changed_from(&PlayerEntries::default());
        if !entries.is_empty() {
            chunks.push(record(&ClientboundSetEntityData {
                entity_id: wire_id(subject),
                metadata: Metadata(entries),
            })?);
        }
        let mut attributes = BytesMut::new();
        state
            .attributes
            .write_spawn(wire_id(subject), &mut attributes)?;
        if !attributes.is_empty() {
            chunks.push(attributes.freeze());
        }
        chunks.push(delimiter);
        self.holds.insert(viewer, subject);
        Ok(())
    }

    fn send_attributes(&mut self) {
        let Self {
            attributed,
            subjects,
            holds,
            delivery,
            ..
        } = self;
        for subject in attributed.drain(..) {
            let Some(state) = subjects.get_mut(&subject) else {
                continue;
            };
            let mut bytes = BytesMut::new();
            if let Err(error) = state.attributes.write_unsent(wire_id(subject), &mut bytes) {
                tracing::warn!("the attributes of a player did not encode: {error:#}");
                continue;
            }
            state.attributes.mark_sent();
            if bytes.is_empty() {
                continue;
            }
            let packet = bytes.freeze();
            for &viewer in holds.holders(subject) {
                delivery.owe(viewer, packet.clone());
            }
        }
    }

    fn send_entries(&mut self) {
        let Self {
            posed,
            subjects,
            holds,
            delivery,
            ..
        } = self;
        for subject in posed.drain(..) {
            let Some(state) = subjects.get_mut(&subject) else {
                continue;
            };
            let changed = state.entries.changed_from(&state.sent_entries);
            state.sent_entries = state.entries;
            if changed.is_empty() {
                continue;
            }
            let packet = match record(&ClientboundSetEntityData {
                entity_id: wire_id(subject),
                metadata: Metadata(changed),
            }) {
                Ok(packet) => packet,
                Err(error) => {
                    tracing::warn!("the pose entries of a player did not encode: {error:#}");
                    continue;
                }
            };
            for &viewer in holds.holders(subject) {
                delivery.owe(viewer, packet.clone());
            }
        }
    }
}

impl ReplicationCodec for EntityCodec {
    type Data = ReplicationData;
    type Input = PlayerInput;

    fn apply(&mut self, tick: u64, delta: &TileDelta<ReplicationData>) {
        self.tick = tick;
        if let Err(error) = self.apply_events(delta) {
            tracing::warn!("the events of a tile did not encode: {error:#}");
        }
    }

    fn blob(&mut self, tick: u64, tier: Tier, subjects: &[EntityId], kind: BlobKind) -> TileBlob {
        match kind {
            BlobKind::Keyframe => self
                .write_blob(subjects, |motion, id, bytes| match motion.base(tier) {
                    Some(base) => base.keyframe(id, bytes),
                    None => Ok(()),
                })
                .unwrap_or_else(|error| {
                    tracing::warn!("a keyframe of a tile did not encode: {error:#}");
                    TileBlob::default()
                }),
            BlobKind::Delta => {
                self.tick = tick;
                self.write_blob(subjects, |motion, id, bytes| {
                    motion.encode(id, tier, tick, bytes)
                })
                .unwrap_or_else(|error| {
                    tracing::warn!("the moves of a tile did not encode: {error:#}");
                    TileBlob::default()
                })
            }
        }
    }

    fn refresh(&mut self, subject: EntityId) {
        if let Some(state) = self.subjects.get_mut(&subject) {
            state.motion.refresh();
        }
    }

    fn hold(&mut self, viewer: ViewerId, change: Hold<'_>, chunks: &mut Vec<Bytes>) {
        match change {
            Hold::Gain { subject, .. } if self.mobs.contains(subject) => {
                let gained = self.delimiter().and_then(|delimiter| {
                    self.mobs.gain(
                        viewer,
                        subject,
                        self.tick,
                        &delimiter,
                        &mut self.holds,
                        chunks,
                    )
                });
                if let Err(error) = gained {
                    tracing::warn!("the spawn bundle of a mob did not encode: {error:#}");
                }
            }
            Hold::Gain { subject, .. } if self.hidden.contains_key(&subject) => {
                if let Some(watchers) = self.hidden.get_mut(&subject) {
                    watchers.push(viewer);
                }
            }
            Hold::Gain { subject, tier } => {
                if let Err(error) = self.spawn_chunks(viewer, subject, tier, chunks) {
                    tracing::warn!("a spawn bundle did not encode: {error:#}");
                }
            }
            Hold::Lose { subjects } => {
                self.mobs.farewell(viewer, subjects, chunks);
                chunks.extend(self.release_all(viewer, subjects));
            }
            Hold::Forget => {
                self.delivery.drop_owed(viewer);
                self.mobs.forget(viewer, &mut self.holds);
                let subjects = &self.subjects;
                self.hidden.retain(|subject, watchers| {
                    watchers.retain(|&watcher| watcher != viewer);
                    !watchers.is_empty() || subjects.contains_key(subject)
                });
                if self.owners.contains_key(&viewer) {
                    self.delivery.forget(viewer);
                }
            }
        }
    }

    fn tracking_range(&self, subject: EntityId) -> Option<u32> {
        self.mobs.tracking_range(subject)
    }

    fn position(&self, subject: EntityId) -> Option<[f64; 3]> {
        if let Some(position) = self.mobs.position(subject) {
            return Some(position);
        }
        let pose = self.subjects.get(&subject)?.motion.latest()?;
        Some(pose.position.to_array())
    }

    fn finish_tick(&mut self, tick: u64, out: &mut Vec<ViewerBytes>) {
        self.tick = tick;
        self.send_signals();
        self.send_attributes();
        self.send_entries();
        self.send_swings();
        self.send_hides();
        self.mobs.finish_tick(tick, &self.holds, &mut self.delivery);
        self.delivery.drain(out);
    }

    fn receive(&mut self, input: PlayerInput) {
        match input {
            PlayerInput::Backlog { viewer, backlog } => self.mobs.set_backlog(viewer, backlog),
        }
    }
}

fn add_player(id: VarInt, uuid: Uuid, base: &DeltaBase) -> Result<Bytes> {
    record(&ClientboundAddEntity {
        id,
        uuid,
        kind: EntityType::Player,
        pos: base.position,
        movement: LpVec3(DVec3::ZERO),
        pitch: base.pitch,
        yaw: base.yaw,
        head_yaw: base.yaw,
        data: VarInt(0),
    })
}

#[cfg(test)]
mod tests {
    use mcrs_minecraft_core::Look;
    use mcrs_minecraft_entity::EntityTypeData;
    use mcrs_minecraft_entity_key::TileKey;
    use mcrs_minecraft_item_stack_wire::WireStack;
    use mcrs_minecraft_protocol_clientbound::clientbound::{
        ClientboundSetEntityData, ClientboundTakeItemEntity,
    };
    use mcrs_minecraft_protocol_field::ByteAngle;
    use mcrs_minecraft_protocol_field::entity::MobLooks;
    use mcrs_minecraft_protocol_field::entity::{MetaDataValue, Metadata, MetadataEntry};
    use mcrs_minecraft_wire::Decode;

    use super::*;
    use mcrs_minecraft_replication::{MobSignal, MobSpawn, MobState, SpawnLook};

    const ITEM: EntityId = EntityId(7);
    const PLAYER: EntityId = EntityId(3);
    const VIEWER: ViewerId = ViewerId(1);

    fn stack(count: u8) -> WireStack {
        WireStack::decode(&mut &[count, 1, 0, 0][..]).unwrap()
    }

    fn apply(codec: &mut EntityCodec, tick: u64, events: Vec<EntityEvent<ReplicationData>>) {
        let delta = TileDelta {
            tile: TileKey::new(0, 0, 0),
            events: events
                .into_iter()
                .map(|event| SubjectEvent {
                    subject: ITEM,
                    event,
                })
                .collect(),
        };
        codec.apply(tick, &delta);
    }

    #[test]
    fn ien_net_001_004_item_spawns_with_stack_and_pickup_precedes_removal() {
        let mut codec = EntityCodec::default();
        let state = MobState {
            position: DVec3::new(0.5, -60.0, 0.5),
            on_ground: true,
            ..MobState::default()
        };
        apply(
            &mut codec,
            0,
            vec![EntityEvent::Spawn(
                MobReport::Spawn(MobSpawn {
                    kind: &EntityTypeData::ITEM,
                    uuid: Uuid::nil(),
                    state,
                    look: SpawnLook::Item(stack(3)),
                })
                .into(),
            )],
        );

        let mut spawn = Vec::new();
        codec.hold(
            VIEWER,
            Hold::Gain {
                subject: ITEM,
                tier: Tier::NEAREST,
            },
            &mut spawn,
        );
        let id = wire_id(ITEM);
        let add = record(&ClientboundAddEntity {
            id,
            uuid: Uuid::nil(),
            kind: EntityType::Item,
            pos: state.position,
            movement: LpVec3(DVec3::ZERO),
            pitch: ByteAngle::default(),
            yaw: ByteAngle::default(),
            head_yaw: ByteAngle::default(),
            data: VarInt(0),
        })
        .unwrap();
        let data = record(&ClientboundSetEntityData {
            entity_id: id,
            metadata: Metadata(vec![MetadataEntry {
                index: 8,
                value: MetaDataValue::Slot(stack(3)),
            }]),
        })
        .unwrap();
        assert_eq!(
            spawn[1..3],
            [add, data],
            "the bundle holds add_entity of the type item, then the entity data of the stack"
        );
        assert_eq!(codec.tracking_range(ITEM), Some(6 * 16), "IEN-NET-002");

        apply(
            &mut codec,
            1,
            vec![
                EntityEvent::Data(
                    MobReport::Signal(MobSignal::Taken {
                        collector: PLAYER,
                        amount: 3,
                    })
                    .into(),
                ),
                EntityEvent::Despawn,
            ],
        );
        let mut removal = Vec::new();
        codec.hold(VIEWER, Hold::Lose { subjects: &[ITEM] }, &mut removal);
        let take = record(&ClientboundTakeItemEntity {
            item_id: id,
            player_id: wire_id(PLAYER),
            amount: VarInt(3),
        })
        .unwrap();
        let remove = record(&ClientboundRemoveEntities {
            entity_ids: vec![id],
        })
        .unwrap();
        assert_eq!(removal, [take, remove], "take_item_entity goes first");
    }

    const OBSERVER_A: ViewerId = ViewerId(10);
    const OBSERVER_B: ViewerId = ViewerId(11);
    const LATE_VIEWER: ViewerId = ViewerId(12);
    const SUBJECT_VIEWER: ViewerId = ViewerId(13);

    fn setup_swing_codec() -> EntityCodec {
        use mcrs_minecraft_replication::Pose;

        let mut codec = EntityCodec::default();
        let spawn = PlayerSpawn {
            viewer: SUBJECT_VIEWER,
            uuid: Uuid::from_u128(99),
            pose: Pose {
                position: DVec3::new(0.5, 64.0, 0.5),
                look: Look::default(),
            },
            attributes: Vec::new(),
            entries: PlayerEntries::default(),
        };
        codec.apply(
            0,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![SubjectEvent {
                    subject: PLAYER,
                    event: EntityEvent::Spawn(PlayerData::Spawn(spawn).into()),
                }],
            },
        );
        let mut out = Vec::new();
        for viewer in [OBSERVER_A, OBSERVER_B, SUBJECT_VIEWER] {
            codec.hold(
                viewer,
                Hold::Gain {
                    subject: PLAYER,
                    tier: Tier::NEAREST,
                },
                &mut out,
            );
        }
        let mut drained = Vec::new();
        codec.finish_tick(0, &mut drained);
        codec
    }

    fn finish_by_viewer(codec: &mut EntityCodec, tick: u64) -> BTreeMap<ViewerId, Vec<Bytes>> {
        let mut finished = Vec::new();
        codec.finish_tick(tick, &mut finished);
        let mut by_viewer: BTreeMap<ViewerId, Vec<Bytes>> = BTreeMap::new();
        for ViewerBytes { viewer, chunks } in finished {
            by_viewer.entry(viewer).or_default().extend(chunks);
        }
        by_viewer
    }

    fn swing_event(
        hand: Hand,
        animation: SwingAnimationKind,
        duration: i32,
        recipients: SwingRecipients,
    ) -> SubjectEvent<ReplicationData> {
        SubjectEvent {
            subject: PLAYER,
            event: EntityEvent::Data(
                PlayerData::Swing {
                    hand,
                    animation,
                    duration,
                    recipients,
                }
                .into(),
            ),
        }
    }

    #[test]
    fn player_swings_share_one_encoded_buffer_across_observers_only_and_never_replay() {
        let mut codec = setup_swing_codec();
        codec.apply(
            1,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![swing_event(
                    Hand::Off,
                    SwingAnimationKind::Stab,
                    9,
                    SwingRecipients::Observers,
                )],
            },
        );
        let packets_by_viewer = finish_by_viewer(&mut codec, 1);
        let expected = record(&ClientboundSwingAnimation {
            entity_id: wire_id(PLAYER),
            hand: Hand::Off,
            animation: SwingAnimationKind::Stab,
            duration: VarInt(9),
        })
        .unwrap();

        let observer_a = packets_by_viewer.get(&OBSERVER_A).expect("observer A");
        let observer_b = packets_by_viewer.get(&OBSERVER_B).expect("observer B");
        assert_eq!(observer_a.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(observer_b.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(
            observer_a[0].as_ptr(),
            observer_b[0].as_ptr(),
            "SWG-PKT-001: observers share one encoded Bytes buffer"
        );
        assert!(
            !packets_by_viewer.contains_key(&SUBJECT_VIEWER),
            "SWG-DST-001: observer-only swing excludes actor"
        );

        let mut late_spawn = Vec::new();
        codec.hold(
            LATE_VIEWER,
            Hold::Gain {
                subject: PLAYER,
                tier: Tier::NEAREST,
            },
            &mut late_spawn,
        );
        assert!(
            !late_spawn.contains(&expected),
            "SWG-DST-002: transient swing never enters spawn backlog"
        );
    }

    #[test]
    fn self_included_player_swing_reaches_owner_once_and_works_without_observers() {
        let mut codec = setup_swing_codec();
        codec.apply(
            1,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![swing_event(
                    Hand::Main,
                    SwingAnimationKind::Whack,
                    6,
                    SwingRecipients::SelfAndObservers,
                )],
            },
        );
        let by_viewer = finish_by_viewer(&mut codec, 1);
        let expected = record(&ClientboundSwingAnimation {
            entity_id: wire_id(PLAYER),
            hand: Hand::Main,
            animation: SwingAnimationKind::Whack,
            duration: VarInt(6),
        })
        .unwrap();
        let owner = by_viewer.get(&SUBJECT_VIEWER).expect("owner");
        let observer_a = by_viewer.get(&OBSERVER_A).expect("observer A");
        let observer_b = by_viewer.get(&OBSERVER_B).expect("observer B");
        assert_eq!(owner.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(observer_a.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(observer_b.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(
            owner[0].as_ptr(),
            observer_a[0].as_ptr(),
            "owner and observers share one encoded Bytes buffer"
        );

        let mut lost = Vec::new();
        for viewer in [OBSERVER_A, OBSERVER_B, SUBJECT_VIEWER] {
            codec.hold(
                viewer,
                Hold::Lose {
                    subjects: &[PLAYER],
                },
                &mut lost,
            );
        }
        codec.apply(
            2,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![swing_event(
                    Hand::Off,
                    SwingAnimationKind::Stab,
                    12,
                    SwingRecipients::SelfAndObservers,
                )],
            },
        );
        let solo = finish_by_viewer(&mut codec, 2);
        let solo_expected = record(&ClientboundSwingAnimation {
            entity_id: wire_id(PLAYER),
            hand: Hand::Off,
            animation: SwingAnimationKind::Stab,
            duration: VarInt(12),
        })
        .unwrap();
        assert_eq!(
            solo.get(&SUBJECT_VIEWER).map(Vec::as_slice),
            Some(std::slice::from_ref(&solo_expected)),
            "solo self-included swing still reaches its owner"
        );
        assert!(
            !solo.contains_key(&OBSERVER_A) && !solo.contains_key(&OBSERVER_B),
            "non-holding observers receive nothing"
        );
    }

    fn setup_pig_codec(pig: EntityId) -> EntityCodec {
        let mut codec = EntityCodec::default();
        let state = MobState {
            position: DVec3::new(1.5, 64.0, 1.5),
            on_ground: true,
            ..MobState::default()
        };
        codec.apply(
            0,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![SubjectEvent {
                    subject: pig,
                    event: EntityEvent::Spawn(
                        MobReport::Spawn(MobSpawn {
                            kind: &EntityTypeData::PIG,
                            uuid: Uuid::from_u128(44),
                            state,
                            look: SpawnLook::Mob(MobLooks::default()),
                        })
                        .into(),
                    ),
                }],
            },
        );
        let mut out = Vec::new();
        for viewer in [OBSERVER_A, OBSERVER_B] {
            codec.hold(
                viewer,
                Hold::Gain {
                    subject: pig,
                    tier: Tier::NEAREST,
                },
                &mut out,
            );
        }
        let _ = finish_by_viewer(&mut codec, 0);
        codec
    }

    #[test]
    fn mob_swings_share_one_buffer_never_replay_and_skip_lost_or_despawned() {
        let pig = EntityId(44);
        let mut codec = setup_pig_codec(pig);
        let mob_swing = |hand, animation, duration| SubjectEvent {
            subject: pig,
            event: EntityEvent::Data(
                MobReport::Signal(MobSignal::Swing {
                    hand,
                    animation,
                    duration,
                })
                .into(),
            ),
        };
        codec.apply(
            1,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![mob_swing(Hand::Off, SwingAnimationKind::Stab, 15)],
            },
        );
        let by_viewer = finish_by_viewer(&mut codec, 1);
        let expected = record(&ClientboundSwingAnimation {
            entity_id: wire_id(pig),
            hand: Hand::Off,
            animation: SwingAnimationKind::Stab,
            duration: VarInt(15),
        })
        .unwrap();
        let observer_a = by_viewer.get(&OBSERVER_A).expect("observer A");
        let observer_b = by_viewer.get(&OBSERVER_B).expect("observer B");
        assert_eq!(observer_a.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(observer_b.as_slice(), std::slice::from_ref(&expected));
        assert_eq!(
            observer_a[0].as_ptr(),
            observer_b[0].as_ptr(),
            "mob observers share one encoded Bytes buffer"
        );

        let mut late = Vec::new();
        codec.hold(
            LATE_VIEWER,
            Hold::Gain {
                subject: pig,
                tier: Tier::NEAREST,
            },
            &mut late,
        );
        assert!(
            !late.contains(&expected),
            "SWG-DST-002: mob swing never replays on late join"
        );

        codec.apply(
            2,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![
                    mob_swing(Hand::Main, SwingAnimationKind::Whack, 6),
                    SubjectEvent {
                        subject: pig,
                        event: EntityEvent::Despawn,
                    },
                ],
            },
        );
        let mut farewell = Vec::new();
        codec.hold(OBSERVER_A, Hold::Lose { subjects: &[pig] }, &mut farewell);
        let whack = record(&ClientboundSwingAnimation {
            entity_id: wire_id(pig),
            hand: Hand::Main,
            animation: SwingAnimationKind::Whack,
            duration: VarInt(6),
        })
        .unwrap();
        assert!(
            !farewell.contains(&whack),
            "despawned mob must not emit SwingAnimation as a farewell"
        );
        let after = finish_by_viewer(&mut codec, 2);
        assert!(
            after
                .values()
                .all(|chunks| chunks.iter().all(|chunk| chunk != &whack)),
            "same-tick despawn suppresses mob SwingAnimation"
        );
    }

    #[test]
    fn player_swings_skip_lost_observers_and_same_tick_despawn() {
        let mut codec = setup_swing_codec();
        let expected = record(&ClientboundSwingAnimation {
            entity_id: wire_id(PLAYER),
            hand: Hand::Off,
            animation: SwingAnimationKind::Stab,
            duration: VarInt(9),
        })
        .unwrap();

        codec.apply(
            1,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![swing_event(
                    Hand::Off,
                    SwingAnimationKind::Stab,
                    9,
                    SwingRecipients::Observers,
                )],
            },
        );
        let mut lost = Vec::new();
        codec.hold(
            OBSERVER_A,
            Hold::Lose {
                subjects: &[PLAYER],
            },
            &mut lost,
        );
        let by_viewer = finish_by_viewer(&mut codec, 1);
        assert!(
            !by_viewer.contains_key(&OBSERVER_A),
            "same-tick Hold::Lose must not receive SwingAnimation after RemoveEntities"
        );
        assert_eq!(
            by_viewer.get(&OBSERVER_B).map(Vec::as_slice),
            Some(std::slice::from_ref(&expected)),
            "remaining observer still receives the swing"
        );

        codec.apply(
            2,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![
                    swing_event(
                        Hand::Main,
                        SwingAnimationKind::Whack,
                        6,
                        SwingRecipients::SelfAndObservers,
                    ),
                    SubjectEvent {
                        subject: PLAYER,
                        event: EntityEvent::Despawn,
                    },
                ],
            },
        );
        let whack = record(&ClientboundSwingAnimation {
            entity_id: wire_id(PLAYER),
            hand: Hand::Main,
            animation: SwingAnimationKind::Whack,
            duration: VarInt(6),
        })
        .unwrap();
        let after_despawn = finish_by_viewer(&mut codec, 2);
        assert!(
            after_despawn
                .values()
                .all(|chunks| chunks.iter().all(|chunk| chunk != &whack)),
            "same-tick Despawn must not emit a queued SwingAnimation"
        );
    }

    #[test]
    fn a_viewer_lost_in_the_tick_of_a_hide_gets_the_removal_once() {
        let mut codec = setup_swing_codec();
        codec.apply(
            1,
            &TileDelta {
                tile: TileKey::new(0, 0, 0),
                events: vec![SubjectEvent {
                    subject: PLAYER,
                    event: EntityEvent::Data(PlayerData::Hide.into()),
                }],
            },
        );
        let mut lost = Vec::new();
        codec.hold(
            OBSERVER_A,
            Hold::Lose {
                subjects: &[PLAYER],
            },
            &mut lost,
        );
        let removal = record(&ClientboundRemoveEntities {
            entity_ids: vec![wire_id(PLAYER)],
        })
        .unwrap();
        let finished = finish_by_viewer(&mut codec, 1);
        assert_eq!(
            (lost, finished.get(&OBSERVER_A)),
            (vec![removal.clone()], None),
            "a viewer that held the player when it lost it gets one removal"
        );
        assert_eq!(
            finished.get(&OBSERVER_B).map(Vec::as_slice),
            Some(std::slice::from_ref(&removal)),
            "a viewer that still holds the player gets the removal of the hide"
        );
    }

    #[test]
    fn a_viewer_gained_in_the_tick_of_a_hide_sees_the_player_when_it_shows() {
        let mut codec = setup_swing_codec();
        let player_event = |data: PlayerData| TileDelta {
            tile: TileKey::new(0, 0, 0),
            events: vec![SubjectEvent {
                subject: PLAYER,
                event: EntityEvent::Data(data.into()),
            }],
        };
        codec.apply(1, &player_event(PlayerData::Hide));
        let mut gained = Vec::new();
        codec.hold(
            LATE_VIEWER,
            Hold::Gain {
                subject: PLAYER,
                tier: Tier::NEAREST,
            },
            &mut gained,
        );
        let hidden = finish_by_viewer(&mut codec, 1);
        assert!(
            gained.is_empty() && !hidden.contains_key(&LATE_VIEWER),
            "a viewer gained while the player is hidden gets neither a spawn nor a removal"
        );

        codec.apply(2, &player_event(PlayerData::Show));
        let shown = finish_by_viewer(&mut codec, 2);
        let spawn_of = |viewer| shown.get(&viewer).filter(|chunks| !chunks.is_empty());
        assert!(
            spawn_of(OBSERVER_A).is_some(),
            "a viewer that held the player before the hide gets the spawn"
        );
        assert_eq!(
            spawn_of(LATE_VIEWER),
            spawn_of(OBSERVER_A),
            "a viewer gained in the tick of the hide gets the same spawn"
        );
    }
}
