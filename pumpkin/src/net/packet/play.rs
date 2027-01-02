use std::num::NonZeroU8;
use std::sync::Arc;

use crate::block;
use crate::block::registry::BlockActionResult;
use crate::entity::mob;
use crate::net::PlayerConfig;
use crate::plugin::player::player_chat::PlayerChatEvent;
use crate::plugin::player::player_move::PlayerMoveEvent;
use crate::world::BlockFlags;
use crate::{
    command::CommandSender,
    entity::player::{ChatMode, Hand, Player},
    error::PumpkinError,
    server::Server,
    world::chunker,
};
use pumpkin_config::advanced_config;
use pumpkin_data::block::{Block, HorizontalFacing};
use pumpkin_data::entity::{EntityType, entity_from_egg};
use pumpkin_data::item::Item;
use pumpkin_data::sound::Sound;
use pumpkin_data::sound::SoundCategory;
use pumpkin_inventory::InventoryError;
use pumpkin_inventory::player::{PlayerInventory, SLOT_OFFHAND};
use pumpkin_macros::{block_entity, send_cancellable};
use pumpkin_protocol::client::play::{
    CBlockUpdate, COpenSignEditor, CPlayerPosition, CSetContainerSlot, CSetHeldItem, EquipmentSlot,
};
use pumpkin_protocol::codec::slot::Slot;
use pumpkin_protocol::codec::var_int::VarInt;
use pumpkin_protocol::server::play::{SChunkBatch, SUpdateSign};
use pumpkin_protocol::{
    client::play::{
        Animation, CCommandSuggestions, CEntityAnimation, CHeadRot, CPingResponse,
        CUpdateEntityPos, CUpdateEntityPosRot, CUpdateEntityRot,
    },
    server::play::{
        Action, ActionType, SChatCommand, SChatMessage, SClientCommand, SClientInformationPlay,
        SCommandSuggestion, SConfirmTeleport, SInteract, SKeepAlive, SPickItemFromBlock,
        SPickItemFromEntity, SPlayPingRequest, SPlayerAbilities, SPlayerAction, SPlayerCommand,
        SPlayerPosition, SPlayerPositionRotation, SPlayerRotation, SSetCreativeSlot, SSetHeldItem,
        SSetPlayerGround, SSwingArm, SUseItem, SUseItemOn, Status,
    },
};
use pumpkin_util::math::boundingbox::BoundingBox;
use pumpkin_util::math::position::BlockPos;
use pumpkin_util::text::color::NamedColor;
use pumpkin_util::{
    GameMode,
    math::{vector3::Vector3, wrap_degrees},
    text::TextComponent,
};

use pumpkin_world::block::registry::collision_shapes;
use pumpkin_world::block::{BlockDirection, registry::get_block_by_item};
use pumpkin_world::item::ItemStack;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum BlockPlacingError {
    BlockOutOfReach,
    InvalidBlockFace,
    BlockOutOfWorld,
    InvalidGamemode,
    NoBaseBlock,
}

impl std::fmt::Display for BlockPlacingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl PumpkinError for BlockPlacingError {
    fn is_kick(&self) -> bool {
        match self {
            Self::BlockOutOfReach | Self::BlockOutOfWorld | Self::InvalidGamemode => false,
            Self::InvalidBlockFace | Self::NoBaseBlock => true,
        }
    }

    fn severity(&self) -> log::Level {
        match self {
            Self::BlockOutOfWorld | Self::InvalidGamemode | Self::NoBaseBlock => log::Level::Trace,
            Self::BlockOutOfReach | Self::InvalidBlockFace => log::Level::Warn,
        }
    }

    fn client_kick_reason(&self) -> Option<String> {
        match self {
            Self::BlockOutOfReach | Self::BlockOutOfWorld | Self::InvalidGamemode => None,
            Self::InvalidBlockFace => Some("Invalid block face".into()),
            Self::NoBaseBlock => Some("No base block".into()),
        }
    }
}

/// Handles all Play packets sent by a real player.
/// NEVER TRUST THE CLIENT. HANDLE EVERY ERROR; UNWRAP/EXPECT ARE FORBIDDEN.
impl Player {
    pub async fn handle_confirm_teleport(&self, confirm_teleport: SConfirmTeleport) {
        let mut awaiting_teleport = self.awaiting_teleport.lock().await;
        if let Some((id, position)) = awaiting_teleport.as_ref() {
            if id == &confirm_teleport.teleport_id {
                // We should set the position now to what we requested in the teleport packet.
                // This may fix issues when the client sends the position while being teleported.
                self.living_entity.set_pos(*position);
                self.movement_base.store(None);

                *awaiting_teleport = None;
            } else {
                self.kick(TextComponent::text("Wrong teleport id")).await;
            }
        } else {
            self.kick(TextComponent::text(
                "Send Teleport confirm, but we did not teleport",
            ))
            .await;
        }
    }

    fn clamp_horizontal(pos: f64) -> f64 {
        pos.clamp(-3.0E7, 3.0E7)
    }

    fn clamp_vertical(pos: f64) -> f64 {
        pos.clamp(-2.0E7, 2.0E7)
    }

    pub fn handle_player_loaded(self: &Arc<Self>) {
        self.set_client_loaded(true);
    }

    // Use the difference of quantized endpoints. Truncating each step separately
    // accumulates drift, and casting a large delta to i16 clips it to eight blocks.
    async fn send_movement(
        &self,
        from: Vector3<f64>,
        to: Vector3<f64>,
        rotate: bool,
        ground: bool,
    ) {
        fn delta(start: f64, end: f64) -> Option<i16> {
            let a = (start * 4096.).round() as i64;
            let b = (end * 4096.).round() as i64;
            i16::try_from(b.checked_sub(a)?).ok()
        }
        let e = &self.living_entity.entity;
        let world = self.world().await;
        let except = [self.gameprofile.id];
        let yaw = (e.yaw.load() * 256.0 / 360.0).rem_euclid(256.0) as u8;
        let pitch = (e.pitch.load() * 256.0 / 360.0).rem_euclid(256.0) as u8;
        if let (Some(x), Some(y), Some(z)) = (
            delta(from.x, to.x),
            delta(from.y, to.y),
            delta(from.z, to.z),
        ) {
            let offset = Vector3::new(x, y, z);
            if rotate {
                world
                    .broadcast_packet_except(
                        &except,
                        &CUpdateEntityPosRot::new(e.entity_id.into(), offset, yaw, pitch, ground),
                    )
                    .await;
            } else {
                world
                    .broadcast_packet_except(
                        &except,
                        &CUpdateEntityPos::new(e.entity_id.into(), offset, ground),
                    )
                    .await;
            }
        } else {
            let velocity = e.velocity.load();
            world
                .broadcast_packet_except(
                    &except,
                    &pumpkin_protocol::client::play::tracking::CPositionSync {
                        id: e.entity_id.into(),
                        position: [to.x, to.y, to.z],
                        motion: [velocity.x, velocity.y, velocity.z],
                        yaw: e.yaw.load(),
                        pitch: e.pitch.load(),
                        ground,
                    },
                )
                .await;
        }
        if rotate {
            world
                .broadcast_packet_except(&except, &CHeadRot::new(e.entity_id.into(), yaw))
                .await;
        }
    }

    async fn movement_too_fast(&self, to: Vector3<f64>) -> bool {
        use std::sync::atomic::Ordering::Relaxed;
        let e = &self.living_entity.entity;
        let tick = self.tick_counter.load(Relaxed);
        let origin = match self.movement_base.load() {
            Some((t, p)) if t == tick => p,
            _ => {
                let p = e.pos.load();
                self.movement_base.store(Some((tick, p)));
                p
            }
        };
        let gliding = e.fall_flying.load(Relaxed);
        let threshold = if gliding { 300. } else { 100. };
        let v = e.velocity.load();
        if origin.squared_distance_to_vec(to) - (v.x * v.x + v.y * v.y + v.z * v.z) <= threshold
            || self.riding.load(Relaxed) >= 0
        {
            return false;
        }
        let world = self.world().await;
        let rules = world.gamerules.read().unwrap_or_else(|e| e.into_inner());
        !(rules.disable_player_movement_check || (gliding && rules.disable_elytra_movement_check))
    }

    pub async fn handle_position(self: &Arc<Self>, packet: SPlayerPosition) {
        if !self.has_client_loaded() || self.awaiting_teleport.lock().await.is_some() {
            return;
        }
        // y = feet Y
        let position = packet.position;
        if !position.x.is_finite() || !position.y.is_finite() || !position.z.is_finite() {
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.invalid_player_movement",
                [],
            ))
            .await;
            return;
        }
        let position = Vector3::new(
            Self::clamp_horizontal(position.x),
            Self::clamp_vertical(position.y),
            Self::clamp_horizontal(position.z),
        );

        if self.movement_too_fast(position).await {
            self.force_tp(self.living_entity.entity.pos.load()).await;
            return;
        }
        send_cancellable! {{
            PlayerMoveEvent {
                player: self.clone(),
                from: self.living_entity.entity.pos.load(),
                to: position,
                cancelled: false,
            };

            'after: {
                let position = event.to;
                let entity = &self.living_entity.entity;
                let last_pos = entity.pos.load();
                self.living_entity.set_pos(position);

                let height_difference = position.y - last_pos.y;
                if entity.on_ground.load(std::sync::atomic::Ordering::Relaxed)
                    && !packet.flags.grounded()
                    && height_difference > 0.0
                {
                    self.jump().await;
                }

                entity
                    .on_ground
                    .store(packet.flags.grounded(), std::sync::atomic::Ordering::Relaxed);
                entity.horizontal_collision.store(packet.flags.horizontal_collision(), std::sync::atomic::Ordering::Relaxed);

                self.send_movement(last_pos, position, false, packet.flags.grounded()).await;
                self.update_fall_distance(height_difference, packet.flags.grounded()).await;
                chunker::update_position(self).await;
                self.progress_motion(Vector3::new(
                    position.x - last_pos.x,
                    position.y - last_pos.y,
                    position.z - last_pos.z,
                ))
                .await;
            }

            'cancelled: {
                self.force_tp(self.living_entity.entity.pos.load()).await;
            }
        }}
    }

    pub async fn handle_position_rotation(self: &Arc<Self>, packet: SPlayerPositionRotation) {
        if !self.has_client_loaded() || self.awaiting_teleport.lock().await.is_some() {
            return;
        }
        // y = feet Y
        let position = packet.position;
        if !position.x.is_finite()
            || !position.y.is_finite()
            || !position.z.is_finite()
            || !packet.yaw.is_finite()
            || !packet.pitch.is_finite()
        {
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.invalid_player_movement",
                [],
            ))
            .await;
            return;
        }

        let position = Vector3::new(
            Self::clamp_horizontal(position.x),
            Self::clamp_vertical(position.y),
            Self::clamp_horizontal(position.z),
        );

        if self.movement_too_fast(position).await {
            self.force_tp(self.living_entity.entity.pos.load()).await;
            return;
        }
        send_cancellable! {{
            PlayerMoveEvent::new(
                self.clone(),
                self.living_entity.entity.pos.load(),
                position,
            );

            'after: {
                let position = event.to;
                let entity = &self.living_entity.entity;
                let last_pos = entity.pos.load();
                self.living_entity.set_pos(position);

                let height_difference = position.y - last_pos.y;
                if entity.on_ground.load(std::sync::atomic::Ordering::Relaxed)
                    && !packet.flags.grounded()
                    && height_difference > 0.0
                {
                    self.jump().await;
                }
                entity
                    .on_ground
                    .store(packet.flags.grounded(), std::sync::atomic::Ordering::Relaxed);
                entity.horizontal_collision.store(packet.flags.horizontal_collision(), std::sync::atomic::Ordering::Relaxed);

                entity.set_rotation(wrap_degrees(packet.yaw) % 360.0, wrap_degrees(packet.pitch));

                self.send_movement(last_pos, position, true, packet.flags.grounded()).await;
                self.update_fall_distance(height_difference, packet.flags.grounded()).await;
                chunker::update_position(self).await;
                self.progress_motion(Vector3::new(
                    position.x - last_pos.x,
                    position.y - last_pos.y,
                    position.z - last_pos.z,
                ))
                .await;
            }

            'cancelled: {
                self.force_tp(self.living_entity.entity.pos.load()).await;
            }
        }}
    }

    pub async fn force_tp(&self, position: Vector3<f64>) {
        let teleport_id = self
            .teleport_id_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            + 1;
        *self.awaiting_teleport.lock().await = Some((teleport_id.into(), position));
        self.client
            .enqueue_packet(&CPlayerPosition::new(
                teleport_id.into(),
                position,
                Vector3::new(0.0, 0.0, 0.0),
                self.living_entity.entity.yaw.load(),
                self.living_entity.entity.pitch.load(),
                &[],
            ))
            .await;
    }

    pub async fn handle_rotation(&self, rotation: SPlayerRotation) {
        if !self.has_client_loaded() {
            return;
        }
        if !rotation.yaw.is_finite() || !rotation.pitch.is_finite() {
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.invalid_player_movement",
                [],
            ))
            .await;
            return;
        }
        let entity = &self.living_entity.entity;
        self.update_fall_distance(0.0, rotation.flags.grounded())
            .await;
        entity.on_ground.store(
            rotation.flags.grounded(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.living_entity.entity.horizontal_collision.store(
            rotation.flags.horizontal_collision(),
            std::sync::atomic::Ordering::Relaxed,
        );
        entity.set_rotation(
            wrap_degrees(rotation.yaw) % 360.0,
            wrap_degrees(rotation.pitch),
        );
        // Send the new position to all other players.
        let entity_id = entity.entity_id;
        let yaw = (entity.yaw.load() * 256.0 / 360.0).rem_euclid(256.0);
        let pitch = (entity.pitch.load() * 256.0 / 360.0).rem_euclid(256.0);
        // let head_yaw = modulus(entity.head_yaw * 256.0 / 360.0, 256.0);

        let world = &entity.world.read().await.clone();
        let packet = CUpdateEntityRot::new(
            entity_id.into(),
            yaw as u8,
            pitch as u8,
            rotation.flags.grounded(),
        );
        world
            .broadcast_packet_except(&[self.gameprofile.id], &packet)
            .await;
        let packet = CHeadRot::new(entity_id.into(), yaw as u8);
        world
            .broadcast_packet_except(&[self.gameprofile.id], &packet)
            .await;
    }

    pub async fn handle_chat_command(
        self: &Arc<Self>,
        server: &Arc<Server>,
        command: &SChatCommand,
    ) {
        let mut sender = CommandSender::Player(self.clone());
        let Some(cmd) = crate::command::dispatcher::CommandDispatcher::prepare(
            &sender,
            command.command.clone(),
        )
        .await
        else {
            return;
        };
        let shared = server.clone();
        server.spawn_task(async move {
            let _gate = shared.checkpoint_gate.read().await;
            crate::command::dispatcher::CommandDispatcher::run_prepared(&mut sender, &shared, cmd)
                .await;
        });
    }

    pub async fn handle_player_ground(&self, ground: &SSetPlayerGround) {
        if !self.has_client_loaded() || self.awaiting_teleport.lock().await.is_some() {
            return;
        }
        self.update_fall_distance(0.0, ground.flags.grounded())
            .await;
        self.living_entity.entity.on_ground.store(
            ground.flags.grounded(),
            std::sync::atomic::Ordering::Relaxed,
        );
        self.living_entity.entity.horizontal_collision.store(
            ground.flags.horizontal_collision(),
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    pub async fn update_single_slot(
        &self,
        inventory: &mut PlayerInventory,
        slot: usize,
        stack: ItemStack,
    ) {
        inventory.increment_state_id();
        let slot_data = Slot::from(&stack);
        if let Err(err) = inventory.set_slot(slot, Some(stack), false) {
            log::error!("Pick item set slot error: {err}");
        } else {
            let dest_packet = CSetContainerSlot::new(
                PlayerInventory::CONTAINER_ID,
                inventory.state_id as i32,
                slot as i16,
                &slot_data,
            );
            self.client.enqueue_packet(&dest_packet).await;
        }
    }

    pub async fn handle_pick_item_from_block(&self, pick_item: SPickItemFromBlock) {
        if !self.can_interact_with_block_at(&pick_item.pos, 1.0) {
            return;
        }

        let world = self.world().await;
        let Ok((block, block_state)) = world.get_block_and_block_state(&pick_item.pos).await else {
            return;
        };

        if block.item_id == 0 {
            // Invalid block id (blocks such as tall seagrass)
            return;
        }

        if pick_item.include_data && self.gamemode.load() == GameMode::Creative {
            if block.name == "spawner" {
                let name = world
                    .spawners
                    .lock()
                    .await
                    .get(&pick_item.pos)
                    .map(|s| s.kind.clone());
                if let Some(name) = name {
                    let mut stack = ItemStack::new(1, Item::SPAWNER);
                    stack
                        .patch
                        .added
                        .push((6, crate::net::menus::plain_text(&format!("{name} Spawner"))));
                    self.pick_stack(stack).await;
                    return;
                }
            }
            if let Some(item) = Item::from_id(block.item_id) {
                let mut stack = ItemStack::new(1, item);
                if let Some(items) = world.snapshot_storage_for_pick(pick_item.pos, &block).await {
                    crate::net::workstations::pack(&mut stack, 62, &items);
                }
                world
                    .devices
                    .snapshot_pick(pick_item.pos, &block, block_state.id, &mut stack);
                if !stack.patch.added.is_empty() {
                    self.pick_stack(stack).await;
                    return;
                }
            }
        }
        self.pick_inventory_item(block.item_id).await;
    }

    pub async fn handle_pick_item_from_entity(&self, pick: SPickItemFromEntity) {
        if self.gamemode.load() != GameMode::Creative {
            return;
        }
        let Some(target) = self.world().await.get_entity_by_id(pick.id.0).await else {
            return;
        };
        let entity = target.get_entity();
        let player = &self.living_entity.entity;
        let mut eye = player.pos.load();
        eye.y += f64::from(player.standing_eye_height);
        if entity.bounding_box.load().squared_magnitude(eye) > 5.0 * 5.0 {
            return;
        }
        let name = entity.entity_type.resource_name;
        if crate::entity::animals::frame(name)
            && let Some(mob) = target.mob()
        {
            let framed = mob.animal.lock().await.gear[0].clone();
            if let Some(mut stack) = framed {
                stack.item_count = 1;
                self.pick_stack(stack).await;
                return;
            }
        }
        let item = if name.ends_with("_boat")
            || name.ends_with("_raft")
            || name.ends_with("minecart")
            || matches!(
                name,
                "armor_stand" | "item_frame" | "glow_item_frame" | "painting" | "end_crystal"
            ) {
            Item::from_registry_key(name)
        } else {
            Item::from_registry_key(&format!("{name}_spawn_egg"))
        };
        if let Some(item) = item {
            self.pick_inventory_item(item.id).await;
        }
    }

    async fn pick_inventory_item(&self, item_id: u16) {
        if let Some(item) = Item::from_id(item_id) {
            self.pick_stack(ItemStack::new(1, item)).await;
        }
    }
    async fn pick_stack(&self, stack: ItemStack) {
        if self.open_container.load().is_some() {
            return;
        }
        let mut inventory = self.inventory.lock().await;
        let source = (36..45).chain(9..36).find(|&i| {
            inventory
                .get_slot(i)
                .is_ok_and(|s| s.as_ref() == Some(&stack))
        });
        let mut dest_slot = inventory.get_empty_hotbar_slot();
        match source {
            Some(i) if i >= 36 => dest_slot = i - 36,
            Some(i) => {
                let Ok(other_slot) = inventory.get_slot(i) else {
                    return;
                };
                let other = other_slot.take();
                let Ok(dest) = inventory.get_slot(dest_slot + 36) else {
                    if let Ok(src) = inventory.get_slot(i) {
                        *src = other;
                    }
                    return;
                };
                let old = std::mem::replace(dest, other);
                if let Ok(src) = inventory.get_slot(i) {
                    *src = old;
                }
                self.sync_inventory_slot(&mut inventory, i).await;
            }
            None if self.gamemode.load() == GameMode::Creative => {
                let Ok(dest) = inventory.get_slot(36 + dest_slot) else {
                    return;
                };
                let old = dest.replace(stack);
                if let Some(old) = old
                    && let Some(i) = inventory.get_empty_slot_no_order()
                    && let Ok(empty_slot) = inventory.get_slot(i)
                {
                    *empty_slot = Some(old);
                    self.sync_inventory_slot(&mut inventory, i).await;
                }
            }
            _ => return,
        }
        self.sync_inventory_slot(&mut inventory, 36 + dest_slot)
            .await;
        // Update held item
        inventory.set_selected(dest_slot);
        let empty = &ItemStack::new(0, Item::AIR);
        let stack = inventory.held_item().unwrap_or(empty);
        let equipment = &[(EquipmentSlot::MainHand, stack.clone())];
        self.living_entity.send_equipment_changes(equipment).await;
        self.client
            .enqueue_packet(&CSetHeldItem::new(dest_slot as i8))
            .await;
    }

    pub async fn handle_player_command(&self, server: &Server, command: SPlayerCommand) {
        if command.entity_id != self.entity_id().into() {
            return;
        }
        if !self.has_client_loaded() {
            return;
        }

        if let Ok(action) = Action::try_from(command.action.0) {
            let entity = &self.living_entity.entity;
            match action {
                pumpkin_protocol::server::play::Action::StartSneaking => {
                    self.reset_camera(true).await;
                    self.dismount().await;
                    if !entity.sneaking.load(std::sync::atomic::Ordering::Relaxed) {
                        entity.set_sneaking(true).await;
                    }
                }
                pumpkin_protocol::server::play::Action::StopSneaking => {
                    if entity.sneaking.load(std::sync::atomic::Ordering::Relaxed) {
                        entity.set_sneaking(false).await;
                    }
                }
                pumpkin_protocol::server::play::Action::StartSprinting => {
                    if !entity.sprinting.load(std::sync::atomic::Ordering::Relaxed) {
                        entity.set_sprinting(true).await;
                    }
                }
                pumpkin_protocol::server::play::Action::StopSprinting => {
                    if entity.sprinting.load(std::sync::atomic::Ordering::Relaxed) {
                        entity.set_sprinting(false).await;
                    }
                }
                pumpkin_protocol::server::play::Action::LeaveBed => self.wake().await,
                pumpkin_protocol::server::play::Action::StartHorseJump => {
                    self.horse_jump(Some(command.jump_boost.0)).await
                }
                pumpkin_protocol::server::play::Action::StopHorseJump => {
                    self.horse_jump(None).await
                }
                pumpkin_protocol::server::play::Action::OpenVehicleInventory => {
                    self.cargo_menu(server).await
                }
                pumpkin_protocol::server::play::Action::StartFlyingElytra => {
                    let fall_flying = entity.check_fall_flying() && self.can_glide().await;
                    if entity
                        .fall_flying
                        .load(std::sync::atomic::Ordering::Relaxed)
                        != fall_flying
                    {
                        entity.set_fall_flying(fall_flying).await;
                    }
                } // TODO
            }
        } else {
            self.kick(TextComponent::text("Invalid player command"))
                .await;
        }
    }

    pub async fn handle_swing_arm(&self, swing_arm: SSwingArm) {
        let animation = match swing_arm.hand.0 {
            0 => Animation::SwingMainArm,
            1 => Animation::SwingOffhand,
            _ => {
                self.kick(TextComponent::text("Invalid hand")).await;
                return;
            }
        };
        // Invert hand if player is left handed
        let animation = match self.config.lock().await.main_hand {
            Hand::Left => match animation {
                Animation::SwingMainArm => Animation::SwingOffhand,
                Animation::SwingOffhand => Animation::SwingMainArm,
                _ => unreachable!(),
            },
            Hand::Right => animation,
        };

        let id = self.entity_id();
        let world = self.world().await;
        world
            .broadcast_packet_except(
                &[self.gameprofile.id],
                &CEntityAnimation::new(id.into(), animation as u8),
            )
            .await;
    }

    pub async fn handle_chat_message(self: &Arc<Self>, chat_message: SChatMessage) {
        let message = chat_message.message;
        if message.encode_utf16().count() > 256 {
            self.kick(TextComponent::text("Oversized message")).await;
            return;
        }

        if message.chars().any(|c| c == '§' || c < ' ' || c == '\x7F') {
            self.kick(TextComponent::translate(
                "multiplayer.disconnect.illegal_characters",
                [],
            ))
            .await;
            return;
        }

        let (last_seen, verified_sig) = {
            let mut state = self.chat.lock().await;
            let last_seen = match state
                .validator
                .apply_update(chat_message.message_count.0, &chat_message.acknowledged)
            {
                Ok(seen) => seen,
                Err(_) => {
                    drop(state);
                    self.kick(TextComponent::translate(
                        "multiplayer.disconnect.chat_validation_failed",
                        [],
                    ))
                    .await;
                    return;
                }
            };
            let verified = if let Some(raw_sig) = chat_message.signature.as_deref() {
                let Ok(sig) = <[u8; 256]>::try_from(raw_sig) else {
                    drop(state);
                    self.kick(TextComponent::translate(
                        "multiplayer.disconnect.chat_validation_failed",
                        [],
                    ))
                    .await;
                    return;
                };
                if let Some(session) = state.session.as_mut() {
                    if let Some(index) = session.verify_and_advance(
                        self.gameprofile.id,
                        chat_message.timestamp,
                        chat_message.salt,
                        &message,
                        &last_seen,
                        &sig,
                    ) {
                        Some((index, sig))
                    } else {
                        drop(state);
                        self.kick(TextComponent::translate(
                            "multiplayer.disconnect.chat_validation_failed",
                            [],
                        ))
                        .await;
                        return;
                    }
                } else {
                    // Never forward an unverified signature when no chat session is verified.
                    None
                }
            } else {
                None
            };
            (last_seen, verified)
        };

        let gameprofile = &self.gameprofile;
        send_cancellable! {{
            PlayerChatEvent::new(self.clone(), message.clone(), vec![]);

            'after: {
                log::info!("<chat>{}: {}", gameprofile.name, event.message);

                let recipients: Vec<Arc<Player>> = if event.recipients.is_empty() {
                    let world = self.living_entity.entity.world.read().await;
                    let list = world.players.read().await.values().cloned().collect();
                    list
                } else {
                    event.recipients
                };

                if let Some((index, sig)) = verified_sig {
                    let unsigned = (event.message != message)
                        .then(|| TextComponent::text(event.message.clone()));
                    for recipient in recipients {
                        recipient
                            .deliver_signed_chat(
                                gameprofile.id,
                                &gameprofile.name,
                                index,
                                sig,
                                &message,
                                unsigned.clone(),
                                chat_message.timestamp,
                                chat_message.salt,
                                &last_seen,
                            )
                            .await;
                    }
                } else {
                    for recipient in recipients {
                        recipient
                            .send_unsigned_chat(&gameprofile.name, &event.message)
                            .await;
                    }
                }
            }
        }}
    }

    pub async fn handle_client_information(
        self: &Arc<Self>,
        client_information: SClientInformationPlay,
    ) {
        if let (Ok(main_hand), Ok(chat_mode)) = (
            Hand::try_from(client_information.main_hand.0),
            ChatMode::try_from(client_information.chat_mode.0),
        ) {
            if !(0..=2).contains(&client_information.particle_status.0) {
                self.kick(TextComponent::text("Invalid particle preference"))
                    .await;
                return;
            }
            let Some(view_distance) = u8::try_from(client_information.view_distance)
                .ok()
                .and_then(NonZeroU8::new)
            else {
                self.kick(TextComponent::text(
                    "Cannot have zero or negative view distance!",
                ))
                .await;
                return;
            };

            let (update_settings, update_watched) = {
                let mut config = self.config.lock().await;
                let update_settings = config.main_hand != main_hand
                    || config.skin_parts != client_information.skin_parts;

                let old_view_distance = config.view_distance;

                let update_watched =
                    if old_view_distance.get() == client_information.view_distance as u8 {
                        false
                    } else {
                        log::debug!(
                            "Player {} ({}) updated their render distance: {} -> {}.",
                            self.gameprofile.name,
                            self.client.id,
                            old_view_distance,
                            client_information.view_distance
                        );

                        true
                    };

                *config = PlayerConfig {
                    locale: client_information.locale,
                    view_distance,
                    chat_mode,
                    chat_colors: client_information.chat_colors,
                    skin_parts: client_information.skin_parts,
                    main_hand,
                    text_filtering: client_information.text_filtering,
                    server_listing: client_information.server_listing,
                    particle_status: client_information.particle_status.0,
                };
                (update_settings, update_watched)
            };

            if update_watched {
                chunker::update_position(self).await;
            }

            if update_settings {
                log::debug!(
                    "Player {} ({}) updated their skin.",
                    self.gameprofile.name,
                    self.client.id,
                );
                self.send_client_information().await;
            }
        } else {
            self.kick(TextComponent::text("Invalid hand or chat type"))
                .await;
        }
    }

    pub async fn handle_client_status(
        self: &Arc<Self>,
        server: &Server,
        client_status: SClientCommand,
    ) {
        match client_status.action_id.0 {
            0 => {
                // Perform respawn
                if self.living_entity.health.load() > 0.0 {
                    return;
                }
                let worlds = server.worlds.read().await.clone();
                let mut home = worlds[0].clone();
                let mut anchor = None;
                if self.anchor_spawn.load(std::sync::atomic::Ordering::Relaxed)
                    && let Some(nether) = worlds
                        .iter()
                        .find(|w| w.dimension_type.name().path == "the_nether")
                    && let Some(landing) = self.consume_anchor_spawn(nether).await
                {
                    home = nether.clone();
                    anchor = Some(landing);
                }
                let old = self.world().await;
                if !Arc::ptr_eq(&home, &old) {
                    self.reset_watched_chunks(&old).await;
                    old.remove_player(self, false).await;
                    *self.living_entity.entity.world.write().await = home.clone();
                    home.players
                        .write()
                        .await
                        .insert(self.gameprofile.id, self.clone());
                }
                home.respawn_at(self, false, anchor, &old).await;

                // Restore abilities based on gamemode after respawn
                let mut abilities = self.abilities.lock().await;
                abilities.set_for_gamemode(self.gamemode.load());
                drop(abilities);
                self.send_abilities_update().await;
            }
            1 => {
                // Request stats
                self.send_stats().await;
            }
            _ => {
                self.kick(TextComponent::text("Invalid client status"))
                    .await;
            }
        };
    }

    pub async fn handle_interact(self: &Arc<Self>, server: &Server, interact: SInteract) {
        if !self.has_client_loaded() {
            return;
        }

        if interact.hand.is_some_and(|h| !(0..=1).contains(&h.0))
            || interact
                .target_position
                .is_some_and(|v| ![v.x, v.y, v.z].into_iter().all(f32::is_finite))
        {
            return;
        }
        if self.gamemode.load() == GameMode::Spectator {
            if interact.r#type.0 == 1 {
                self.attach_camera(interact.entity_id.0).await;
            }
            return;
        }
        let sneaking = interact.sneaking;
        let entity = &self.living_entity.entity;
        if entity.sneaking.load(std::sync::atomic::Ordering::Relaxed) != sneaking {
            entity.set_sneaking(sneaking).await;
        }
        let Ok(action) = ActionType::try_from(interact.r#type.0) else {
            self.kick(TextComponent::text("Invalid action type")).await;
            return;
        };

        match action {
            ActionType::Attack => {
                let entity_id = interact.entity_id;
                let config = &advanced_config().pvp;
                if !config.enabled {
                    return;
                }

                let eye = entity
                    .pos
                    .load()
                    .add_raw(0., f64::from(entity.standing_eye_height), 0.);
                let reach = if self.gamemode.load() == GameMode::Creative {
                    5.0
                } else {
                    4.0
                };

                let world = &entity.world.read().await.clone();
                let player_victim = world.get_player_by_id(entity_id.0).await;
                if entity_id.0 == self.entity_id() {
                    // This can't be triggered from a non-modded client.
                    self.kick(TextComponent::translate(
                        "multiplayer.disconnect.invalid_entity_attacked",
                        [],
                    ))
                    .await;
                    return;
                }
                if let Some(player_victim) = player_victim {
                    if player_victim.gamemode.load() == GameMode::Spectator
                        || player_victim
                            .living_entity
                            .entity
                            .bounding_box
                            .load()
                            .squared_magnitude(eye)
                            > reach * reach
                    {
                        return;
                    }
                    if player_victim.living_entity.health.load() <= 0.0 {
                        // You can trigger this from a non-modded / innocent client,
                        // so we shouldn't kick the player.
                        return;
                    }
                    if config.protect_creative
                        && player_victim.gamemode.load() == GameMode::Creative
                    {
                        world
                            .play_sound(
                                Sound::EntityPlayerAttackNodamage,
                                SoundCategory::Players,
                                &player_victim.position(),
                            )
                            .await;
                        return;
                    }
                    self.attack(player_victim).await;
                } else if let Some(entity_victim) = world.get_entity_by_id(entity_id.0).await {
                    if entity_victim
                        .get_entity()
                        .bounding_box
                        .load()
                        .squared_magnitude(eye)
                        > reach * reach
                    {
                        return;
                    }
                    if let Some(m) = entity_victim.mob()
                        && crate::entity::animals::frame(
                            entity_victim.get_entity().entity_type.resource_name,
                        )
                    {
                        self.hit_frame(m).await;
                        return;
                    }
                    self.attack(entity_victim).await;
                } else {
                    log::error!(
                        "Player id {} interacted with entity id {}, which was not found.",
                        self.entity_id(),
                        entity_id.0
                    );
                    self.kick(TextComponent::translate(
                        "multiplayer.disconnect.invalid_entity_attacked",
                        [],
                    ))
                    .await;
                    return;
                };
            }
            ActionType::Interact | ActionType::InteractAt => {
                self.interact_mob(
                    server,
                    interact.entity_id.0,
                    interact.hand.map_or(0, |h| h.0),
                    interact.target_position.map(|p| p.y),
                )
                .await;
            }
        }
    }

    #[expect(clippy::too_many_lines)]
    pub async fn handle_player_action(
        self: &Arc<Self>,
        player_action: SPlayerAction,
        server: &Server,
    ) {
        if !self.has_client_loaded() {
            return;
        }
        match Status::try_from(player_action.status.0) {
            Ok(status) => match status {
                Status::StartedDigging => {
                    let location = player_action.location;
                    let gm = self.gamemode.load();
                    if matches!(gm, GameMode::Spectator | GameMode::Adventure)
                        || !(-64..320).contains(&location.0.y)
                        || !self.can_interact_with_block_at(&location, 1.0)
                    {
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    let entity = &self.living_entity.entity;
                    let world = &entity.world.read().await.clone();
                    if !world.worldborder.lock().await.contains_block(&location) {
                        if let Ok(state) = world.get_block_state(&location).await {
                            self.client
                                .enqueue_packet(&CBlockUpdate::new(
                                    location,
                                    VarInt(i32::from(state.id)),
                                ))
                                .await;
                        }
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    let Ok((block, state)) = world.get_block_and_block_state(&location).await
                    else {
                        self.update_sequence(player_action.sequence.0);
                        return;
                    };

                    if gm == GameMode::Creative
                        && let Some((slot, held)) = self.hand_stack(0).await
                        && held.item.id == Item::DEBUG_STICK.id
                    {
                        self.debug_property(world, location, &block, state.id, slot, &held, true)
                            .await;
                        self.client
                            .enqueue_packet(&CBlockUpdate::new(
                                location,
                                VarInt(i32::from(state.id)),
                            ))
                            .await;
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    if let Some(held) = self.inventory.lock().await.held_item() {
                        if !server.item_registry.can_mine(&held.item, self) {
                            self.client
                                .enqueue_packet(&CBlockUpdate::new(
                                    location,
                                    VarInt(i32::from(state.id)),
                                ))
                                .await;
                            self.update_sequence(player_action.sequence.0);
                            return;
                        }
                    }

                    if gm == GameMode::Creative {
                        if !world
                            .break_if_unchanged(
                                &location,
                                Some(self.clone()),
                                BlockFlags::NOTIFY_NEIGHBORS | BlockFlags::SKIP_DROPS,
                                Some(state.id),
                            )
                            .await
                        {
                            let actual = world
                                .get_block_state_id(&location)
                                .await
                                .unwrap_or(state.id);
                            self.client
                                .enqueue_packet(&CBlockUpdate::new(
                                    location,
                                    VarInt(i32::from(actual)),
                                ))
                                .await;
                            self.update_sequence(player_action.sequence.0);
                            return;
                        }
                        server
                            .block_registry
                            .broken(Arc::clone(world), &block, self, location, server, state)
                            .await;
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    if !crate::net::world_admin::is_breakable_state(state.id) {
                        self.client
                            .enqueue_packet(&CBlockUpdate::new(
                                location,
                                VarInt(i32::from(state.id)),
                            ))
                            .await;
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    self.start_mining_time.store(
                        self.tick_counter.load(std::sync::atomic::Ordering::Relaxed),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    if !state.air {
                        let speed = block::calc_block_breaking(self, &state, block.name).await;
                        // Instant break
                        if speed >= 1.0 {
                            if !world
                                .break_if_unchanged(
                                    &location,
                                    Some(self.clone()),
                                    BlockFlags::NOTIFY_NEIGHBORS,
                                    Some(state.id),
                                )
                                .await
                            {
                                let actual = world
                                    .get_block_state_id(&location)
                                    .await
                                    .unwrap_or(state.id);
                                self.client
                                    .enqueue_packet(&CBlockUpdate::new(
                                        location,
                                        VarInt(i32::from(actual)),
                                    ))
                                    .await;
                                self.update_sequence(player_action.sequence.0);
                                return;
                            }
                            let hardness = state.hardness;
                            server
                                .block_registry
                                .broken(Arc::clone(world), &block, self, location, server, state)
                                .await;
                            self.wear_held_mining_tool(hardness).await;
                        } else {
                            self.mining
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                            *self.mining_pos.lock().await = location;
                            let progress = (speed * 10.0) as i32;
                            world.set_block_breaking(entity, location, progress).await;
                            self.current_block_destroy_stage
                                .store(progress, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                    self.update_sequence(player_action.sequence.0);
                }
                Status::CancelledDigging => {
                    if !self.can_interact_with_block_at(&player_action.location, 1.0) {
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    self.mining
                        .store(false, std::sync::atomic::Ordering::Relaxed);
                    let entity = &self.living_entity.entity;
                    let world = &entity.world.read().await.clone();
                    world
                        .set_block_breaking(entity, player_action.location, -1)
                        .await;
                    self.update_sequence(player_action.sequence.0);
                }
                Status::FinishedDigging => {
                    let location = player_action.location;
                    let gm = self.gamemode.load();
                    if matches!(gm, GameMode::Spectator | GameMode::Adventure)
                        || !(-64..320).contains(&location.0.y)
                        || !self.can_interact_with_block_at(&location, 1.0)
                    {
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    let entity = &self.living_entity.entity;
                    let world = &entity.world.read().await.clone();
                    let was_mining = self
                        .mining
                        .swap(false, std::sync::atomic::Ordering::Relaxed);
                    let same_pos = *self.mining_pos.lock().await == location;
                    world.set_block_breaking(entity, location, -1).await;

                    let Ok((block, state)) = world.get_block_and_block_state(&location).await
                    else {
                        self.update_sequence(player_action.sequence.0);
                        return;
                    };
                    if !world.worldborder.lock().await.contains_block(&location)
                        || (gm != GameMode::Creative
                            && (!was_mining
                                || !same_pos
                                || !crate::net::world_admin::is_breakable_state(state.id)))
                    {
                        self.client
                            .enqueue_packet(&CBlockUpdate::new(
                                location,
                                VarInt(i32::from(state.id)),
                            ))
                            .await;
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    if gm != GameMode::Creative && !state.air {
                        let speed = block::calc_block_breaking(self, &state, block.name).await;
                        let elapsed = self
                            .tick_counter
                            .load(std::sync::atomic::Ordering::Relaxed)
                            .wrapping_sub(
                                self.start_mining_time
                                    .load(std::sync::atomic::Ordering::Relaxed),
                            )
                            .max(0) as f32
                            + 1.0;
                        if speed * elapsed < 0.7 {
                            self.client
                                .enqueue_packet(&CBlockUpdate::new(
                                    location,
                                    VarInt(i32::from(state.id)),
                                ))
                                .await;
                            self.update_sequence(player_action.sequence.0);
                            return;
                        }
                    }
                    let drop =
                        gm != GameMode::Creative && self.can_harvest(&state, block.name).await;
                    if !world
                        .break_if_unchanged(
                            &location,
                            Some(self.clone()),
                            if drop {
                                BlockFlags::NOTIFY_NEIGHBORS
                            } else {
                                BlockFlags::SKIP_DROPS | BlockFlags::NOTIFY_NEIGHBORS
                            },
                            Some(state.id),
                        )
                        .await
                    {
                        let actual = world
                            .get_block_state_id(&location)
                            .await
                            .unwrap_or(state.id);
                        self.client
                            .enqueue_packet(&CBlockUpdate::new(location, VarInt(i32::from(actual))))
                            .await;
                        self.update_sequence(player_action.sequence.0);
                        return;
                    }
                    let hardness = state.hardness;
                    server
                        .block_registry
                        .broken(Arc::clone(world), &block, self, location, server, state)
                        .await;
                    self.wear_held_mining_tool(hardness).await;
                    self.increment_stat(
                        crate::net::progression::STAT_MINED,
                        i32::from(block.id),
                        1,
                    )
                    .await;
                    self.update_sequence(player_action.sequence.0);
                }
                Status::DropItem | Status::DropItemStack => {
                    let whole_stack = player_action.status.0 == 3;
                    if crate::plugin::emit(crate::plugin::gameplay::PlayerDropItemEvent {
                        player: self.clone(),
                        whole_stack,
                        cancelled: false,
                    })
                    .await
                    .cancelled
                    {
                        self.send_inventory().await;
                    } else {
                        self.drop_held_item(whole_stack).await;
                    }
                }
                Status::ShootArrowOrFinishEating => {
                    self.stop_eating().await;
                    self.stop_blocking().await;
                    self.release_draw().await;
                }
                Status::SwapItem => {
                    if self.gamemode.load() == GameMode::Spectator {
                        return;
                    }
                    let (main, off) = {
                        let inv = self.inventory.lock().await;
                        (inv.held_item().cloned(), inv.offhand_slot().cloned())
                    };
                    let ev =
                        crate::plugin::emit(crate::plugin::gameplay::PlayerSwapHandItemsEvent {
                            player: self.clone(),
                            main: off.clone(),
                            off: main.clone(),
                            cancelled: false,
                        })
                        .await;
                    if !ev.cancelled {
                        let mut inv = self.inventory.lock().await;
                        if inv.held_item() == main.as_ref()
                            && inv.offhand_slot() == off.as_ref()
                            && inv.held_item().map(|v| v.item_count)
                                == main.as_ref().map(|v| v.item_count)
                            && inv.offhand_slot().map(|v| v.item_count)
                                == off.as_ref().map(|v| v.item_count)
                        {
                            *inv.held_item_mut() = ev.main.clone();
                            if let Ok(offhand) = inv.get_slot(SLOT_OFFHAND) {
                                *offhand = ev.off.clone();
                            }
                            drop(inv);
                            self.stop_eating().await;
                            self.stop_blocking().await;
                            self.draw.lock().await.take();
                            let empty = ItemStack::new(0, Item::AIR);
                            self.living_entity
                                .send_equipment_changes(&[
                                    (EquipmentSlot::MainHand, ev.main.unwrap_or(empty.clone())),
                                    (EquipmentSlot::OffHand, ev.off.unwrap_or(empty)),
                                ])
                                .await;
                        }
                    }
                    self.send_inventory().await;
                }
            },
            Err(_) => self.kick(TextComponent::text("Invalid status")).await,
        }
    }

    pub async fn handle_keep_alive(&self, keep_alive: SKeepAlive) {
        if self
            .wait_for_keep_alive
            .load(std::sync::atomic::Ordering::Relaxed)
            && keep_alive.keep_alive_id
                == self
                    .keep_alive_id
                    .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.wait_for_keep_alive
                .store(false, std::sync::atomic::Ordering::Relaxed);
            let rtt = self
                .last_keep_alive_time
                .load()
                .elapsed()
                .as_millis()
                .min(i32::MAX as u128) as i32;
            self.send_latency_update(rtt).await;
        } else {
            self.kick(TextComponent::text("Timeout")).await;
        }
    }

    pub fn update_sequence(&self, sequence: i32) {
        if sequence < 0 {
            log::error!("Expected packet sequence >= 0");
        }
        self.packet_sequence.store(
            self.packet_sequence
                .load(std::sync::atomic::Ordering::Relaxed)
                .max(sequence),
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    pub async fn handle_player_abilities(&self, player_abilities: SPlayerAbilities) {
        let mut abilities = self.abilities.lock().await;

        // Set the flying ability
        let flying = player_abilities.flags & 0x02 != 0 && abilities.allow_flying;
        if flying {
            self.living_entity.fall_distance.store(0.0);
        }
        abilities.flying = flying;
    }

    pub async fn handle_play_ping_request(&self, request: SPlayPingRequest) {
        self.client
            .enqueue_packet(&CPingResponse::new(request.payload))
            .await;
    }

    // Reserve one bucket before yielding to block callbacks. If the observed state
    // changed, refund the original stack, including its component patch.
    async fn exchange_bucket(
        &self,
        world: &Arc<crate::world::World>,
        slot: usize,
        held: &ItemStack,
        pos: BlockPos,
        expected: u16,
        next: u16,
        result: Item,
    ) -> bool {
        if expected == next {
            return false;
        }
        let Some(paid) = self.debit_one(slot, held, None).await else {
            return false;
        };
        let changed = world
            .replace_block_state(&pos, expected, next, BlockFlags::NOTIFY_ALL)
            .await;
        if paid {
            let mut item = if changed {
                ItemStack::new(1, result)
            } else {
                held.clone()
            };
            item.item_count = 1;
            let mut inv = self.inventory.lock().await;
            if inv.get_slot(slot).is_ok_and(|s| s.is_none()) {
                self.update_single_slot(&mut inv, slot, item).await;
            } else if let Ok(Some(existing)) = inv.get_slot(slot)
                && *existing == item
                && existing.item_count < existing.item.components.max_stack_size
            {
                existing.item_count += 1;
                self.sync_inventory_slot(&mut inv, slot).await;
            } else {
                drop(inv);
                self.return_stack(item).await;
            }
        }
        changed
    }

    pub async fn handle_use_item_on(
        &self,
        use_item_on: SUseItemOn,
        server: &Arc<Server>,
    ) -> Result<(), Box<dyn PumpkinError>> {
        if !self.has_client_loaded() {
            return Ok(());
        }
        // Acknowledge the prediction only after use and any immediate
        // authoritative block updates have been queued, including early returns.
        let sequence = use_item_on.sequence.0;
        let result = self.apply_item_on(use_item_on, server).await;
        self.update_sequence(sequence);
        result
    }

    async fn apply_item_on(
        &self,
        use_item_on: SUseItemOn,
        server: &Arc<Server>,
    ) -> Result<(), Box<dyn PumpkinError>> {
        if self.gamemode.load() == GameMode::Spectator {
            return Ok(());
        }

        let location = use_item_on.location;

        if !self.can_interact_with_block_at(&location, 1.0) {
            // TODO: maybe log?
            return Err(BlockPlacingError::BlockOutOfReach.into());
        }

        let Ok(face) = BlockDirection::try_from(use_item_on.face.0) else {
            return Err(BlockPlacingError::InvalidBlockFace.into());
        };

        if self.open_container.load().is_some()
            || ![
                use_item_on.cursor_pos.x,
                use_item_on.cursor_pos.y,
                use_item_on.cursor_pos.z,
            ]
            .into_iter()
            .all(|v| v.is_finite() && (-0.001..=1.001).contains(&v))
        {
            return Ok(());
        }
        let mut inventory = self.inventory().lock().await;
        let slot_id = match use_item_on.hand.0 {
            0 => inventory.get_selected_slot(),
            1 => pumpkin_inventory::player::SLOT_OFFHAND,
            _ => return Ok(()),
        };
        let held_item = inventory.get_slot(slot_id).ok().and_then(|s| s.clone());
        drop(inventory);

        let entity = &self.living_entity.entity;
        let world = &entity.world.read().await.clone();
        let Ok(block) = world.get_block(&location).await else {
            return Err(BlockPlacingError::NoBaseBlock.into());
        };
        let sneaking = self
            .living_entity
            .entity
            .sneaking
            .load(std::sync::atomic::Ordering::Relaxed);
        if let Some(stack) = held_item.as_ref() {
            if let Some((group, _)) = crate::entity::components::cooldown(stack, 0)
                && self.on_item_cooldown(group).await
            {
                return Ok(());
            }
            if stack.item.id == Item::DEBUG_STICK.id && self.gamemode.load() == GameMode::Creative {
                if world.worldborder.lock().await.contains_block(&location)
                    && let Some(id) = crate::entity::ai::path::loaded_state(world, location).await
                    && Block::from_state_id(id).is_some_and(|b| b.id == block.id)
                {
                    self.debug_property(world, location, &block, id, slot_id, stack, false)
                        .await;
                }
                return Ok(());
            }
        }
        if matches!(block.name, "suspicious_sand" | "suspicious_gravel")
            && let Some(tool) = held_item.as_ref().filter(|s| s.item.id == Item::BRUSH.id)
        {
            if matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            ) {
                self.hold_tool(slot_id, tool, Some((location, face as i32)))
                    .await;
            }
            return Ok(());
        }
        if block.id == Block::END_PORTAL_FRAME.id
            && let Some(eye) = held_item
                .as_ref()
                .filter(|s| s.item.id == Item::ENDER_EYE.id)
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
        {
            if world.insert_eye(location).await {
                self.consume_one(slot_id, eye, None).await;
            }
            return Ok(());
        }
        if block.id == Block::VAULT.id
            && !sneaking
            && let Some(key) = held_item.as_ref()
            && (key.item.id == Item::TRIAL_KEY.id || key.item.id == Item::OMINOUS_TRIAL_KEY.id)
        {
            world
                .unlock_generated_vault(self, location, slot_id, key)
                .await;
            return Ok(());
        }
        if block.name == "spawner"
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
            && let Some(s) = held_item.as_ref()
            && let Some(kind) = entity_from_egg(s.item.id)
        {
            // Spawners store only a species. Do not strip custom entity data.
            if s.patch
                .added
                .iter()
                .any(|(key, _)| matches!(key, 5 | 47..=49 | 62))
            {
                return Ok(());
            }
            let ev =
                crate::plugin::emit(crate::plugin::gameplay::PlayerSetSpawnerTypeWithEggEvent {
                    player_id: self.gameprofile.id,
                    position: location,
                    kind: kind.resource_name,
                    cancelled: false,
                })
                .await;
            if !ev.cancelled && self.consume_one(slot_id, s, None).await {
                world.configure_spawner(location, kind).await;
            }
            return Ok(());
        }
        if sneaking
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
            && let Some(stack) = held_item
                .as_ref()
                .filter(|s| s.item.id == Item::BONE_MEAL.id)
            && self
                .fertilize(world, &block, location, slot_id, stack)
                .await
        {
            return Ok(());
        }
        if !sneaking || held_item.is_none() {
            if self
                .interactive_use(server, world, &block, location, held_item.as_ref(), slot_id)
                .await
            {
                return Ok(());
            }
            if self.open_cutting(server, &block, location).await {
                return Ok(());
            }
            if self
                .use_fixture(world, server, &block, location, held_item.as_ref(), slot_id)
                .await
            {
                return Ok(());
            }
        }
        if let Some(stack) = held_item.as_ref()
            && stack.item.id == Item::BONE_MEAL.id
            && matches!(
                self.gamemode.load(),
                GameMode::Creative | GameMode::Survival
            )
            && block.id != Block::WATER.id
        {
            let water = location.offset(face.to_offset());
            if crate::entity::ai::path::loaded_state(world, water).await
                == Some(Block::WATER.default_state_id)
                && self
                    .fertilize(world, &Block::WATER, water, slot_id, stack)
                    .await
            {
                return Ok(());
            }
        }
        if let Some(stack) = held_item.as_ref()
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
            && (stack.item.id == Item::FLINT_AND_STEEL.id
                || (stack.item.id == Item::FIRE_CHARGE.id
                    && (block.id == Block::TNT.id || block.id == Block::OBSIDIAN.id)))
        {
            if !world.worldborder.lock().await.contains_block(&location) {
                return Ok(());
            }
            let used = if block.id == Block::OBSIDIAN.id
                && world.light_portal(location.offset(face.to_offset())).await
            {
                true
            } else if block.id == Block::TNT.id {
                crate::block::blocks::tnt::TNTBlock::prime(world, &location).await
            } else if matches!(block.name, "campfire" | "soul_campfire")
                && let Ok(state) = world.get_block_state_id(&location).await
                && crate::block::fixtures::prop(&block, state, "waterlogged") != "true"
                && let Some(next) = campfire(&block, state, true)
            {
                world
                    .replace_block_state(&location, state, next, BlockFlags::NOTIFY_ALL)
                    .await
            } else {
                let target = location.offset(face.to_offset());
                let air = world.get_block_state(&target).await.ok().filter(|s| s.air);
                if let Some(air) = air
                    && (-64..320).contains(&target.0.y)
                    && world.worldborder.lock().await.contains_block(&target)
                {
                    world
                        .replace_block_state(
                            &target,
                            air.id,
                            Block::FIRE.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await
                } else {
                    false
                }
            };
            if used {
                if stack.item.id == Item::FIRE_CHARGE.id {
                    self.consume_one(slot_id, stack, None).await;
                } else {
                    self.wear(slot_id, stack).await;
                }
                entity.play_sound(Sound::ItemFlintandsteelUse).await;
            }
            return Ok(());
        }
        if !sneaking && block.name.ends_with("_sign") && self.gamemode.load() != GameMode::Spectator
        {
            self.client
                .enqueue_packet(&COpenSignEditor::new(location, true))
                .await;
            return Ok(());
        }
        if matches!(block.name, "campfire" | "soul_campfire")
            && held_item
                .as_ref()
                .is_some_and(|s| s.item.registry_key.ends_with("_shovel"))
            && self.gamemode.load() != GameMode::Spectator
            && let Ok(state) = world.get_block_state_id(&location).await
            && let Some(next) = campfire(&block, state, false)
        {
            if world
                .replace_block_state(&location, state, next, BlockFlags::NOTIFY_ALL)
                .await
                && let Some(tool) = held_item.as_ref()
            {
                self.wear(slot_id, tool).await;
            }
            return Ok(());
        }
        let Some(stack) = held_item else {
            if !sneaking {
                // Using block with empty hand
                server
                    .block_registry
                    .on_use(&block, self, location, server, world)
                    .await;
            }
            return Ok(());
        };
        if (!sneaking || stack.item.registry_key.ends_with("_hoe"))
            && server
                .item_registry
                .try_use_on_block(&stack.item, self, location, &face, &block, server)
                .await
        {
            if stack.item.registry_key.ends_with("_hoe") {
                self.wear(slot_id, &stack).await;
            }
            return Ok(());
        }
        if !sneaking {
            let action_result = server
                .block_registry
                .use_with_item(&block, self, location, &stack, server, world)
                .await;
            match action_result {
                BlockActionResult::Continue => {}
                BlockActionResult::Consume => {
                    return Ok(());
                }
            }
        }
        if stack.item.id == Item::FIREWORK_ROCKET.id {
            let p = location.0.to_f64().add_raw(
                f64::from(use_item_on.cursor_pos.x),
                f64::from(use_item_on.cursor_pos.y),
                f64::from(use_item_on.cursor_pos.z),
            );
            self.launch_firework(use_item_on.hand.0, Some(p)).await;
            return Ok(());
        }
        if matches!(
            stack.item.id,
            id if id == Item::WATER_BUCKET.id || id == Item::LAVA_BUCKET.id
        ) && matches!(
            self.gamemode.load(),
            GameMode::Survival | GameMode::Creative
        ) {
            // Waterlogging: pour water into any waterloggable block (slabs, stairs, fences, chests, etc.)
            if stack.item.id == Item::WATER_BUCKET.id {
                for candidate in [location, location.offset(face.to_offset())] {
                    if let Ok((b, s)) = world.get_block_and_block_state(&candidate).await
                        && crate::block::fixtures::prop(&b, s.id, "waterlogged") == "false"
                    {
                        let mut logged =
                            crate::block::fixtures::state(&b, s.id, &[("waterlogged", "true")]);
                        if matches!(b.name, "campfire" | "soul_campfire") {
                            logged = campfire(&b, logged, false).unwrap_or(logged);
                        }
                        if logged != s.id
                            && world.worldborder.lock().await.contains_block(&candidate)
                            && self
                                .exchange_bucket(
                                    world,
                                    slot_id,
                                    &stack,
                                    candidate,
                                    s.id,
                                    logged,
                                    Item::BUCKET,
                                )
                                .await
                        {
                            crate::block::blocks::fluids::spread_from_waterlogged(
                                &world, candidate,
                            )
                            .await;
                            world
                                .play_block_sound(
                                    Sound::ItemBucketEmpty,
                                    SoundCategory::Blocks,
                                    candidate,
                                )
                                .await;
                            return Ok(());
                        }
                    }
                }
            }
            let target = if world
                .get_block_state(&location)
                .await
                .is_ok_and(|s| s.replaceable)
            {
                location
            } else {
                location.offset(face.to_offset())
            };
            if (-64..320).contains(&target.0.y)
                && world.worldborder.lock().await.contains_block(&target)
                && let Ok(target_state) = world.get_block_state(&target).await
                && (target_state.air || target_state.replaceable || target_state.is_liquid)
            {
                let (fluid_state, sound) = if stack.item.id == Item::WATER_BUCKET.id {
                    (Block::WATER.default_state_id, Sound::ItemBucketEmpty)
                } else {
                    (Block::LAVA.default_state_id, Sound::ItemBucketEmptyLava)
                };
                if !self
                    .exchange_bucket(
                        world,
                        slot_id,
                        &stack,
                        target,
                        target_state.id,
                        fluid_state,
                        Item::BUCKET,
                    )
                    .await
                {
                    return Ok(());
                }
                world
                    .play_block_sound(sound, SoundCategory::Blocks, target)
                    .await;
                return Ok(());
            }
        }
        if stack.item.id == Item::POWDER_SNOW_BUCKET.id
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
            && stack
                .patch
                .added
                .iter()
                .all(|(k, _)| !matches!(k, 47..=49 | 62))
        {
            let target = if world
                .get_block_state(&location)
                .await
                .is_ok_and(|s| s.replaceable)
            {
                location
            } else {
                location.offset(face.to_offset())
            };
            if (-64..320).contains(&target.0.y)
                && world.worldborder.lock().await.contains_block(&target)
                && let Ok(target_state) = world.get_block_state(&target).await
                && (target_state.air || target_state.replaceable)
                && self
                    .exchange_bucket(
                        world,
                        slot_id,
                        &stack,
                        target,
                        target_state.id,
                        Block::POWDER_SNOW.default_state_id,
                        Item::BUCKET,
                    )
                    .await
            {
                world
                    .play_block_sound(
                        Sound::ItemBucketEmptyPowderSnow,
                        SoundCategory::Blocks,
                        target,
                    )
                    .await;
                return Ok(());
            }
        }
        if let Some(aquatic_name) = stack
            .item
            .registry_key
            .strip_suffix("_bucket")
            .filter(|n| mob::spawn_data::aquatic(n))
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
        {
            let target = if world
                .get_block_state(&location)
                .await
                .is_ok_and(|s| s.replaceable)
            {
                location
            } else {
                location.offset(face.to_offset())
            };
            if (-64..320).contains(&target.0.y)
                && world.worldborder.lock().await.contains_block(&target)
                && let Ok(target_state) = world.get_block_state(&target).await
                && (target_state.air || target_state.replaceable || target_state.is_liquid)
                && let Some(kind) = EntityType::from_name(aquatic_name)
            {
                let center = Vector3::new(
                    f64::from(target.0.x) + 0.5,
                    f64::from(target.0.y),
                    f64::from(target.0.z) + 0.5,
                );
                let Some(spawned) =
                    mob::spawn_data::from_item(world, kind, center, &stack, true).await
                else {
                    return Ok(());
                };
                let yaw = wrap_degrees(rand::random::<f32>() * 360.0) % 360.0;
                spawned.get_entity().set_rotation(yaw, 0.0);
                let Some(paid) = self.debit_one(slot_id, &stack, None).await else {
                    return Ok(());
                };
                if !world
                    .place_aquatic_bucket(&target, target_state.id, spawned)
                    .await
                {
                    if paid {
                        self.refund_placement(slot_id, &stack).await;
                    }
                    return Ok(());
                }
                if paid {
                    let empty = ItemStack::new(1, Item::BUCKET);
                    let mut inv = self.inventory.lock().await;
                    if inv.get_slot(slot_id).is_ok_and(|s| s.is_none()) {
                        self.update_single_slot(&mut inv, slot_id, empty).await;
                    } else if let Ok(Some(existing)) = inv.get_slot(slot_id)
                        && *existing == empty
                        && existing.item_count < existing.item.components.max_stack_size
                    {
                        existing.item_count += 1;
                        self.sync_inventory_slot(&mut inv, slot_id).await;
                    } else {
                        drop(inv);
                        self.return_stack(empty).await;
                    }
                }
                let sound = match aquatic_name {
                    "axolotl" => Sound::ItemBucketEmptyAxolotl,
                    "tadpole" => Sound::ItemBucketEmptyTadpole,
                    _ => Sound::ItemBucketEmptyFish,
                };
                world
                    .play_block_sound(sound, SoundCategory::Blocks, target)
                    .await;
                return Ok(());
            }
        }
        if stack.item.id == Item::BUCKET.id
            && matches!(
                self.gamemode.load(),
                GameMode::Survival | GameMode::Creative
            )
        {
            for candidate in [location, location.offset(face.to_offset())] {
                if let Ok((b, s)) = world.get_block_and_block_state(&candidate).await {
                    if crate::block::fixtures::prop(&b, s.id, "waterlogged") == "true" {
                        let dry =
                            crate::block::fixtures::state(&b, s.id, &[("waterlogged", "false")]);
                        if world.worldborder.lock().await.contains_block(&candidate)
                            && self
                                .exchange_bucket(
                                    world,
                                    slot_id,
                                    &stack,
                                    candidate,
                                    s.id,
                                    dry,
                                    Item::WATER_BUCKET,
                                )
                                .await
                        {
                            world
                                .play_block_sound(
                                    Sound::ItemBucketFill,
                                    SoundCategory::Blocks,
                                    candidate,
                                )
                                .await;
                            return Ok(());
                        }
                    }
                    let picked = if b.id == Block::WATER.id && s.id == Block::WATER.default_state_id
                    {
                        Some((Item::WATER_BUCKET, Sound::ItemBucketFill))
                    } else if b.id == Block::LAVA.id && s.id == Block::LAVA.default_state_id {
                        Some((Item::LAVA_BUCKET, Sound::ItemBucketFillLava))
                    } else if b.id == Block::POWDER_SNOW.id
                        && s.id == Block::POWDER_SNOW.default_state_id
                    {
                        Some((Item::POWDER_SNOW_BUCKET, Sound::ItemBucketFillPowderSnow))
                    } else {
                        None
                    };
                    if let Some((filled, sound)) = picked
                        && world.worldborder.lock().await.contains_block(&candidate)
                        && self
                            .exchange_bucket(
                                world,
                                slot_id,
                                &stack,
                                candidate,
                                s.id,
                                Block::AIR.default_state_id,
                                filled,
                            )
                            .await
                    {
                        world
                            .play_block_sound(sound, SoundCategory::Blocks, candidate)
                            .await;
                        return Ok(());
                    }
                }
            }
        }
        if crate::entity::riding::vehicle(stack.item.registry_key) {
            self.place_vehicle(slot_id, &stack, Some(location)).await;
            return Ok(());
        }
        if stack.item.id == Item::END_CRYSTAL.id {
            self.place_crystal(location, slot_id, &stack).await;
            return Ok(());
        }
        if stack.item.registry_key == "painting" {
            self.place_painting(location, face, slot_id, &stack).await;
            return Ok(());
        }
        if crate::entity::animals::frame(stack.item.registry_key) {
            self.place_frame(location, face, slot_id, &stack).await;
            return Ok(());
        }
        if stack.item.id == Item::ARMOR_STAND.id {
            let pos = location.offset(face.to_offset());
            for p in [pos, pos.up()] {
                if !world
                    .get_block_and_block_state(&p)
                    .await
                    .is_ok_and(|(_, s)| s.replaceable)
                {
                    return Ok(());
                }
            }
            if self.gamemode.load() != GameMode::Adventure
                && let Some(paid) = self.debit_one(slot_id, &stack, None).await
            {
                let stand = mob::from_type(
                    EntityType::ARMOR_STAND,
                    pos.0.to_f64().add_raw(0.5, 0., 0.5),
                    world,
                )
                .await;
                stand
                    .get_entity()
                    .set_rotation(entity.yaw.load() + 180., 0.);
                if !world.spawn_entity(stand).await && paid {
                    self.refund_placement(slot_id, &stack).await;
                }
            }
            return Ok(());
        }
        // Check if the item is a block, because not every item can be placed :D
        if let Some(block) = get_block_by_item(stack.item.id) {
            self.run_is_block_place(
                block.clone(),
                server,
                use_item_on,
                location,
                &face,
                slot_id,
                &stack,
            )
            .await?;
        } else if let Some(entity) = entity_from_egg(stack.item.id)
            && self.gamemode.load() != GameMode::Adventure
            && let Some(paid) = self.debit_one(slot_id, &stack, None).await
            && !self
                .spawn_entity_from_egg(entity, location, &face, &stack)
                .await
            && paid
        {
            self.refund_placement(slot_id, &stack).await;
        }

        Ok(())
    }

    pub async fn handle_sign_update(&self, sign_data: SUpdateSign) {
        let world = &self.living_entity.entity.world.read().await.clone();
        let Ok(block) = world.get_block(&sign_data.location).await else {
            return;
        };
        if !block.name.ends_with("_sign")
            || !self.can_interact_with_block_at(&sign_data.location, 1.0)
        {
            return;
        }
        if self.gamemode.load() == GameMode::Spectator {
            return;
        }
        world
            .store_sign(sign_data, block.name.ends_with("_hanging_sign"))
            .await;
    }

    pub async fn handle_use_item(&self, _use_item: &SUseItem, server: &Server) {
        if !self.has_client_loaded() {
            return;
        }
        self.update_sequence(_use_item.sequence.0);
        if self.gamemode.load() == GameMode::Spectator {
            return;
        }
        if self.open_container.load().is_some()
            || !_use_item.pitch.is_finite()
            || !_use_item.yaw.is_finite()
        {
            return;
        }
        self.living_entity.entity.set_rotation(
            wrap_degrees(_use_item.yaw),
            _use_item.pitch.clamp(-90., 90.),
        );
        if self.eating.lock().await.is_some() {
            return;
        }
        if let Some((slot, held)) = self.hand_stack(_use_item.hand.0).await {
            if let Some((group, _)) = crate::entity::components::cooldown(&held, 0)
                && self.on_item_cooldown(group).await
            {
                return;
            }
            if matches!(held.item.registry_key, "goat_horn" | "spyglass") {
                self.hold_tool(slot, &held, None).await;
                return;
            }
            if held.item.id == Item::WRITTEN_BOOK.id
                && held.patch.added.iter().any(|(id, _)| *id == 44)
            {
                self.client
                    .enqueue_packet(&pumpkin_protocol::client::play::inventory::CBook(
                        _use_item.hand,
                    ))
                    .await;
                return;
            }
            if matches!(
                held.item.registry_key,
                "egg" | "fire_charge" | "ender_pearl" | "snowball" | "wind_charge"
            ) {
                let cd = match held.item.registry_key {
                    "ender_pearl" => 20,
                    "wind_charge" => 10,
                    _ => 4,
                };
                if !self.begin_stack_cooldown(&held, cd).await {
                    return;
                }
                self.toss(slot, &held).await;
                return;
            }
            if held.item.registry_key.ends_with("bundle") {
                self.empty_bundle_slot(slot, held).await;
                return;
            }
            if crate::entity::riding::boat(held.item.registry_key) {
                self.place_vehicle(slot, &held, None).await;
                return;
            }
            if held.item.id == Item::MAP.id {
                self.new_map(slot, &held).await;
                return;
            }
            if matches!(
                held.item.registry_key,
                "carrot_on_a_stick" | "warped_fungus_on_a_stick"
            ) && self.boost_steerable(slot, &held).await
            {
                return;
            }
            if held.item.id == Item::FISHING_ROD.id {
                self.fish(slot, &held).await;
                return;
            }
            if matches!(held.item.registry_key, "bow" | "crossbow" | "trident") {
                self.draw(slot, held).await;
                return;
            }
            if matches!(
                held.item.registry_key,
                "splash_potion" | "lingering_potion" | "experience_bottle"
            ) {
                self.throw_potion(slot, held).await;
                return;
            }
            if self.start_eating(slot, &held).await {
                return;
            }
            if held.item.id == Item::SHIELD.id {
                self.start_blocking(slot).await;
                return;
            }
            if held.item.id == Item::FIREWORK_ROCKET.id {
                self.launch_firework(_use_item.hand.0, None).await;
                return;
            }
            if held.item.id == Item::ELYTRA.id {
                let mut inv = self.inventory.lock().await;
                let chest = pumpkin_inventory::player::SLOT_CHEST;
                let can_swap = inv.get_slot(slot).ok().and_then(|s| s.as_ref()) == Some(&held)
                    && (self.gamemode.load() == GameMode::Creative
                        || inv
                            .get_slot(chest)
                            .ok()
                            .and_then(|s| s.as_ref())
                            .is_none_or(|s| {
                                crate::entity::enchanting::level(s, "binding_curse") == 0
                            }));
                if can_swap && let Ok(chest_slot) = inv.get_slot(chest) {
                    let old = chest_slot.replace(held);
                    if let Ok(hand_slot) = inv.get_slot(slot) {
                        *hand_slot = old;
                    }
                }
                drop(inv);
                self.send_inventory().await;
                return;
            }
            server.item_registry.on_use(&held.item, self).await;
        }
    }

    pub async fn handle_set_held_item(&self, held: SSetHeldItem) {
        let slot = held.slot;
        if !(0..=8).contains(&slot) {
            self.kick(TextComponent::text("Invalid held slot")).await;
            return;
        }
        let mut inv = self.inventory().lock().await;
        let previous = inv.get_selected_slot();
        inv.set_selected(slot as usize);
        let changed = previous != inv.get_selected_slot();
        let empty = &ItemStack::new(0, Item::AIR);
        let stack = inv.held_item().unwrap_or(empty);
        let equipment = &[(EquipmentSlot::MainHand, stack.clone())];
        drop(inv);
        if changed
            && !self
                .survival
                .blocking_offhand
                .load(std::sync::atomic::Ordering::Relaxed)
        {
            self.stop_blocking().await;
        }
        self.living_entity.send_equipment_changes(equipment).await;
    }

    pub async fn handle_set_creative_slot(
        &self,
        packet: SSetCreativeSlot,
    ) -> Result<(), InventoryError> {
        if self.gamemode.load() != GameMode::Creative {
            return Err(InventoryError::PermissionError);
        }
        let valid_slot = packet.slot >= 0 && packet.slot as usize <= SLOT_OFFHAND;
        // TODO: Handle error
        let Ok(item_stack) = packet.clicked_item.to_stack() else {
            return Ok(());
        };
        if valid_slot {
            self.inventory()
                .lock()
                .await
                .set_slot(packet.slot as usize, item_stack, true)?;
        } else if let Some(item_stack) = item_stack {
            // Item drop
            self.drop_inventory_stack(item_stack).await;
        };
        Ok(())
    }

    pub async fn handle_chunk_batch(&self, packet: SChunkBatch) {
        let mut chunk_manager = self.chunk_manager.lock().await;
        chunk_manager.handle_acknowledge(packet.chunks_per_tick);
        log::trace!(
            "Client {} requested {} chunks per tick",
            self.client.id,
            packet.chunks_per_tick
        );
    }

    // A workstation preview is derived from its inputs. Never save or return it as an item.
    pub(crate) async fn returnable_inputs(
        view: &pumpkin_inventory::OpenContainer,
    ) -> Vec<ItemStack> {
        let temporary = view.get_block().is_some_and(|b| {
            matches!(
                b.name,
                "enchanting_table"
                    | "crafting_table"
                    | "anvil"
                    | "chipped_anvil"
                    | "damaged_anvil"
                    | "grindstone"
                    | "loom"
                    | "stonecutter"
                    | "lectern"
                    | "beacon"
                    | "smithing_table"
                    | "cartography_table"
            )
        });
        if !temporary
            && *view.contents().lock().await.window_type()
                != pumpkin_data::screen::WindowType::Merchant
        {
            return Vec::new();
        }
        let mut stacks = view.snapshot_slots().await;
        if view.get_block().is_some_and(|b| {
            matches!(
                b.name,
                "smithing_table"
                    | "cartography_table"
                    | "anvil"
                    | "chipped_anvil"
                    | "damaged_anvil"
                    | "grindstone"
                    | "loom"
                    | "stonecutter"
                    | "lectern"
            )
        }) || view.get_block().is_none()
        {
            stacks.pop();
        }
        if view.get_block().is_some_and(|b| b.name == "crafting_table") && !stacks.is_empty() {
            stacks.remove(0);
        }
        stacks.into_iter().flatten().collect()
    }

    pub(crate) async fn checkpoint_items(&self) -> Vec<ItemStack> {
        let mut items: Vec<_> = self.carried_item.lock().await.clone().into_iter().collect();
        items.extend(self.recovered_inputs.lock().await.iter().cloned());
        if let Some(id) = self.open_container.load() {
            let world = self.world().await;
            let views = world.open_containers.read().await;
            if let Some(view) = views.get(&id) {
                items.extend(Self::returnable_inputs(view).await);
            }
        }
        items
    }

    pub(crate) async fn finish_menu(&self, server: &Server) {
        server.drag_handler.cancel(self.entity_id()).await;
        self.bundle_selection
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.menus.clear().await;
        let cursor = self.carried_item.lock().await.take();
        if let Some(item) = cursor {
            self.return_stack(item).await;
        }
        let inputs = {
            let mut inv = self.inventory.lock().await;
            if let Ok(slot0) = inv.get_slot(0) {
                *slot0 = None;
            }
            (1..=4)
                .filter_map(|i| inv.get_slot(i).ok()?.take())
                .collect::<Vec<_>>()
        };
        for item in inputs {
            self.return_stack(item).await;
        }
        let open_container = self.open_container.load();
        if let Some(id) = open_container {
            let menu_world = self.world().await;
            let mut open_containers = menu_world.open_containers.write().await;
            if let Some(container) = open_containers.get_mut(&id) {
                // If the container contains both a location and a type, run the `on_close` `block_manager` handler
                if let Some(pos) = container.get_location() {
                    if let Some(block) = container.get_block() {
                        server
                            .block_registry
                            .close(&block, self, pos, server, container) //block, self, location, server)
                            .await;
                    }
                }
                // Remove the player from the container
                container.remove_player(self.entity_id());
            }
            let block = open_containers.get(&id).and_then(|c| c.get_block());
            let lid = open_containers
                .get(&id)
                .and_then(|view| Some((view.get_location()?, view.get_block()?, view.second)));
            let temporary = block.is_none()
                || block.is_some_and(|b| {
                    matches!(
                        b.name,
                        "ender_chest"
                            | "enchanting_table"
                            | "crafting_table"
                            | "anvil"
                            | "chipped_anvil"
                            | "damaged_anvil"
                            | "grindstone"
                            | "loom"
                            | "stonecutter"
                            | "lectern"
                            | "beacon"
                            | "smithing_table"
                            | "cartography_table"
                    )
                });
            let view = if temporary {
                open_containers.remove(&id)
            } else {
                None
            };
            drop(open_containers);
            self.open_container.store(None);
            if let Some((first, b, second)) = lid {
                let world = self.world().await;
                world.sync_storage_lid(first, &b, second, false).await;
                if b.name == "trapped_chest" {
                    for at in [Some(first), second].into_iter().flatten() {
                        world.update_neighbors(&at, None).await;
                    }
                }
            }
            if let Some(view) = view {
                for stack in Self::returnable_inputs(&view).await {
                    self.return_stack(stack).await;
                }
            }
        }
    }

    pub async fn handle_command_suggestion(
        self: &Arc<Self>,
        packet: SCommandSuggestion,
        server: &Arc<Server>,
    ) {
        let mut src = CommandSender::Player(self.clone());
        let Some(cmd) = &packet.command.get(1..) else {
            return;
        };

        let Some((last_word_start, _)) = cmd.char_indices().rfind(|(_, c)| c.is_whitespace())
        else {
            return;
        };

        let suggestions =
            crate::command::dispatcher::CommandDispatcher::suggest(&mut src, server, cmd).await;

        let response = CCommandSuggestions::new(
            packet.id,
            (last_word_start + 2).into(),
            (cmd.len() - last_word_start - 1).into(),
            suggestions,
        );

        self.client.enqueue_packet(&response).await;
    }

    async fn spawn_entity_from_egg(
        &self,
        entity_type: EntityType,
        location: BlockPos,
        face: &BlockDirection,
        stack: &ItemStack,
    ) -> bool {
        let world_pos = BlockPos(location.0 + face.to_offset());
        if !(-64..320).contains(&world_pos.0.y) {
            return false;
        }
        let world = self.world().await;
        if !world.worldborder.lock().await.contains_block(&world_pos) {
            return false;
        }
        // Align the position like Vanilla does
        let pos = Vector3::new(
            f64::from(world_pos.0.x) + 0.5,
            f64::from(world_pos.0.y),
            f64::from(world_pos.0.z) + 0.5,
        );
        // Create rotation like Vanilla
        let yaw = wrap_degrees(rand::random::<f32>() * 360.0) % 360.0;

        // Create a new mob and UUID based on the spawn egg id and validated item NBT
        let Some(kind) = EntityType::from_raw(entity_type.id) else {
            return false;
        };
        let Some(mob) = mob::spawn_data::from_item(&world, kind, pos, stack, false).await else {
            return false;
        };

        // Set the rotation
        mob.get_entity().set_rotation(yaw, 0.0);

        // Broadcast the new mob to all players
        world.spawn_entity(mob).await
    }

    pub(crate) fn get_player_direction(&self) -> HorizontalFacing {
        let adjusted_yaw = (self.living_entity.entity.yaw.load() % 360.0 + 360.0) % 360.0; // Normalize yaw to [0, 360)

        match adjusted_yaw {
            0.0..45.0 | 315.0..360.0 => HorizontalFacing::South,
            45.0..135.0 => HorizontalFacing::West,
            135.0..225.0 => HorizontalFacing::North,
            225.0..315.0 => HorizontalFacing::East,
            _ => HorizontalFacing::South, // Default case, should not occur
        }
    }

    const WORLD_LOWEST_Y: i8 = -64;
    const WORLD_MAX_Y: u16 = 320;

    #[allow(clippy::too_many_lines)]
    async fn run_is_block_place(
        &self,
        block: Block,
        server: &Server,
        use_item_on: SUseItemOn,
        location: BlockPos,
        face: &BlockDirection,
        slot_id: usize,
        stack: &ItemStack,
    ) -> Result<(), Box<dyn PumpkinError>> {
        let entity = &self.living_entity.entity;
        let world = &entity.world.read().await.clone();

        let clicked_block_pos = BlockPos(location.0);
        let clicked_block_state = world.get_block_state(&clicked_block_pos).await?;

        // Check if the block is under the world
        if location.0.y + face.to_offset().y < i32::from(Self::WORLD_LOWEST_Y) {
            return Err(BlockPlacingError::BlockOutOfWorld.into());
        }

        // Check the world's max build height
        if location.0.y + face.to_offset().y >= i32::from(Self::WORLD_MAX_Y) {
            self.send_system_message_raw(
                &TextComponent::translate(
                    "build.tooHigh",
                    vec![TextComponent::text((Self::WORLD_MAX_Y - 1).to_string())],
                )
                .color_named(NamedColor::Red),
                true,
            )
            .await;
            return Err(BlockPlacingError::BlockOutOfWorld.into());
        }

        match self.gamemode.load() {
            GameMode::Spectator | GameMode::Adventure => {
                return Err(BlockPlacingError::InvalidGamemode.into());
            }
            _ => {}
        }

        let Some(block) =
            crate::block::fixtures::direction::mounted_block(block, stack.item.registry_key, *face)
        else {
            return Ok(());
        };
        let final_block_pos = location.offset(face.to_offset());
        let final_face = &face.opposite();
        let current = world.get_block_state(&final_block_pos).await?;
        if !current.replaceable {
            return Ok(());
        }

        let new_state = server
            .block_registry
            .on_place(
                server,
                world,
                &block,
                final_face,
                &final_block_pos,
                &use_item_on,
                &self.get_player_direction(),
                !clicked_block_state.replaceable,
            )
            .await;

        let new_state = if block.name == "cocoa" {
            if matches!(face, BlockDirection::Up | BlockDirection::Down)
                || !world
                    .get_block(&location)
                    .await
                    .is_ok_and(|b| crate::block::blocks::crops::cocoa_support(&b))
            {
                return Ok(());
            }
            crate::block::fixtures::state(
                &block,
                new_state,
                &[("facing", &format!("{final_face:?}").to_lowercase())],
            )
        } else {
            new_state
        };
        use pumpkin_world::block::HorizontalFacingExt;
        let dir = self.get_player_direction().to_block_direction();
        let Some((new_state, extra)) = crate::block::fixtures::placement(
            world,
            &block,
            new_state,
            final_block_pos,
            crate::block::fixtures::PlacementDirection {
                look: dir,
                face: *face,
                yaw: entity.yaw.load(),
                pitch: entity.pitch.load(),
                hit: use_item_on.cursor_pos,
                sneaking: entity.sneaking.load(std::sync::atomic::Ordering::Relaxed),
                water_source: current.id == Block::WATER.default_state_id,
            },
        )
        .await
        else {
            return Ok(());
        };
        // At this point, we must have the new block state.
        let shapes = collision_shapes(new_state).unwrap_or_default();
        let intersects = !shapes.is_empty()
            && world
                .nearby_player_list(location.0.to_f64(), 3.0)
                .await
                .iter()
                .any(|player| {
                    let player_box = player.living_entity.entity.bounding_box.load();
                    shapes.iter().any(|shape| {
                        let block_box = BoundingBox::from_block_raw(&final_block_pos)
                            .offset(BoundingBox::new_array(shape.min, shape.max));
                        player_box.intersects(&block_box)
                    })
                });
        if !intersects
            && server
                .block_registry
                .can_place_at(world, &block, &final_block_pos)
                .await
        {
            let Some((new_state, mut contents)) =
                crate::block::interactive::Contents::placed(block.name, new_state, stack)
            else {
                return Ok(());
            };
            let is_shulker = block.name.ends_with("shulker_box");
            let has_inventory = crate::block::storage::container_slot_limit(block.name).is_some();
            if let Some(limit) = crate::block::storage::container_slot_limit(block.name)
                && stack.patch.added.iter().any(|(id, _)| *id == 62)
            {
                let Some(items) = crate::net::workstations::unpack(stack, 62, limit) else {
                    return Ok(());
                };
                if is_shulker
                    && items
                        .iter()
                        .flatten()
                        .any(|item| item.item.registry_key.ends_with("shulker_box"))
                {
                    return Ok(());
                }
                contents.stage_slots(items);
            }
            let reserved = contents.has_data() || is_shulker;
            if current.id == new_state {
                return Ok(());
            }
            let door = block.name.ends_with("_door");
            let extra = if door {
                if final_block_pos.0.y >= i32::from(Self::WORLD_MAX_Y) - 1 {
                    return Ok(());
                }
                Some((
                    final_block_pos.up(),
                    crate::block::fixtures::state(&block, new_state, &[("half", "upper")]),
                ))
            } else {
                extra
            };
            let paired = if let Some((other, next)) = extra {
                let old = world.get_block_state(&other).await?;
                if !old.replaceable || contents.has_data() {
                    return Ok(());
                }
                Some((other, old.id, next))
            } else {
                None
            };
            let Some(paid) = self.debit_one(slot_id, stack, None).await else {
                self.send_inventory().await;
                return Ok(());
            };
            let placed = if let Some((other, old, next)) = paired {
                world
                    .commit_block_group(
                        &std::collections::HashMap::from([
                            (final_block_pos, current.id),
                            (other, old),
                        ]),
                        &[(final_block_pos, new_state), (other, next)],
                        if door {
                            BlockFlags::NOTIFY_ALL | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK
                        } else {
                            BlockFlags::NOTIFY_ALL
                        },
                    )
                    .await
            } else if contents.has_data() {
                world
                    .place_with_contents(&final_block_pos, new_state, current.id, contents)
                    .await
            } else {
                world
                    .replace_block_state(
                        &final_block_pos,
                        current.id,
                        new_state,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
            };
            if !placed {
                if paid {
                    self.refund_placement(slot_id, stack).await;
                }
                return Ok(());
            }
            if block.name == "decorated_pot" {
                world.show_pot(final_block_pos).await;
            }
            if block.name == "spawner"
                && let Some(kind) = crate::block::spawner::placed_kind(stack)
            {
                world.configure_spawner(final_block_pos, kind).await;
            }

            if has_inventory
                && (reserved || matches!(block.name, "hopper" | "chest" | "trapped_chest"))
            {
                world.ensure_storage(final_block_pos, &block).await;
                if reserved {
                    world.update_neighbors(&final_block_pos, None).await;
                }
            }
            self.advancement_event("placed_block", block.name).await;
            self.send_sign_packet(block, final_block_pos).await;
        }
        Ok(())
    }

    /// Checks if the block placed was a sign, then opens a dialog.
    async fn send_sign_packet(&self, block: Block, block_position: BlockPos) {
        if block.states.iter().any(|state| {
            state.get_state().block_entity_type == Some(block_entity!("sign"))
                || state.get_state().block_entity_type == Some(block_entity!("hanging_sign"))
        }) {
            self.client
                .enqueue_packet(&COpenSignEditor::new(block_position, true))
                .await;
        }
    }
}

fn campfire(block: &Block, state: u16, on: bool) -> Option<u16> {
    let mut props = block.properties(state)?.to_props();
    let (_, lit) = props
        .iter_mut()
        .find(|(k, v)| k == "lit" && (v == "true") != on)?;
    *lit = on.to_string();
    Some(block.from_properties(props)?.to_state_id(block))
}
