use super::{BlockFlags, World};
use crate::{entity::player::Player, server::Server};
use pumpkin_data::block::Block;
use pumpkin_registry::DimensionType as D;
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector3::Vector3},
};
use std::sync::{Arc, atomic::Ordering::Relaxed};
fn shift(p: BlockPos, x: i32, y: i32, z: i32) -> BlockPos {
    BlockPos::new(p.0.x + x, p.0.y + y, p.0.z + z)
}
impl World {
    async fn put(self: &Arc<Self>, p: BlockPos, id: u16) {
        self.set_block_state(
            &p,
            id,
            BlockFlags::NOTIFY_LISTENERS | BlockFlags::SKIP_BLOCK_ADDED_CALLBACK,
        )
        .await;
    }
    async fn is(&self, p: BlockPos, b: Block) -> bool {
        self.get_block(&p).await.is_ok_and(|v| v.id == b.id)
    }
    pub(super) async fn validate_portal(self: &Arc<Self>, p: BlockPos) {
        let Ok(id) = self.get_block_state_id(&p).await else {
            return;
        };
        if Block::from_state_id(id).is_none_or(|b| b.id != Block::NETHER_PORTAL.id) {
            return;
        }
        let (x, z) = if Block::NETHER_PORTAL.property_value(id, "axis") == Some("z") {
            (0, 1)
        } else {
            (1, 0)
        };
        let mut frontier = vec![p];
        let mut cells = std::collections::HashSet::new();
        let mut valid = true;
        while let Some(cell) = frontier.pop() {
            if !cells.insert(cell) || cells.len() > 441 {
                continue;
            }
            for neighbor in [
                shift(cell, x, 0, z),
                shift(cell, -x, 0, -z),
                cell.up(),
                cell.down(),
            ] {
                if cells.contains(&neighbor) {
                    continue;
                }
                match self.get_block_state_id(&neighbor).await {
                    Ok(v) if v == id => frontier.push(neighbor),
                    Ok(v) if v == Block::OBSIDIAN.default_state_id => {}
                    _ => valid = false,
                }
            }
        }
        if !valid {
            for at in cells {
                self.replace_block_state(
                    &at,
                    id,
                    Block::AIR.default_state_id,
                    BlockFlags::NOTIFY_LISTENERS,
                )
                .await;
            }
        }
    }
    pub(crate) async fn light_portal(self: &Arc<Self>, p: BlockPos) -> bool {
        if matches!(self.dimension_type, D::TheEnd) || !self.is(p, Block::AIR).await {
            return false;
        }
        for (dx, dz, axis) in [(1, 0, "x"), (0, 1, "z")] {
            let point = |u: i32, v: i32| shift(p, dx * u, v, dz * u);
            let mut low = 0;
            while low > -20 && self.is(point(0, low - 1), Block::AIR).await {
                low -= 1;
            }
            let mut left = 0;
            while left > -20 && self.is(point(left - 1, low), Block::AIR).await {
                left -= 1;
            }
            let mut width = 0;
            while width < 22 && self.is(point(left + width, low), Block::AIR).await {
                width += 1;
            }
            if !(2..=21).contains(&width) {
                continue;
            }
            let mut height = 0;
            while height < 22 && self.is(point(left, low + height), Block::AIR).await {
                height += 1;
            }
            if !(3..=21).contains(&height) {
                continue;
            }
            let mut ok = true;
            for i in -1..=width {
                for j in -1..=height {
                    let col = i < 0 || i == width;
                    let row = j < 0 || j == height;
                    if col && row {
                        continue;
                    }
                    let at = point(left + i, low + j);
                    if !self.worldborder.lock().await.contains_block(&at)
                        || !self
                            .is(
                                at,
                                if col || row {
                                    Block::OBSIDIAN
                                } else {
                                    Block::AIR
                                },
                            )
                            .await
                    {
                        ok = false;
                        break;
                    }
                }
                if !ok {
                    break;
                }
            }
            if !ok {
                continue;
            }
            let b = Block::NETHER_PORTAL;
            let id = b
                .with_property_values(b.default_state_id, &[("axis", axis)])
                .unwrap_or(b.default_state_id);
            for i in 0..width {
                for j in 0..height {
                    self.put(point(left + i, low + j), id).await;
                }
            }
            return true;
        }
        false
    }
    pub(crate) async fn insert_eye(self: &Arc<Self>, p: BlockPos) -> bool {
        if !matches!(self.dimension_type, D::Overworld)
            || !pumpkin_config::advanced_config().performance.allow_end
            || !self.worldborder.lock().await.contains_block(&p)
        {
            return false;
        }
        let b = Block::END_PORTAL_FRAME;
        let Ok(id) = self.get_block_state_id(&p).await else {
            return false;
        };
        if Block::from_state_id(id).is_none_or(|v| v.id != b.id)
            || b.property_value(id, "eye") != Some("false")
        {
            return false;
        }
        let Some(next) = b.with_property_values(id, &[("eye", "true")]) else {
            return false;
        };
        if !self
            .replace_block_state(&p, id, next, BlockFlags::NOTIFY_ALL)
            .await
        {
            return false;
        }
        let ring = |c| {
            (-1..=1).flat_map(move |i| {
                [
                    (shift(c, i, 0, -2), "south"),
                    (shift(c, i, 0, 2), "north"),
                    (shift(c, -2, 0, i), "east"),
                    (shift(c, 2, 0, i), "west"),
                ]
            })
        };
        'center: for (a, _) in ring(p) {
            for (at, face) in ring(a) {
                let Ok(v) = self.get_block_state_id(&at).await else {
                    continue 'center;
                };
                if Block::from_state_id(v).is_none_or(|s| s.id != b.id)
                    || b.property_value(v, "eye") != Some("true")
                    || b.property_value(v, "facing") != Some(face)
                {
                    continue 'center;
                }
            }
            for x in -1..=1 {
                for z in -1..=1 {
                    self.put(shift(a, x, 0, z), Block::END_PORTAL.default_state_id)
                        .await;
                }
            }
            self.rule_sound(1038, a).await;
            break;
        }
        true
    }
    // Persist the countdown in the fountain chunk so an unload pauses the ritual.
    pub(crate) async fn check_dragon_ritual(self: &Arc<Self>, at: BlockPos) {
        if !matches!(self.dimension_type, D::TheEnd)
            || at.0.y != 65
            || !matches!((at.0.x, at.0.z), (0, 3) | (0, -3) | (3, 0) | (-3, 0))
        {
            return;
        }
        let p = BlockPos::new(0, 65, 0);
        if !self.is(shift(p, 1, 1, 0), Block::END_PORTAL).await {
            return;
        }
        let Ok(chunk) = self.get_chunk(&p).await else {
            return;
        };
        let mut data = chunk.write().await;
        if data
            .generation
            .markers
            .iter()
            .any(|m| m.kind == "dragon_ritual")
        {
            return;
        }
        data.generation
            .markers
            .push(pumpkin_world::chunk::StructureMarker {
                x: 0,
                y: 65,
                z: 0,
                stage: 0,
                kind: "dragon_ritual".into(),
                rewarded: vec![],
                seed: 0,
            });
        data.dirty = true;
        drop(data);
        self.queue_structures(p.chunk_and_chunk_relative_position().0);
    }
    pub(super) async fn ritual_step(self: &Arc<Self>, stage: i32) -> Option<i32> {
        use pumpkin_data::entity::EntityType as T;
        if !matches!(self.dimension_type, D::TheEnd) || !(0..=14).contains(&stage) {
            return None;
        }
        let crystals = {
            let mobs = self.entities.read().await;
            if mobs.of_type(T::ENDER_DRAGON).next().is_some() {
                return None;
            }
            mobs.of_type(T::END_CRYSTAL).cloned().collect::<Vec<_>>()
        };
        let ring = [(0, 3), (0, -3), (3, 0), (-3, 0)];
        let mut ready = Vec::new();
        for (x, z) in ring {
            let Some(crystal) = crystals
                .iter()
                .find(|mob| mob.get_entity().block_pos.load() == BlockPos::new(x, 66, z))
            else {
                if stage != 0 {
                    self.exit_surface(true).await;
                }
                return None;
            };
            ready.push(crystal.clone());
        }
        if stage == 0 {
            self.exit_surface(false).await;
        }
        if (3..13).contains(&stage) {
            let i = stage - 3;
            let angle = f64::from(i) * std::f64::consts::TAU / 10.;
            let x = (42. * angle.cos()).round() as i32;
            let z = (42. * angle.sin()).round() as i32;
            let y = 77 + i * 3;
            let at = BlockPos::new(x, y, z);
            self.put(at, Block::BEDROCK.default_state_id).await;
            if !crystals
                .iter()
                .any(|c| c.get_entity().block_pos.load() == at.up())
            {
                let entity = crate::entity::mob::from_type(
                    T::END_CRYSTAL,
                    at.up().to_f64().add_raw(0.5, 0., 0.5),
                    self,
                )
                .await;
                if !self.spawn_entity(entity).await {
                    return Some(stage);
                }
            }
        }
        if stage < 14 {
            return Some(stage + 1);
        }
        let dragon =
            crate::entity::mob::from_type(T::ENDER_DRAGON, Vector3::new(0.5, 89., 0.5), self).await;
        dragon.get_entity().persistent.store(true, Relaxed);
        if !self.spawn_entity(dragon).await {
            return Some(stage);
        }
        for crystal in ready {
            self.remove_entity(crystal.get_entity()).await;
        }
        None
    }
    async fn exit_surface(self: &Arc<Self>, enabled: bool) {
        for x in -2..=2 {
            for z in -2..=2 {
                if x * x + z * z <= 5 && (x != 0 || z != 0) {
                    self.put(
                        BlockPos::new(x, 66, z),
                        if enabled {
                            Block::END_PORTAL
                        } else {
                            Block::AIR
                        }
                        .default_state_id,
                    )
                    .await;
                }
            }
        }
    }
    pub(crate) async fn dragon_exit(self: &Arc<Self>) {
        self.rule_sound(1028, BlockPos::new(0, 65, 0)).await;
        if !matches!(self.dimension_type, D::TheEnd) {
            return;
        }
        self.exit_surface(true).await;
        let first = !self.is(BlockPos::new(88, 76, 0), Block::END_GATEWAY).await;
        for (x, y) in [(88, 76), (1168, 86)] {
            for u in -2..=2 {
                for z in -2..=2 {
                    self.put(
                        BlockPos::new(x + u, y - 1, z),
                        Block::END_STONE.default_state_id,
                    )
                    .await;
                }
            }
            self.put(BlockPos::new(x, y, 0), Block::END_GATEWAY.default_state_id)
                .await;
            self.put(BlockPos::new(x, y + 2, 0), Block::BEDROCK.default_state_id)
                .await;
        }
        if first {
            self.put(BlockPos::new(0, 69, 0), Block::DRAGON_EGG.default_state_id)
                .await;
        }
    }
    async fn landing(self: &Arc<Self>, origin: BlockPos) -> Option<BlockPos> {
        for r in [0, 4, 8, 12, 16] {
            for (dx, dz) in [(r, 0), (-r, 0), (0, r), (0, -r)] {
                let base = shift(origin, dx, 0, dz);
                if !self.worldborder.lock().await.contains_block(&base) {
                    continue;
                }
                let hi = if matches!(self.dimension_type, D::TheNether) {
                    100
                } else {
                    260
                };
                for y in (3..hi).rev() {
                    let at = BlockPos::new(base.0.x, y, base.0.z);
                    if !self
                        .get_block_state(&at)
                        .await
                        .is_ok_and(|s| s.is_solid && !s.is_liquid)
                    {
                        continue;
                    }
                    if !self.safe_spawn_at(at.up()).await {
                        break;
                    }
                    let mut free = true;
                    for x in -1..=2 {
                        for h in 1..=5 {
                            if !self.is(shift(at, x, h, 0), Block::AIR).await {
                                free = false;
                                break;
                            }
                        }
                    }
                    if free {
                        return Some(at.up());
                    }
                    break;
                }
                if r == 0 {
                    break;
                }
            }
        }
        // A lava ocean or open water has no dry floor. Build a small ledge
        // only in empty space. Never replace existing structures here.
        let top = if matches!(self.dimension_type, D::TheNether) {
            86
        } else {
            260
        };
        for y in (70..=top).step_by(6) {
            let a = BlockPos::new(origin.0.x, y, origin.0.z);
            let mut clear = true;
            'probe: for x in -1..=2 {
                for z in -1..=1 {
                    let floor = shift(a, x, -1, z);
                    if !self.worldborder.lock().await.contains_block(&floor) {
                        return None;
                    }
                    for h in 0..6 {
                        if !self.is(shift(floor, 0, h, 0), Block::AIR).await {
                            clear = false;
                            break 'probe;
                        }
                    }
                }
            }
            if clear {
                for x in -1..=2 {
                    for z in -1..=1 {
                        self.put(shift(a, x, -1, z), Block::OBSIDIAN.default_state_id)
                            .await;
                    }
                }
                return Some(a);
            }
        }
        None
    }
    pub(super) async fn portal_tick(self: &Arc<Self>, player: &Arc<Player>, server: &Server) {
        if !player.has_client_loaded() || player.living_entity.health.load() <= 0. {
            return;
        }
        let p = player.living_entity.entity.block_pos.load();
        let id = crate::entity::ai::path::loaded_state(self, p)
            .await
            .and_then(Block::from_state_id)
            .map(|b| b.id);
        let ticks = player.portal_ticks.load(Relaxed);
        let nether = id == Some(Block::NETHER_PORTAL.id);
        let end = id == Some(Block::END_PORTAL.id);
        if id == Some(Block::END_GATEWAY.id)
            && matches!(self.dimension_type, D::TheEnd)
            && ticks >= 0
            && matches!((p.0.x, p.0.y, p.0.z), (88, 76, 0) | (1168, 86, 0))
        {
            let (x, y) = if p.0.x == 88 { (1168, 86) } else { (88, 76) };
            if self.safe_spawn_at(BlockPos::new(x + 1, y, 0)).await {
                player.portal_ticks.store(-20, Relaxed);
                player
                    .request_teleport(Vector3::new(f64::from(x) + 1.5, f64::from(y), 0.5), 0., 0.)
                    .await;
            }
            return;
        }
        if !nether && !end {
            player
                .portal_ticks
                .store(if ticks < 0 { ticks + 1 } else { 0 }, Relaxed);
            return;
        }
        if ticks < 0 {
            return;
        }
        if nether {
            let rules = self.gamerules.read().unwrap_or_else(|e| e.into_inner());
            let delay = if matches!(
                player.gamemode.load(),
                GameMode::Creative | GameMode::Spectator
            ) {
                rules.players_nether_portal_creative_delay
            } else {
                rules.players_nether_portal_default_delay
            };
            if ticks < delay.saturating_sub(1) {
                player.portal_ticks.store(ticks + 1, Relaxed);
                return;
            }
        }
        player.portal_ticks.store(-20, Relaxed);
        let target = match (self.dimension_type, nether) {
            (D::Overworld, true) => D::TheNether,
            (D::Overworld, false) => D::TheEnd,
            (D::TheNether, true) | (D::TheEnd, false) => D::Overworld,
            _ => return,
        };
        let Some(w) = server
            .worlds
            .read()
            .await
            .iter()
            .find(|w| w.dimension_type as u8 == target as u8)
            .cloned()
        else {
            return;
        };
        let entry = player.last_portal.load();
        let pos = if nether {
            let scale = |v: i32| {
                if matches!(target, D::TheNether) {
                    v.div_euclid(8)
                } else {
                    v.saturating_mul(8).clamp(-29999970, 29999970)
                }
            };
            let base = BlockPos::new(scale(p.0.x), 64, scale(p.0.z));
            let mut old = None;
            if let Some(prev) = player.last_portal.load()
                && (prev.0.x - base.0.x).abs() < 128
                && (prev.0.z - base.0.z).abs() < 128
                && w.is(prev, Block::NETHER_PORTAL).await
            {
                old = Some(prev)
            }
            let at = if let Some(a) = old {
                a
            } else {
                let Some(a) = w.landing(base).await else {
                    return;
                };
                for i in -1..=2 {
                    for j in -1..=3 {
                        let b = if i == -1 || i == 2 || j == -1 || j == 3 {
                            Block::OBSIDIAN
                        } else {
                            Block::NETHER_PORTAL
                        };
                        w.put(shift(a, i, j, 0), b.default_state_id).await;
                    }
                }
                a
            };
            player.last_portal.store(Some(p));
            Some(Vector3::new(
                at.0.x as f64 + 0.5,
                at.0.y as f64,
                at.0.z as f64 + 0.5,
            ))
        } else if matches!(target, D::TheEnd) {
            for x in 98..=102 {
                for z in -2..=2 {
                    for y in 48..=51 {
                        w.put(
                            BlockPos::new(x, y, z),
                            if y == 48 { Block::OBSIDIAN } else { Block::AIR }.default_state_id,
                        )
                        .await;
                    }
                }
            }
            Some(Vector3::new(100.5, 49., 0.5))
        } else {
            None
        };
        player.teleport_world(w.clone(), pos, None, None).await;
        if nether
            && matches!(target, D::Overworld)
            && let Some(start) = entry
            && Arc::ptr_eq(&player.world().await, &w)
        {
            let end = player.position();
            let dx = end.x - (f64::from(start.0.x) + 0.5);
            let dz = end.z - (f64::from(start.0.z) + 0.5);
            if dx * dx + dz * dz >= 7000. * 7000. {
                player.grant_action("minecraft:nether/fast_travel").await;
            }
        }
    }
}
