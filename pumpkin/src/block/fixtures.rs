use crate::{
    entity::player::Player,
    server::Server,
    world::{BlockFlags, World},
};
use pumpkin_data::{
    block::Block,
    entity::EntityPose,
    item::Item,
    sound::{Sound, SoundCategory},
};
use pumpkin_macros::block_entity;
use pumpkin_protocol::{
    client::play::{CBlockAction, CBlockEntityData, MetaDataType, Metadata},
    codec::var_int::VarInt,
    server::play::SUpdateSign,
};
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector3::Vector3},
    text::TextComponent,
};
use pumpkin_world::{block::BlockDirection as D, item::ItemStack};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs, io,
    path::Path,
    sync::{Arc, atomic::Ordering::Relaxed},
};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Board {
    x: i32,
    y: i32,
    z: i32,
    id: String,
    front_text: Face,
    back_text: Face,
}
#[derive(Clone, Serialize, Deserialize)]
struct Face {
    messages: Vec<String>,
    color: String,
    has_glowing_text: u8,
}
impl Default for Face {
    fn default() -> Self {
        Self {
            messages: vec![String::from("\"\""); 4],
            color: "black".into(),
            has_glowing_text: 0,
        }
    }
}
pub type Signs = HashMap<BlockPos, Board>;
pub fn load_signs(path: &Path) -> io::Result<Signs> {
    let file = path.join("pumpkin-signs.json");
    if !file.try_exists()? {
        return Ok(Signs::new());
    }
    let boards: Vec<Board> = serde_json::from_slice(&fs::read(file)?)?;
    Ok(boards
        .into_iter()
        .map(|b| (BlockPos::new(b.x, b.y, b.z), b))
        .collect())
}
impl Board {
    fn packet(&self) -> CBlockEntityData {
        let mut buf = vec![];
        pumpkin_nbt::serializer::to_bytes_unnamed(self, &mut buf).expect("sign data");
        let kind = if self.id.ends_with("hanging_sign") {
            block_entity!("hanging_sign")
        } else {
            block_entity!("sign")
        };
        CBlockEntityData::new(
            BlockPos::new(self.x, self.y, self.z),
            VarInt(kind as i32),
            buf.into_boxed_slice(),
        )
    }
}
pub(crate) fn contains_water(block: &Block, id: u16) -> bool {
    matches!(
        block.name,
        "water" | "bubble_column" | "kelp" | "kelp_plant" | "seagrass" | "tall_seagrass"
    ) || (!matches!(block.name, "air" | "void_air" | "cave_air")
        && prop(block, id, "waterlogged") == "true")
}

#[inline]
pub fn prop(b: &Block, id: u16, key: &str) -> &'static str {
    b.property_value(id, key).unwrap_or_default()
}

#[inline]
pub fn state(b: &Block, id: u16, values: &[(&str, &str)]) -> u16 {
    b.with_property_values(id, values).unwrap_or(id)
}

pub fn dir(s: &str) -> D {
    match s {
        "north" => D::North,
        "south" => D::South,
        "east" => D::East,
        "west" => D::West,
        "up" => D::Up,
        _ => D::Down,
    }
}
pub(crate) fn facing(d: D) -> &'static str {
    match d {
        D::North => "north",
        D::South => "south",
        D::West => "west",
        D::East => "east",
        D::Down => "down",
        D::Up => "up",
    }
}
pub fn other_half(b: &Block, id: u16, pos: BlockPos) -> Option<BlockPos> {
    let mut d = dir(&prop(b, id, "facing"));
    if prop(b, id, "part") == "head" {
        d = d.opposite();
    }
    Some(pos.offset(d.to_offset()))
}
pub(crate) mod direction;

pub struct PlacementDirection {
    pub look: D,
    pub face: D,
    pub yaw: f32,
    pub pitch: f32,
    pub hit: Vector3<f32>,
    pub sneaking: bool,
    pub water_source: bool,
}

pub async fn placement(
    w: &Arc<World>,
    b: &Block,
    id: u16,
    pos: BlockPos,
    direction: PlacementDirection,
) -> Option<(u16, Option<(BlockPos, u16)>)> {
    let PlacementDirection {
        look,
        face,
        yaw,
        pitch,
        hit,
        sneaking,
        water_source,
    } = direction;
    let vertical = matches!(face, D::Up | D::Down);
    let half = if face == D::Down || (!vertical && hit.y > 0.5) {
        "top"
    } else {
        "bottom"
    };
    let front = facing(look.opposite());
    let mut result = id;
    let mut other = None;
    match b.name {
        n if n.ends_with("_door") => {
            let hinge = direction::hinge(w, b, pos, look, hit.x, hit.z).await;
            result = state(b, id, &[("facing", &facing(look)), ("hinge", hinge)]);
        }
        "crafter" | "jigsaw" => {
            let front = if b.name == "jigsaw" {
                face
            } else {
                direction::nearest(look, yaw, pitch).opposite()
            };
            let top = if front.is_horizontal() {
                D::Up
            } else if b.name == "jigsaw" || front == D::Down {
                look.opposite()
            } else {
                look
            };
            result = state(
                b,
                id,
                &[("orientation", &format!("{}_{}", facing(front), facing(top)))],
            );
        }
        "vine" | "glow_lichen" | "resin_clump" => {
            if b.name == "vine" && face == D::Up {
                return None;
            }
            result = state(b, id, &[(&facing(face.opposite()), "true")]);
        }
        n if n.ends_with("rail") => {
            let shape = if matches!(look, D::East | D::West) {
                "east_west"
            } else {
                "north_south"
            };
            result = state(b, id, &[("shape", shape)]);
        }
        // The anvil model's long axis runs across its facing direction.
        "anvil" | "chipped_anvil" | "damaged_anvil" => {
            result = state(b, id, &[("facing", &facing(look.rotate_clockwise()))])
        }
        "grindstone" => {
            let mount = match face {
                D::Up => "floor",
                D::Down => "ceiling",
                _ => "wall",
            };
            result = state(
                b,
                id,
                &[
                    ("face", mount),
                    ("facing", &facing(if vertical { look } else { face })),
                ],
            );
        }
        "barrel"
        | "piston"
        | "sticky_piston"
        | "dispenser"
        | "dropper"
        | "observer"
        | "command_block"
        | "chain_command_block"
        | "repeating_command_block" => {
            let nearest = direction::nearest(look, yaw, pitch);
            let d = if b.name == "observer" {
                nearest
            } else {
                nearest.opposite()
            };
            result = state(b, id, &[("facing", &facing(d))]);
        }
        "campfire" | "soul_campfire" | "calibrated_sculk_sensor" => {
            result = state(b, id, &[("facing", &facing(look))])
        }
        "carved_pumpkin" | "jack_o_lantern" | "chiseled_bookshelf" | "end_portal_frame"
        | "pink_petals" | "big_dripleaf" | "small_dripleaf" | "vault" => {
            result = state(b, id, &[("facing", &front)])
        }
        n if n.ends_with("_glazed_terracotta") => result = state(b, id, &[("facing", &front)]),
        "ladder" | "tripwire_hook" if vertical => {
            let mut support = None;
            for d in [
                look,
                look.rotate_clockwise(),
                look.rotate_clockwise().opposite(),
                look.opposite(),
            ] {
                if let Some(id) =
                    crate::entity::ai::path::loaded_state(w, pos.offset(d.to_offset())).await
                    && let Some(other) = Block::from_state_id(id)
                    && direction::sturdy_neighbor(&other, id, d)
                {
                    support = Some(d.opposite());
                    break;
                }
            }
            result = state(b, id, &[("facing", &facing(support?))]);
        }
        "ladder" | "tripwire_hook" if !vertical => {
            result = state(b, id, &[("facing", &facing(face))])
        }
        "lightning_rod"
        | "amethyst_cluster"
        | "large_amethyst_bud"
        | "medium_amethyst_bud"
        | "small_amethyst_bud" => result = state(b, id, &[("facing", &facing(face))]),
        "end_rod" => {
            let source = pos.offset(face.opposite().to_offset());
            let reverse = w
                .get_block_and_block_state(&source)
                .await
                .is_ok_and(|(support, old)| {
                    support.id == b.id && prop(b, old.id, "facing") == facing(face)
                });
            result = state(
                b,
                id,
                &[(
                    "facing",
                    &facing(if reverse { face.opposite() } else { face }),
                )],
            );
        }
        "chain"
        | "hay_block"
        | "bone_block"
        | "basalt"
        | "polished_basalt"
        | "quartz_pillar"
        | "purpur_pillar"
        | "deepslate"
        | "infested_deepslate"
        | "muddy_mangrove_roots"
        | "creaking_heart"
        | "bamboo_block"
        | "stripped_bamboo_block"
        | "warped_stem"
        | "stripped_warped_stem"
        | "warped_hyphae"
        | "stripped_warped_hyphae"
        | "crimson_stem"
        | "stripped_crimson_stem"
        | "crimson_hyphae"
        | "stripped_crimson_hyphae"
        | "ochre_froglight"
        | "verdant_froglight"
        | "pearlescent_froglight" => {
            let axis = match face {
                D::East | D::West => "x",
                D::North | D::South => "z",
                _ => "y",
            };
            result = state(b, id, &[("axis", axis)]);
        }
        n if n.ends_with("_stairs") => {
            result = state(b, id, &[("facing", &facing(look)), ("half", half)])
        }
        n if n.ends_with("_slab") => result = state(b, id, &[("type", half)]),
        n if n.ends_with("_trapdoor") => {
            let d = if vertical { look.opposite() } else { face };
            result = state(b, id, &[("facing", &facing(d)), ("half", half)]);
        }
        n if n.ends_with("_wall_hanging_sign") => {
            let d = if look == face || look == face.opposite() {
                face.rotate_clockwise()
            } else {
                look.opposite()
            };
            result = state(b, id, &[("facing", &facing(d))]);
        }
        n if n.ends_with("_wall_sign")
            || n.ends_with("_wall_banner")
            || n.ends_with("_wall_skull")
            || n.ends_with("_wall_head")
            || n.ends_with("_coral_wall_fan") =>
        {
            result = state(b, id, &[("facing", &facing(face))]);
        }
        n if n.ends_with("_sign")
            || n.ends_with("_banner")
            || n.ends_with("_head")
            || n.ends_with("_skull") =>
        {
            let mut rotation = ((yaw.rem_euclid(360.) / 22.5 + 0.5).floor() as i32 + 8) % 16;
            if n.ends_with("_hanging_sign") {
                let attached = sneaking
                    || w.get_block_state(&pos.up())
                        .await
                        .is_ok_and(|s| !s.collision_shapes.is_empty() && !direction::full(s.id));
                if !attached {
                    rotation = match look.opposite() {
                        D::South => 0,
                        D::West => 4,
                        D::North => 8,
                        _ => 12,
                    };
                }
                result = state(
                    b,
                    id,
                    &[("attached", if attached { "true" } else { "false" })],
                );
            }
            result = state(b, result, &[("rotation", &rotation.to_string())]);
        }
        "pointed_dripstone" => {
            let down = face == D::Down;
            let support = if down { pos.up() } else { pos.down() };
            if !w
                .get_block_and_block_state(&support)
                .await
                .is_ok_and(|(b, s)| s.is_solid || b.name == "pointed_dripstone")
            {
                return None;
            }
            result = state(
                b,
                id,
                &[("vertical_direction", if down { "down" } else { "up" })],
            );
        }
        "lectern" | "bee_nest" | "beehive" | "decorated_pot" | "stonecutter" | "loom" => {
            result = state(b, id, &[("facing", &front)])
        }
        n if n.ends_with("shulker_box") => result = state(b, id, &[("facing", &facing(face))]),
        name if name.ends_with("_bed") => {
            let head = pos.offset(look.to_offset());
            if !w.get_block_state(&head).await.ok()?.replaceable {
                return None;
            }
            if w.nearby_player_list(head.0.to_f64(), 3.)
                .await
                .iter()
                .any(|p| {
                    p.living_entity.entity.bounding_box.load().intersects(
                        &pumpkin_util::math::boundingbox::BoundingBox::from_block(&head),
                    )
                })
            {
                return None;
            }
            result = state(b, id, &[("part", "foot"), ("facing", &facing(look))]);
            other = Some((head, state(b, result, &[("part", "head")])));
        }
        "hopper" => {
            let output = if face == D::Down {
                D::Down
            } else {
                face.opposite()
            };
            result = state(b, id, &[("facing", &facing(output))]);
        }
        "bell" => {
            let (attach, d) = match face {
                D::Up => ("floor", look),
                D::Down => ("ceiling", look),
                _ => {
                    let opposite_support =
                        crate::entity::ai::path::loaded_state(w, pos.offset(face.to_offset()))
                            .await
                            .is_some_and(direction::full);
                    (
                        if opposite_support {
                            "double_wall"
                        } else {
                            "single_wall"
                        },
                        face.opposite(),
                    )
                }
            };
            result = state(b, id, &[("attachment", attach), ("facing", &facing(d))]);
        }
        "chest" | "trapped_chest" | "ender_chest" | "furnace" | "blast_furnace" | "smoker" => {
            result = state(b, id, &[("facing", &front)])
        }
        _ => {}
    }
    if matches!(
        b.name,
        "conduit"
            | "lightning_rod"
            | "scaffolding"
            | "pointed_dripstone"
            | "decorated_pot"
            | "campfire"
            | "soul_campfire"
            | "chest"
            | "trapped_chest"
            | "ender_chest"
            | "ladder"
            | "chain"
            | "big_dripleaf"
            | "small_dripleaf"
            | "glow_lichen"
            | "resin_clump"
            | "amethyst_cluster"
            | "large_amethyst_bud"
            | "medium_amethyst_bud"
            | "small_amethyst_bud"
    ) || b.name.ends_with("_stairs")
        || b.name.ends_with("_trapdoor")
        || b.name.ends_with("_wall")
        || b.name.ends_with("glass_pane")
        || b.name == "iron_bars"
        || b.name.ends_with("_fence")
        || b.name.ends_with("_slab")
        || b.name.ends_with("_sign")
        || b.name.ends_with("rail")
        || b.name.ends_with("_coral_fan")
        || b.name.ends_with("_coral_wall_fan")
    {
        let wet = water_source;
        result = state(
            b,
            result,
            &[("waterlogged", if wet { "true" } else { "false" })],
        );
        if wet && b.name.ends_with("campfire") {
            result = state(b, result, &[("lit", "false")]);
        }
    }
    Some((direction::connected(w, b, result, pos).await, other))
}

impl World {
    pub async fn save_signs(&self) -> io::Result<()> {
        let world_path = self.level.root();
        let path = world_path.join("pumpkin-signs.json");
        let signs = self.signs.lock().await;
        if signs.is_empty() && !path.exists() {
            return Ok(());
        }
        let bytes = serde_json::to_vec(&signs.values().collect::<Vec<_>>())?;
        fs::create_dir_all(&world_path)?;
        pumpkin_world::data::write_bytes_atomic(&path, &bytes)
    }
    pub async fn store_sign(&self, s: SUpdateSign, hanging: bool) {
        let p = s.location;
        let packet = {
            let mut signs = self.signs.lock().await;
            let board = signs.entry(p).or_insert_with(|| Board {
                x: p.0.x,
                y: p.0.y,
                z: p.0.z,
                id: if hanging {
                    "minecraft:hanging_sign"
                } else {
                    "minecraft:sign"
                }
                .into(),
                ..Default::default()
            });
            let side = if s.is_front_text {
                &mut board.front_text
            } else {
                &mut board.back_text
            };
            side.messages = [s.line_1, s.line_2, s.line_3, s.line_4]
                .into_iter()
                .map(|s| serde_json::to_string(&s).unwrap())
                .collect();
            board.packet()
        };
        self.broadcast_packet_all(&packet).await;
        if let Err(e) = self.save_signs().await {
            log::error!("Cannot save signs: {e}");
        }
    }
    pub async fn tick_sleep(&self) {
        let players: Vec<_> = self
            .players
            .read()
            .await
            .values()
            .filter(|p| p.gamemode.load() != GameMode::Spectator)
            .cloned()
            .collect();
        if !players.iter().any(|p| p.sleeping.load().is_some()) {
            return;
        }
        let night = (12542..=23459).contains(&self.level_time.lock().await.query_daytime());
        let percent = self
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .players_sleeping_percentage
            .clamp(0, 1000) as usize;
        let required = (players.len() * percent).div_ceil(100).max(1);
        let mut ready = 0;
        for p in &players {
            if let Some(pos) = p.sleeping.load() {
                if !night
                    || p.living_entity.health.load() <= 0.
                    || !self
                        .get_block(&pos)
                        .await
                        .is_ok_and(|b| b.name.ends_with("_bed"))
                {
                    p.wake().await;
                } else if p.sleep_time.fetch_add(1, Relaxed) >= 99 {
                    ready += 1;
                }
            }
        }
        if ready >= required {
            let mut clock = self.level_time.lock().await;
            let morning = (clock.query_day() + 1) * 24000;
            clock.set_time(morning);
            clock.send_time(self).await;
            drop(clock);
            for p in players {
                p.wake().await;
            }
        }
    }
}
impl Player {
    pub async fn send_signs(&self, x: i32, z: i32) {
        let w = self.world().await;
        let packets: Vec<_> = w
            .signs
            .lock()
            .await
            .values()
            .filter(|s| s.x >> 4 == x && s.z >> 4 == z)
            .map(Board::packet)
            .collect();
        for packet in packets {
            self.client.send_packet_now(&packet).await;
        }
    }
    pub(crate) async fn consume_anchor_spawn(&self, w: &Arc<World>) -> Option<(Vector3<f64>, f32)> {
        let (at, _) = self.respawn.load()?;
        if !self.anchor_spawn.load(Relaxed) || w.dimension_type.name().path != "the_nether" {
            return None;
        }
        let (block, current) = w.get_block_and_block_state(&at).await.ok()?;
        if block.id != Block::RESPAWN_ANCHOR.id {
            return None;
        }
        let charges = prop(&block, current.id, "charges")
            .parse::<u8>()
            .ok()?
            .checked_sub(1)?;
        for dy in [0, -1, 1] {
            for dx in -1..=1 {
                for dz in -1..=1 {
                    let pos = BlockPos::new(at.0.x + dx, at.0.y + dy, at.0.z + dz);
                    if w.valid_height(pos.0.y + 1) && w.safe_spawn_at(pos).await {
                        let next = state(&block, current.id, &[("charges", &charges.to_string())]);
                        if next == current.id
                            || !w
                                .replace_block_state(&at, current.id, next, BlockFlags::NOTIFY_ALL)
                                .await
                        {
                            return None;
                        }
                        return Some((pos.to_f64().add_raw(0.5, 0., 0.5), w.spawn_yaw()));
                    }
                }
            }
        }
        None
    }

    pub async fn personal_spawn(&self, w: &World) -> Option<(Vector3<f64>, f32)> {
        if self.anchor_spawn.load(Relaxed) {
            return None;
        }
        let (head, yaw) = self.respawn.load()?;
        if let Some(yaw) = yaw {
            return w.safe_spawn_at(head).await.then(|| (head.to_f64(), yaw));
        }
        if !w.get_block(&head).await.ok()?.name.ends_with("_bed") {
            return None;
        }
        for dy in [0, 1, -1] {
            for x in -1..=1 {
                for z in -1..=1 {
                    let at = BlockPos::new(head.0.x + x, head.0.y + dy, head.0.z + z);
                    if w.safe_spawn_at(at).await {
                        return Some((at.to_f64(), w.spawn_yaw()));
                    }
                }
            }
        }
        None
    }
    pub async fn wake(&self) {
        if self.sleeping.swap(None).is_none() {
            return;
        }
        let e = &self.living_entity.entity;
        e.send_meta_data(&[Metadata::new(
            14,
            MetaDataType::OptionalBlockPos,
            None::<BlockPos>,
        )])
        .await;
        e.set_pose(EntityPose::Standing).await;
    }
    pub async fn use_fixture(
        &self,
        w: &Arc<World>,
        server: &Server,
        b: &Block,
        pos: BlockPos,
        held: Option<&ItemStack>,
        slot: usize,
    ) -> bool {
        if self.gamemode.load() == GameMode::Spectator {
            return false;
        }
        if matches!(
            self.gamemode.load(),
            GameMode::Survival | GameMode::Creative
        ) {
            if b.name.ends_with("_sign")
                && let Some(stack) = held
                && matches!(stack.item.registry_key, "glow_ink_sac" | "ink_sac")
            {
                let Ok(state) = w.get_block_state(&pos).await else {
                    return true;
                };
                let facing = prop(b, state.id, "facing");
                let (dx, dz) = if facing.is_empty() {
                    let angle = prop(b, state.id, "rotation").parse::<f64>().unwrap_or(0.)
                        * std::f64::consts::TAU
                        / 16.;
                    (-angle.sin(), angle.cos())
                } else {
                    let offset = dir(facing).to_offset();
                    (f64::from(offset.x), f64::from(offset.z))
                };
                let eye = self.position();
                let front = (eye.x - f64::from(pos.0.x) - 0.5) * dx
                    + (eye.z - f64::from(pos.0.z) - 0.5) * dz
                    >= 0.;
                let glow = u8::from(stack.item.registry_key == "glow_ink_sac");
                let Some(paid) = self.debit_one(slot, stack, None).await else {
                    return true;
                };
                let packet = {
                    let mut signs = w.signs.lock().await;
                    signs.get_mut(&pos).and_then(|board| {
                        let side = if front {
                            &mut board.front_text
                        } else {
                            &mut board.back_text
                        };
                        if side.has_glowing_text == glow {
                            return None;
                        }
                        side.has_glowing_text = glow;
                        Some(board.packet())
                    })
                };
                if let Some(packet) = packet {
                    w.broadcast_packet_all(&packet).await;
                    if let Err(err) = w.save_signs().await {
                        log::error!("Cannot save sign glow: {err}");
                    }
                    if glow == 1 {
                        self.grant_action("minecraft:husbandry/make_a_sign_glow")
                            .await;
                    }
                } else if paid {
                    self.refund_placement(slot, stack).await;
                }
                return true;
            }
            if b.id == Block::RESPAWN_ANCHOR.id {
                let Ok(id) = w.get_block_state_id(&pos).await else {
                    return true;
                };
                let Ok(charges) = prop(b, id, "charges").parse::<u8>() else {
                    return true;
                };
                if let Some(stack) = held
                    && stack.item.id == Item::GLOWSTONE.id
                    && charges < 4
                {
                    let next = state(b, id, &[("charges", &(charges + 1).to_string())]);
                    if next != id
                        && let Some(paid) = self.debit_one(slot, stack, None).await
                    {
                        if w.replace_block_state(&pos, id, next, BlockFlags::NOTIFY_ALL)
                            .await
                        {
                            if charges == 3 {
                                self.grant_action("minecraft:nether/charge_respawn_anchor")
                                    .await;
                            }
                        } else if paid {
                            self.refund_placement(slot, stack).await;
                        }
                    }
                } else if charges > 0 {
                    if w.dimension_type.name().path == "the_nether" {
                        self.respawn.store(Some((pos, None)));
                        self.anchor_spawn.store(true, Relaxed);
                        self.send_system_message(&TextComponent::translate(
                            "block.minecraft.set_spawn",
                            [],
                        ))
                        .await;
                    } else if w
                        .replace_block_state(
                            &pos,
                            id,
                            Block::AIR.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await
                    {
                        Box::pin(w.explode(server, pos.to_f64().add_raw(0.5, 0.5, 0.5), 5.)).await;
                    }
                }
                return true;
            }
            if b.name == "daylight_detector" {
                super::blocks::redstone::daylight_detector::toggle_inverted(w, b, pos).await;
                return true;
            }
            if b.name == "flower_pot"
                && let Some(s) = held
            {
                let plant = match s.item.registry_key {
                    "azalea" => "azalea_bush",
                    "flowering_azalea" => "flowering_azalea_bush",
                    n => n,
                };
                if let Some(potted) = Block::from_registry_key(&format!("potted_{plant}"))
                    && let Some(paid) = self.debit_one(slot, s, None).await
                {
                    if w.replace_block_state(
                        &pos,
                        Block::FLOWER_POT.default_state_id,
                        potted.default_state_id,
                        BlockFlags::NOTIFY_ALL,
                    )
                    .await
                    {
                        return true;
                    }
                    if paid {
                        self.refund_placement(slot, s).await;
                    }
                    return true;
                }
            }
            if let Some(plant) = b.name.strip_prefix("potted_") {
                let name = plant
                    .strip_suffix("_bush")
                    .filter(|s| s.ends_with("azalea"))
                    .unwrap_or(plant);
                if let Some(item) = Item::from_registry_key(name) {
                    let old = w
                        .set_block_state(
                            &pos,
                            Block::FLOWER_POT.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await;
                    if old != Block::FLOWER_POT.default_state_id {
                        self.return_stack(ItemStack::new(1, item)).await;
                    }
                    return true;
                }
            }
            if let Some(s) = held
                && s.item.id == Item::BONE_MEAL.id
                && self.fertilize(w, b, pos, slot, s).await
            {
                return true;
            }
        }
        match b.name {
            n if n.ends_with("shulker_box") => {
                if let Ok(id) = w.get_block_state_id(&pos).await {
                    let side = dir(&prop(b, id, "facing"));
                    if w.get_block_state(&pos.offset(side.to_offset()))
                        .await
                        .is_ok_and(|s| s.collision_shapes.is_empty())
                    {
                        w.open_storage(server, self, b, pos).await;
                    }
                }
                true
            }
            "chest" | "hopper" | "trapped_chest" => {
                w.open_storage(server, self, b, pos).await;
                true
            }
            "bell" => {
                w.play_block_sound(Sound::BlockBellUse, SoundCategory::Blocks, pos)
                    .await;
                w.broadcast_packet_all(&CBlockAction::new(pos, 1, 2, VarInt(b.id.into())))
                    .await;
                true
            }
            name if name.ends_with("_bed") => {
                let Ok(id) = w.get_block_state_id(&pos).await else {
                    return true;
                };
                let head = if prop(b, id, "part") == "head" {
                    pos
                } else {
                    other_half(b, id, pos).unwrap_or(pos)
                };
                if !w.get_block(&head).await.is_ok_and(|other| other.id == b.id) {
                    return true;
                }
                if w.dimension_type.name().path != "overworld" {
                    if let Ok(old) = w.get_block_state_id(&head).await
                        && Block::from_state_id(old).is_some_and(|block| block.id == b.id)
                        && w.replace_block_state(
                            &head,
                            old,
                            Block::AIR.default_state_id,
                            BlockFlags::NOTIFY_ALL,
                        )
                        .await
                    {
                        Box::pin(w.explode(server, head.to_f64().add_raw(0.5, 0.5, 0.5), 5.)).await;
                    }
                    return true;
                }
                self.anchor_spawn.store(false, Relaxed);
                if self.respawn.swap(Some((head, None))) != Some((head, None)) {
                    self.send_system_message_raw(
                        &TextComponent::translate("block.minecraft.set_spawn", []),
                        false,
                    )
                    .await;
                }
                if !(12542..=23459).contains(&w.level_time.lock().await.query_daytime()) {
                    self.send_system_message_raw(
                        &TextComponent::translate("block.minecraft.bed.no_sleep", []),
                        true,
                    )
                    .await;
                    return true;
                }
                if w.players
                    .read()
                    .await
                    .values()
                    .any(|p| p.sleeping.load() == Some(head))
                {
                    return true;
                }
                self.sleep_time.store(0, Relaxed);
                self.sleeping.store(Some(head));
                self.advancement_event("slept_in_bed", "").await;
                let e = &self.living_entity.entity;
                e.send_meta_data(&[Metadata::new(
                    14,
                    MetaDataType::OptionalBlockPos,
                    Some(head),
                )])
                .await;
                e.set_pose(EntityPose::Sleeping).await;
                true
            }
            name if name.ends_with("cauldron") => {
                let Some(stack) = held else {
                    return false;
                };
                let Ok(current) = w.get_block_state_id(&pos).await else {
                    return false;
                };
                let full = name == "lava_cauldron" || prop(b, current, "level") == "3";
                let (next, item) = match (name, stack.item.registry_key) {
                    ("cauldron", "water_bucket") => (Block::WATER_CAULDRON, Item::BUCKET),
                    ("cauldron", "powder_snow_bucket") => {
                        (Block::POWDER_SNOW_CAULDRON, Item::BUCKET)
                    }
                    ("cauldron", "lava_bucket") => (Block::LAVA_CAULDRON, Item::BUCKET),
                    ("water_cauldron", "bucket") if full => (Block::CAULDRON, Item::WATER_BUCKET),
                    ("powder_snow_cauldron", "bucket") if full => {
                        (Block::CAULDRON, Item::POWDER_SNOW_BUCKET)
                    }
                    ("lava_cauldron", "bucket") => (Block::CAULDRON, Item::LAVA_BUCKET),
                    _ => return false,
                };
                let id = state(&next, next.default_state_id, &[("level", "3")]);
                if let Some(paid) = self.debit_one(slot, stack, None).await {
                    if w.replace_block_state(&pos, current, id, BlockFlags::NOTIFY_ALL)
                        .await
                    {
                        if paid {
                            self.return_stack(ItemStack::new(1, item)).await;
                        }
                        w.play_block_sound(
                            if full {
                                Sound::ItemBucketFill
                            } else {
                                Sound::ItemBucketEmpty
                            },
                            SoundCategory::Blocks,
                            pos,
                        )
                        .await;
                    } else if paid {
                        self.refund_placement(slot, stack).await;
                    }
                }
                true
            }
            _ => false,
        }
    }
}

impl Player {
    pub(crate) async fn fertilize(
        &self,
        w: &Arc<World>,
        b: &Block,
        p: BlockPos,
        slot: usize,
        s: &ItemStack,
    ) -> bool {
        let Some(plan) = super::blocks::crops::bone_meal(w, p, Some(b)).await else {
            return false;
        };
        let Some(paid) = self.debit_one(slot, s, None).await else {
            return true;
        };
        if !plan.apply(w, p).await && paid {
            self.refund_placement(slot, s).await;
        }
        true
    }
}
