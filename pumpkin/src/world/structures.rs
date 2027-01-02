//! Resolve saved structure work on the world tick, outside generation locks.
use super::World;
use crate::block::spawner::MobSource;
use pumpkin_data::{block::Block, entity::EntityType, item::Item};
use pumpkin_util::{
    GameMode,
    math::{position::BlockPos, vector2::Vector2, vector3::Vector3},
};
use pumpkin_world::{chunk::StructureMarker, item::ItemStack};
use std::{
    collections::{HashSet, VecDeque},
    sync::Arc,
};

#[derive(Default)]
pub(super) struct Queue {
    pending: HashSet<Vector2<i32>>,
    order: VecDeque<(Vector2<i32>, u64)>,
    tick: u64,
}
#[path = "structure_loot.rs"]
mod overrides;
fn loot(m: &StructureMarker) -> Vec<Option<ItemStack>> {
    if let Some(slots) = overrides::generate(m) {
        return slots;
    }
    use pumpkin_util::random::{RandomImpl, legacy_rand::LegacyRand};
    let mut rng = LegacyRand::from_seed(m.seed as u64);
    let mut roll = |n: u32| rng.next_bounded_i32(n as i32) as u32;
    if matches!(
        m.kind.as_str(),
        "weaponsmith" | "toolsmith" | "armorer" | "library" | "temple" | "cartographer" | "village"
    ) {
        let mut slots = vec![None; 27];
        let start = roll(27) as usize;
        for i in 0..3 + roll(5) as usize {
            let (item, limit) = match (m.kind.as_str(), roll(100)) {
                ("weaponsmith" | "toolsmith", 0..=4) => (Item::DIAMOND, 3),
                ("weaponsmith", 5..=14) => (Item::IRON_SWORD, 1),
                ("toolsmith", 5..=14) => (Item::IRON_PICKAXE, 1),
                ("armorer", 0..=14) => (Item::IRON_HELMET, 1),
                ("weaponsmith" | "armorer" | "toolsmith", 15..=43) => (Item::IRON_INGOT, 5),
                ("weaponsmith" | "armorer" | "toolsmith", 44..=52) => (Item::GOLD_INGOT, 3),
                ("weaponsmith", 53..=64) => (Item::OBSIDIAN, 4),
                ("library", 0..=45) => (Item::BOOK, 4),
                ("cartographer", 0..=24) => (Item::MAP, 2),
                ("cartographer" | "library", 46..=75) => (Item::PAPER, 5),
                ("temple", 0..=40) => (Item::REDSTONE, 4),
                (_, 0..=16) => (Item::EMERALD, 2),
                (_, 17..=35) => (Item::POTATO, 5),
                (_, 36..=54) => (Item::WHEAT, 5),
                (_, 55..=75) => (Item::APPLE, 3),
                _ => (Item::BREAD, 4),
            };
            slots[(start + i * 7) % 27] = Some(ItemStack::new((1 + roll(limit)) as u8, item));
        }
        return slots;
    }
    // Each pool specifies item, weight, minimum and maximum count.
    // Items with durability are always singletons. The seed is local to a chest.
    macro_rules! pool {
        ($($item:ident:$weight:literal,$low:literal,$high:literal);+ $(;)?)=>{
            &[$((Item::$item,$weight,$low,$high)),+]
        }
    }
    let (min, extra, pool): (u32, u32, &[(Item, u32, u32, u32)]) = match m.kind.as_str() {
        "buried_treasure" => (
            5,
            5,
            pool!(IRON_INGOT:20,1,4;GOLD_INGOT:10,1,4;TNT:5,1,2;EMERALD:5,4,8;DIAMOND:5,1,2;COOKED_COD:10,2,4;PRISMARINE_CRYSTALS:5,1,5),
        ),
        "mansion" => (
            3,
            5,
            pool!(LEAD:20,1,1;NAME_TAG:20,1,1;GOLDEN_APPLE:15,1,1;ENCHANTED_GOLDEN_APPLE:2,1,1;VEX_ARMOR_TRIM_SMITHING_TEMPLATE:5,1,1;BREAD:20,1,4;IRON_INGOT:10,1,4;DIAMOND_HOE:5,1,1),
        ),
        "jungle_pyramid" => (
            3,
            4,
            pool!(IRON_INGOT:10,1,5;GOLD_INGOT:15,2,7;DIAMOND:3,1,3;BAMBOO:15,1,3;BONE:20,4,6;WILD_ARMOR_TRIM_SMITHING_TEMPLATE:3,2,2),
        ),
        "pyramid" => (
            3,
            5,
            pool!(BONE:16,1,8;ROTTEN_FLESH:16,1,8;SAND:10,1,8;STRING:8,1,6;GOLD_INGOT:8,2,7;IRON_INGOT:8,1,5;EMERALD:6,1,3;DIAMOND:3,1,3;SADDLE:4,1,1;GOLDEN_APPLE:3,1,1;ENCHANTED_GOLDEN_APPLE:1,1,1; DUNE_ARMOR_TRIM_SMITHING_TEMPLATE:3,2,2),
        ),
        "ship_supply" => (
            3,
            7,
            pool!(WHEAT:10,8,21;POTATO:9,2,6;CARROT:8,4,8;COAL:8,2,8;BAMBOO:3,1,3;ROTTEN_FLESH:5,5,24;GUNPOWDER:3,1,5;MOSS_BLOCK:5,1,4;TNT:1,1,2),
        ),
        "ship_map" => (
            2,
            4,
            pool!(PAPER:13,1,10;FEATHER:8,1,5;BOOK:6,1,5;CLOCK:2,1,1;COMPASS:2,1,1),
        ),
        "ship_treasure" | "shipwreck" => (
            5,
            5,
            pool!(IRON_INGOT:20,1,5;EMERALD:8,1,4;GOLD_INGOT:5,1,5;DIAMOND:1,1,1;IRON_NUGGET:18,1,10;GOLD_NUGGET:9,1,10;LAPIS_LAZULI:10,1,10),
        ),
        "ruins" => (
            2,
            6,
            pool!(COAL:12,1,4;WHEAT:10,2,3;GOLD_NUGGET:9,1,3;GOLDEN_APPLE:1,1,1;EMERALD:2,1,1;FISHING_ROD:2,1,1),
        ),
        "igloo" => (
            2,
            6,
            pool!(WHEAT:10,2,3;APPLE:15,1,3;COAL:8,1,4;ROTTEN_FLESH:10,1,1;GOLD_NUGGET:8,1,3;STONE_AXE:1,1,1;EMERALD:1,1,1),
        ),
        "ruined_portal" => (
            4,
            5,
            pool!(OBSIDIAN:15,1,2;FLINT:10,1,4;IRON_NUGGET:10,9,18;FLINT_AND_STEEL:10,1,1;FIRE_CHARGE:10,1,1;GOLD_NUGGET:5,4,24;GOLDEN_APPLE:4,1,1;GOLDEN_BOOTS:4,1,1;GOLDEN_AXE:3,1,1;GOLD_INGOT:2,2,8;GOLD_BLOCK:1,1,2;ENCHANTED_GOLDEN_APPLE:1,1,1),
        ),
        "outpost" => (
            3,
            5,
            pool!(CROSSBOW:6,1,1;DARK_OAK_LOG:8,2,3;WHEAT:9,3,5;POTATO:8,2,5;CARROT:8,3,5;ARROW:9,2,7;TRIPWIRE_HOOK:4,1,3;IRON_INGOT:4,1,3;GOAT_HORN:2,1,1;SENTRY_ARMOR_TRIM_SMITHING_TEMPLATE:2,2,2),
        ),
        "library_stronghold" => (
            2,
            8,
            pool!(BOOK:20,1,3;PAPER:20,2,7;COMPASS:1,1,1;MAP:1,1,1;EYE_ARMOR_TRIM_SMITHING_TEMPLATE:3,1,1),
        ),
        "stronghold" => (
            2,
            3,
            pool!(ENDER_PEARL:10,1,1;IRON_INGOT:10,1,5;GOLD_INGOT:5,1,3;REDSTONE:5,4,9;BREAD:14,1,3;APPLE:12,1,3;DIAMOND:2,1,3;IRON_PICKAXE:4,1,1;IRON_SWORD:4,1,1),
        ),
        "minecart" | "mineshaft" => (
            5,
            6,
            pool!(RAIL:20,4,8;POWERED_RAIL:5,1,4;TORCH:13,1,16;NAME_TAG:4,1,1;GOLDEN_APPLE:4,1,1;IRON_INGOT:10,1,5;GOLD_INGOT:5,1,3;BREAD:15,1,3;COAL:10,3,8;DIAMOND:2,1,2;MELON_SEEDS:7,2,4),
        ),
        "ancient_city" => (
            5,
            6,
            pool!(SCULK:15,4,10;SCULK_SENSOR:7,1,3;CANDLE:15,1,4;COAL:12,6,15;ECHO_SHARD:8,1,3;DISC_FRAGMENT_5:7,1,3;DIAMOND_HOE:2,1,1;BONE:10,1,15;SOUL_TORCH:10,1,15;GOLDEN_CARROT:6,1,5;ENCHANTED_GOLDEN_APPLE:2,1,2;SILENCE_ARMOR_TRIM_SMITHING_TEMPLATE:1,1,1),
        ),
        "trial_supply" => (
            3,
            4,
            pool!(ARROW:10,4,12;BAKED_POTATO:10,2,5;BREAD:8,1,4;MILK_BUCKET:2,1,1;TORCH:8,3,8;HONEY_BOTTLE:4,1,2),
        ),
        "fortress" => (
            2,
            4,
            pool!(GOLD_INGOT:15,1,3;NETHER_WART:5,3,7;SADDLE:10,1,1;DIAMOND:5,1,3;OBSIDIAN:5,2,4;RIB_ARMOR_TRIM_SMITHING_TEMPLATE:2,1,1),
        ),
        "bastion" => (
            4,
            5,
            pool!(GOLD_INGOT:12,2,8;CRYING_OBSIDIAN:10,1,5;ANCIENT_DEBRIS:3,1,2;NETHERITE_UPGRADE_SMITHING_TEMPLATE:5,1,1;PIGLIN_BANNER_PATTERN:2,1,1;GILDED_BLACKSTONE:8,2,5),
        ),
        "end_ship" | "end_city" => (
            3,
            5,
            pool!(DIAMOND:5,2,7;GOLD_INGOT:15,2,7;EMERALD:2,2,6;IRON_INGOT:10,4,8;DIAMOND_PICKAXE:3,1,1;DIAMOND_CHESTPLATE:3,1,1;SPIRE_ARMOR_TRIM_SMITHING_TEMPLATE:2,1,1),
        ),
        "ominous_vault" => (
            2,
            3,
            pool!(EMERALD:10,4,10;WIND_CHARGE:10,8,12;DIAMOND:7,2,4;HEAVY_CORE:1,1,1;ENCHANTED_GOLDEN_APPLE:2,1,1;FLOW_ARMOR_TRIM_SMITHING_TEMPLATE:2,1,1),
        ),
        "vault" => (
            2,
            3,
            pool!(EMERALD:10,2,4;ARROW:8,2,8;WIND_CHARGE:9,1,4;IRON_INGOT:10,1,4;GOLDEN_CARROT:6,1,3;DIAMOND:3,1,2;GOLDEN_APPLE:2,1,1;TRIDENT:1,1,1;BOLT_ARMOR_TRIM_SMITHING_TEMPLATE:1,1,1),
        ),
        _ => (
            5,
            5,
            pool!(BONE:12,1,8;ROTTEN_FLESH:12,1,8;GUNPOWDER:12,1,8;STRING:12,1,8;WHEAT:8,1,4;IRON_INGOT:8,1,4;REDSTONE:8,1,4;SADDLE:5,1,1;NAME_TAG:5,1,1;GOLDEN_APPLE:2,1,1;MUSIC_DISC_13:2,1,1;MUSIC_DISC_CAT:2,1,1),
        ),
    };
    let mut slots = vec![None; 27];
    let mut free: Vec<_> = (0..27).collect();
    let guaranteed = match m.kind.as_str() {
        "buried_treasure" => Some(Item::HEART_OF_THE_SEA),
        "end_ship" => Some(Item::ELYTRA),
        "igloo" => Some(Item::GOLDEN_APPLE),
        "ship_map" => Some(Item::MAP),
        _ => None,
    };
    if let Some(item) = guaranteed {
        slots[free.swap_remove(roll(27) as usize)] = Some(ItemStack::new(1, item));
    }
    let weight = pool.iter().map(|v| v.1).sum();
    for _ in 0..min + roll(extra) {
        let mut pick = roll(weight);
        for (item, w, lo, hi) in pool {
            if pick < *w {
                let idx = free.swap_remove(roll(free.len() as u32) as usize);
                slots[idx] = Some(ItemStack::new((lo + roll(hi - lo + 1)) as u8, item.clone()));
                break;
            }
            pick -= w;
        }
    }
    slots
}
impl World {
    pub(super) fn queue_structures(&self, p: Vector2<i32>) {
        self.enqueue(p, 0);
    }
    fn enqueue(&self, p: Vector2<i32>, delay: u64) {
        let mut q = self.structure_queue.lock().unwrap();
        if q.pending.insert(p) {
            let deadline = q.tick + delay;
            q.order.push_back((p, deadline));
        }
    }
    // Called while the inventory registry is exclusively locked. Opening a generated container
    // before its queued activation uses this same path.
    pub(crate) async fn take_structure_loot(&self, p: BlockPos) -> Vec<Option<ItemStack>> {
        let (key, local) = p.chunk_and_chunk_relative_position();
        let Some(chunk) = self.level.try_get_chunk(key).map(|v| v.value().clone()) else {
            return vec![];
        };
        let mut data = chunk.write().await;
        if !data
            .get_block(local.into())
            .and_then(pumpkin_world::block::registry::get_block_by_state_id)
            .is_some_and(|b| matches!(b.name, "barrel" | "chest" | "dispenser"))
        {
            return vec![];
        }
        if let Some(i) = data
            .generation
            .markers
            .iter()
            .position(|m| m.x == p.0.x && m.y == p.0.y && m.z == p.0.z)
        {
            data.dirty = true;
            let marker = data.generation.markers.swap_remove(i);
            drop(data);
            if marker.kind == "temple_arrows" {
                return vec![Some(ItemStack::new(
                    2 + marker.seed.rem_euclid(6) as u8,
                    Item::ARROW,
                ))];
            }
            let mut items = loot(&marker);
            if marker.kind == "ship_map"
                && let Some(map) = items
                    .iter_mut()
                    .flatten()
                    .find(|s| s.item.id == Item::MAP.id)
            {
                self.treasure_chart(map, marker.x, marker.z).await;
            }
            return items;
        }
        vec![]
    }
    pub(super) async fn tick_structures(self: &Arc<Self>) {
        let batch = {
            let mut q = self.structure_queue.lock().unwrap();
            q.tick += 1;
            let mut batch = Vec::new();
            for _ in 0..q.order.len().min(8) {
                let Some((p, deadline)) = q.order.pop_front() else {
                    break;
                };
                if q.tick < deadline {
                    q.order.push_back((p, deadline));
                    continue;
                }
                q.pending.remove(&p);
                batch.push(p);
            }
            batch
        };
        for key in batch {
            if !self.level.is_chunk_watched(&key) {
                continue;
            }
            let Some(chunk) = self.level.try_get_chunk(key).map(|c| c.value().clone()) else {
                continue;
            };
            let work: Vec<_> = chunk
                .read()
                .await
                .generation
                .markers
                .iter()
                .filter(|m| !matches!(m.kind.as_str(), "vault" | "ominous_vault"))
                .cloned()
                .collect();
            for m in work {
                if m.x.div_euclid(16) != key.x
                    || m.z.div_euclid(16) != key.z
                    || !(-64..320).contains(&m.y)
                {
                    continue;
                }
                let p = BlockPos::new(m.x, m.y, m.z);
                let point =
                    Vector3::new(f64::from(m.x) + 0.5, f64::from(m.y), f64::from(m.z) + 0.5);
                let id = chunk
                    .read()
                    .await
                    .get_block(p.chunk_and_chunk_relative_position().1.into());
                let mut next = None;
                match m.kind.as_str() {
                    "dragon_ritual" if p == BlockPos::new(0, 65, 0) => {
                        next = self.ritual_step(m.stage).await;
                    }
                    "ender_dragon" | "end_crystal" => {
                        let kind = if m.kind == "ender_dragon" {
                            EntityType::ENDER_DRAGON
                        } else {
                            EntityType::END_CRYSTAL
                        };
                        let mob = crate::entity::mob::from_type(kind, point, self).await;
                        // Crystals have their own persistence rule and reject the living-mob flag.
                        if kind == EntityType::ENDER_DRAGON {
                            mob.get_entity()
                                .persistent
                                .store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        if !self.spawn_entity(mob).await {
                            next = Some(m.stage);
                        }
                    }
                    "trial" if id == Some(Block::TRIAL_SPAWNER.default_state_id) => {
                        next = self.trial(p, point, &m).await;
                    }
                    "elytra_n" | "elytra_e" | "elytra_s" | "elytra_w"
                        if id == Some(Block::AIR.default_state_id) =>
                    {
                        use pumpkin_world::block::BlockDirection as Face;
                        let face = match m.kind.as_str() {
                            "elytra_e" => Face::East,
                            "elytra_s" => Face::South,
                            "elytra_w" => Face::West,
                            _ => Face::North,
                        };
                        let d = face.to_offset();
                        let at = point
                            .add_raw(0., 0.5, 0.)
                            .sub(&d.to_f64().multiply(0.46875, 0.46875, 0.46875));
                        if self
                            .get_block_state(&p.offset(face.opposite().to_offset()))
                            .await
                            .is_ok_and(|s| !s.collision_shapes.is_empty())
                        {
                            let frame =
                                crate::entity::mob::from_type(EntityType::ITEM_FRAME, at, self)
                                    .await;
                            frame
                                .get_entity()
                                .spawn_data
                                .store(face as i32, std::sync::atomic::Ordering::Relaxed);
                            if let Some(mob) = frame.mob() {
                                mob.animal.lock().await.gear[0] =
                                    Some(ItemStack::new(1, Item::ELYTRA));
                            }
                            if !self.spawn_entity(frame).await {
                                next = Some(m.stage);
                            }
                        }
                    }
                    "minecart"
                        if id
                            .and_then(Block::from_state_id)
                            .is_some_and(|b| b.id == Block::RAIL.id) =>
                    {
                        let cart = crate::entity::mob::from_type(
                            EntityType::CHEST_MINECART,
                            point.add_raw(0., 0.0625, 0.),
                            self,
                        )
                        .await;
                        if let Some(mob) = cart.mob() {
                            mob.living_entity.health.store(4.);
                            let menu = mob.ride.lock().await.menu("chest_minecart", false);
                            let mut inv = menu.lock().await;
                            for (slot, item) in inv.all_slots().iter_mut().zip(loot(&m)) {
                                **slot = item;
                            }
                        }
                        if !self.spawn_entity(cart).await {
                            next = Some(m.stage);
                        }
                    }
                    "blaze_spawner" | "spawner" | "cave_spider_spawner" | "silverfish_spawner"
                        if id == Some(Block::SPAWNER.default_state_id) =>
                    {
                        let kind = match m.kind.as_str() {
                            "silverfish_spawner" => EntityType::SILVERFISH,
                            "blaze_spawner" => EntityType::BLAZE,
                            "cave_spider_spawner" => EntityType::CAVE_SPIDER,
                            _ => match m.seed.rem_euclid(4) {
                                0 | 1 => EntityType::ZOMBIE,
                                2 => EntityType::SKELETON,
                                _ => EntityType::SPIDER,
                            },
                        };
                        self.configure_spawner(p, kind).await;
                    }
                    "villager" | "pillager" | "witch" | "guardian" | "cat" | "iron_golem"
                    | "sheep" | "cow" | "elder_guardian" | "drowned" | "zombie_villager"
                    | "allay" | "evoker" | "vindicator" | "wither_skeleton" | "shulker"
                    | "piglin_brute" | "piglin" => {
                        let kind = match m.kind.as_str() {
                            "villager" => EntityType::VILLAGER,
                            "cat" => EntityType::CAT,
                            "iron_golem" => EntityType::IRON_GOLEM,
                            "sheep" => EntityType::SHEEP,
                            "cow" => EntityType::COW,
                            "pillager" => EntityType::PILLAGER,
                            "guardian" => EntityType::GUARDIAN,
                            "elder_guardian" => EntityType::ELDER_GUARDIAN,
                            "drowned" => EntityType::DROWNED,
                            "allay" => EntityType::ALLAY,
                            "evoker" => EntityType::EVOKER,
                            "wither_skeleton" => EntityType::WITHER_SKELETON,
                            "shulker" => EntityType::SHULKER,
                            "piglin_brute" => EntityType::PIGLIN_BRUTE,
                            "piglin" => EntityType::PIGLIN,
                            "vindicator" => EntityType::VINDICATOR,
                            "zombie_villager" => EntityType::ZOMBIE_VILLAGER,
                            _ => EntityType::WITCH,
                        };
                        if !self
                            .spawn_checked_mob(kind, point, MobSource::Structure)
                            .await
                            && m.stage < 8
                        {
                            next = Some(m.stage + 1);
                        }
                    }
                    _ => {
                        // Existing worlds may still have pending barrel markers.
                        if let Some(b) =
                            id.and_then(pumpkin_world::block::registry::get_block_by_state_id)
                            && matches!(b.name, "barrel" | "chest" | "dispenser")
                            && self.ensure_storage(p, &b).await.is_none()
                        {
                            next = Some(m.stage);
                        }
                    }
                }
                let mut data = chunk.write().await;
                if let Some(i) = data.generation.markers.iter().position(|v| {
                    (v.x, v.y, v.z, v.stage) == (m.x, m.y, m.z, m.stage) && v.kind == m.kind
                }) {
                    if let Some(stage) = next {
                        data.generation.markers[i].stage = stage;
                        if stage != m.stage {
                            data.dirty = true;
                        }
                    } else {
                        data.generation.markers.swap_remove(i);
                        data.dirty = true;
                    }
                }
            }
            if chunk
                .read()
                .await
                .generation
                .markers
                .iter()
                .any(|m| !matches!(m.kind.as_str(), "vault" | "ominous_vault"))
            {
                self.enqueue(key, 20);
            }
        }
    }
    /// Generated vaults remember the player UUIDs separately from tick work.
    /// Recheck the marker after the inventory operation and refund a lost race.
    pub(crate) async fn unlock_generated_vault(
        self: &Arc<Self>,
        player: &crate::entity::player::Player,
        p: BlockPos,
        slot: usize,
        key: &ItemStack,
    ) {
        if player.gamemode.load() == GameMode::Spectator
            || !self.worldborder.lock().await.contains_block(&p)
        {
            return;
        }
        let (coord, rel) = p.chunk_and_chunk_relative_position();
        let Some(chunk) = self.level.try_get_chunk(coord).map(|e| e.value().clone()) else {
            return;
        };
        let uuid = player.gameprofile.id.to_string();
        let available = |m: &StructureMarker| {
            m.kind
                == if key.item.id == Item::OMINOUS_TRIAL_KEY.id {
                    "ominous_vault"
                } else {
                    "vault"
                }
                && (m.x, m.y, m.z) == (p.0.x, p.0.y, p.0.z)
                && !m.rewarded.contains(&uuid)
        };
        if !chunk.read().await.generation.markers.iter().any(available) {
            return;
        }
        let Some(paid) = player.debit_one(slot, key, None).await else {
            return;
        };
        let reward = {
            let mut c = chunk.write().await;
            if c.get_block(rel.into())
                .and_then(Block::from_state_id)
                .is_some_and(|b| b.id == Block::VAULT.id)
                && let Some(m) = c.generation.markers.iter_mut().find(|v| available(v))
            {
                m.rewarded.push(uuid.clone());
                let mut draw = m.clone();
                draw.seed ^= player.gameprofile.id.as_u128() as i32;
                c.dirty = true;
                Some(draw)
            } else {
                None
            }
        };
        if let Some(m) = reward {
            player
                .grant_action(if m.kind == "ominous_vault" {
                    "minecraft:adventure/revaulting"
                } else {
                    "minecraft:adventure/under_lock_and_key"
                })
                .await;
            for item in loot(&m).into_iter().flatten() {
                player.return_stack(item).await;
            }
        } else if paid {
            player.refund_placement(slot, key).await;
        }
    }

    async fn trial(
        self: &Arc<Self>,
        p: BlockPos,
        point: Vector3<f64>,
        m: &StructureMarker,
    ) -> Option<i32> {
        // Queue revisits watched rooms every twenty ticks.
        if m.stage > 3 {
            return Some(if m.stage == 4 { 0 } else { m.stage - 1 });
        }
        use pumpkin_data::entity::EffectType::{BadOmen, TrialOmen};
        let players: Vec<_> = self
            .players
            .read()
            .await
            .values()
            .filter(|p| {
                matches!(p.gamemode.load(), GameMode::Survival | GameMode::Adventure)
                    && p.position().squared_distance_to_vec(point) < 144.
            })
            .cloned()
            .collect();
        if players.is_empty() {
            return Some(m.stage);
        }
        let participants = players.len().min(16);
        let mut ominous = m.stage < 0;
        let stage = if ominous { -(m.stage + 1) } else { m.stage };
        if !ominous {
            for player in players {
                if player.living_entity.has_effect(TrialOmen).await {
                    ominous = true;
                }
                let bad = player
                    .living_entity
                    .active_effects
                    .lock()
                    .await
                    .remove(&BadOmen);
                if let Some(effect) = bad {
                    player.remove_visual(BadOmen).await;
                    player
                        .receive_effect(TrialOmen, 18000 * (i32::from(effect.amplifier) + 1), 0, 1.)
                        .await;
                    ominous = true;
                }
            }
        }
        let encode = |v: i32| if ominous { -1 - v } else { v };
        if self.entities.read().await.values().any(|mob| {
            let e = mob.get_entity();
            matches!(
                e.entity_type.resource_name,
                "zombie" | "skeleton" | "spider" | "breeze"
            ) && e.pos.load().squared_distance_to_vec(point) < 196.
                && mob
                    .get_living_entity()
                    .is_some_and(|v| v.health.load() > 0.)
        }) {
            return Some(encode(stage));
        }
        if stage == 3 {
            for _ in 0..participants {
                let item = if rand::random::<bool>() {
                    if ominous {
                        Item::OMINOUS_TRIAL_KEY
                    } else {
                        Item::TRIAL_KEY
                    }
                } else if ominous {
                    Item::GOLDEN_CARROT
                } else {
                    Item::BAKED_POTATO
                };
                crate::block::drop_stack(self, &p.up(), ItemStack::new(1, item)).await;
            }
            return Some(1803);
        }
        let kind = match stage {
            0 => EntityType::ZOMBIE,
            1 => EntityType::SPIDER,
            _ if m.seed & 1 == 0 => EntityType::BREEZE,
            _ => EntityType::SKELETON,
        };
        let mut spawned = false;
        let count = (if ominous { 4 } else { 2 }) + participants - 1;
        for &(dx, dz) in [
            (-3., 2.),
            (3., 2.),
            (-1., 2.),
            (1., 2.),
            (-3., -2.),
            (3., -2.),
            (-1., -2.),
            (1., -2.),
        ]
        .iter()
        .take(count)
        {
            spawned |= self
                .spawn_checked_mob(kind, point.add_raw(dx, 0., dz), MobSource::Structure)
                .await;
        }
        Some(encode(stage + i32::from(spawned)))
    }
}
