use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use pumpkin_data::item::Item;
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_protocol::{
    client::play::{
        AdvancementDisplay, AdvancementHolder, CAwardStats, CSelectAdvancementsTab,
        CSetTitleAnimation, CUpdateAdvancements, StatEntry,
    },
    codec::var_int::VarInt,
    ser::{NetworkReadExt, ReadingError},
};
use pumpkin_util::text::TextComponent;

use crate::entity::player::Player;

pub const STAT_MINED: i32 = 0;
pub const STAT_CRAFTED: i32 = 1;
pub const STAT_USED: i32 = 2;
pub const STAT_BROKEN: i32 = 3;
pub const STAT_PICKED_UP: i32 = 4;
pub const STAT_DROPPED: i32 = 5;
pub const STAT_KILLED: i32 = 6;
pub const STAT_KILLED_BY: i32 = 7;
pub const STAT_CUSTOM: i32 = 8;

// Java 1.21.4 custom stat registry indices.
pub const CUSTOM_STAT_PLAY_TIME: i32 = 1;
pub const CUSTOM_STAT_DEATHS: i32 = 28;

#[path = "advancement_catalog.rs"]
mod catalog;
use catalog::CATALOG;
const ROOT_ADVANCEMENT_ID: &str = "minecraft:story/root";
const ROOT_CRITERION: &str = "crafting_table";

pub(crate) fn has_catalog() -> bool {
    CATALOG.is_some()
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

fn default_advancements() -> Vec<AdvancementHolder> {
    let mut result = vec![AdvancementHolder {
        id: ROOT_ADVANCEMENT_ID.to_string(),
        parent_id: None,
        display: Some(AdvancementDisplay {
            title: TextComponent::translate("advancements.story.root.title", []),
            description: TextComponent::translate("advancements.story.root.description", []),
            icon_item_id: i32::from(Item::GRASS_BLOCK.id),
            frame_type: VarInt(0),
            background_texture: Some(
                "minecraft:textures/gui/advancements/backgrounds/stone.png".to_string(),
            ),
            show_toast: false,
            hidden: false,
            x: 0.0,
            y: 0.0,
        }),
        requirements: vec![vec![ROOT_CRITERION.to_string()]],
        sends_telemetry_event: false,
    }];
    for (key, parent, icon, x, y) in story_tasks() {
        result.push(AdvancementHolder {
            id: format!("minecraft:story/{key}"),
            parent_id: Some(format!("minecraft:story/{parent}")),
            display: Some(AdvancementDisplay {
                title: TextComponent::translate(format!("advancements.story.{key}.title"), []),
                description: TextComponent::translate(
                    format!("advancements.story.{key}.description"),
                    [],
                ),
                icon_item_id: i32::from(icon.id),
                frame_type: VarInt(
                    i32::from(matches!(key, "enter_the_end" | "cure_zombie_villager")) * 2,
                ),
                background_texture: None,
                show_toast: true,
                hidden: false,
                x,
                y,
            }),
            requirements: vec![vec![story_criterion(key).to_owned()]],
            sends_telemetry_event: false,
        });
    }
    for (key, icon, x, frame) in [
        ("root", Item::MAP, 0., 0),
        ("kill_a_mob", Item::IRON_SWORD, 1., 0),
        ("hero_of_the_village", Item::WHITE_BANNER, 1., 1),
    ] {
        result.push(AdvancementHolder {
            id: format!("minecraft:adventure/{key}"),
            parent_id: (key != "root").then(|| "minecraft:adventure/root".to_owned()),
            display: Some(AdvancementDisplay {
                title: TextComponent::translate(format!("advancements.adventure.{key}.title"), []),
                description: TextComponent::translate(
                    format!("advancements.adventure.{key}.description"),
                    [],
                ),
                icon_item_id: i32::from(icon.id),
                frame_type: VarInt(frame),
                background_texture: (key == "root").then(|| {
                    "minecraft:textures/gui/advancements/backgrounds/adventure.png".to_owned()
                }),
                show_toast: key != "root",
                hidden: key == "hero_of_the_village",
                x,
                y: if frame == 1 { 1. } else { 0. },
            }),
            requirements: vec![vec!["event".to_owned()]],
            sends_telemetry_event: false,
        });
    }
    result
}

fn story_criterion(key: &str) -> &'static str {
    match key {
        "deflect_arrow" => "blocked",
        "cure_zombie_villager" => "cured",
        "enchant_item" => "enchanted",
        "enter_the_nether" | "enter_the_end" => "dimension",
        "follow_ender_eye" => "stronghold",
        _ => "inventory",
    }
}

fn story_tasks() -> [(&'static str, &'static str, Item, f32, f32); 15] {
    [
        ("mine_stone", "root", Item::COBBLESTONE, 1., 0.),
        ("upgrade_tools", "mine_stone", Item::STONE_PICKAXE, 2., 0.),
        ("smelt_iron", "upgrade_tools", Item::IRON_INGOT, 3., 0.),
        ("iron_tools", "smelt_iron", Item::IRON_PICKAXE, 4., 0.),
        ("mine_diamond", "iron_tools", Item::DIAMOND, 5., 0.),
        (
            "shiny_gear",
            "mine_diamond",
            Item::DIAMOND_CHESTPLATE,
            6.,
            0.,
        ),
        ("enchant_item", "mine_diamond", Item::ENCHANTED_BOOK, 6., 1.),
        ("obtain_armor", "smelt_iron", Item::IRON_CHESTPLATE, 4., 2.),
        ("deflect_arrow", "obtain_armor", Item::SHIELD, 5., 2.),
        ("lava_bucket", "smelt_iron", Item::LAVA_BUCKET, 4., 4.),
        ("form_obsidian", "lava_bucket", Item::OBSIDIAN, 5., 4.),
        (
            "enter_the_nether",
            "form_obsidian",
            Item::FLINT_AND_STEEL,
            6.,
            4.,
        ),
        (
            "cure_zombie_villager",
            "enter_the_nether",
            Item::GOLDEN_APPLE,
            7.,
            3.,
        ),
        (
            "follow_ender_eye",
            "enter_the_nether",
            Item::ENDER_EYE,
            7.,
            5.,
        ),
        ("enter_the_end", "follow_ender_eye", Item::END_STONE, 8., 5.),
    ]
}

#[derive(Default)]
pub struct PlayerProgression {
    pub stats: HashMap<(i32, i32), i32>,
    pub custom_advancements: Vec<AdvancementHolder>,
    pub progress: HashMap<String, HashMap<String, i64>>,
    pub selected_tab: Option<String>,
}

impl PlayerProgression {
    pub fn increment_stat(&mut self, category: i32, stat_id: i32, delta: i32) {
        if delta <= 0 {
            return;
        }
        let entry = self.stats.entry((category, stat_id)).or_insert(0);
        *entry = entry.saturating_add(delta);
    }

    pub fn save_nbt(&self, nbt: &mut NbtCompound) {
        if !self.stats.is_empty() {
            let entries: Vec<NbtTag> = self
                .stats
                .iter()
                .map(|(&(cat, stat), &val)| {
                    let mut c = NbtCompound::new();
                    c.put_int("Category", cat);
                    c.put_int("Stat", stat);
                    c.put_int("Value", val);
                    NbtTag::Compound(c)
                })
                .collect();
            nbt.put("PumpkinStats", NbtTag::List(entries.into_boxed_slice()));
        }
        if !self.progress.is_empty() {
            let entries: Vec<NbtTag> = self
                .progress
                .iter()
                .map(|(adv_id, criteria)| {
                    let mut c = NbtCompound::new();
                    c.put_string("Id", adv_id.clone());
                    let crit_tags: Vec<NbtTag> = criteria
                        .iter()
                        .map(|(name, &achieved)| {
                            let mut cc = NbtCompound::new();
                            cc.put_string("Name", name.clone());
                            cc.put_long("Achieved", achieved);
                            NbtTag::Compound(cc)
                        })
                        .collect();
                    c.put("Criteria", NbtTag::List(crit_tags.into_boxed_slice()));
                    NbtTag::Compound(c)
                })
                .collect();
            nbt.put(
                "PumpkinAdvancements",
                NbtTag::List(entries.into_boxed_slice()),
            );
        }
        if let Some(tab) = &self.selected_tab {
            nbt.put_string("PumpkinAdvancementTab", tab.clone());
        }
    }

    pub fn load_nbt(&mut self, nbt: &NbtCompound) {
        self.stats.clear();
        if let Some(list) = nbt.get_list("PumpkinStats") {
            for tag in list {
                if let Some(c) = tag.extract_compound()
                    && let (Some(cat), Some(stat), Some(val)) =
                        (c.get_int("Category"), c.get_int("Stat"), c.get_int("Value"))
                    && val > 0
                {
                    self.stats.insert((cat, stat), val);
                }
            }
        }
        self.progress.clear();
        if let Some(list) = nbt.get_list("PumpkinAdvancements") {
            for tag in list {
                if let Some(c) = tag.extract_compound()
                    && let Some(id) = c.get_string("Id")
                    && let Some(criteria) = c.get_list("Criteria")
                {
                    let mut map = HashMap::new();
                    for ct in criteria {
                        if let Some(cc) = ct.extract_compound()
                            && let (Some(name), Some(achieved)) =
                                (cc.get_string("Name"), cc.get_long("Achieved"))
                        {
                            map.insert(name.to_string(), achieved);
                        }
                    }
                    if !map.is_empty() {
                        if id == ROOT_ADVANCEMENT_ID
                            && let Some(ts) = map.remove("join")
                        {
                            map.entry(ROOT_CRITERION.to_string()).or_insert(ts);
                        }
                        self.progress.insert(id.to_string(), map);
                    }
                }
            }
        }
        if let Some(cat) = CATALOG.as_ref() {
            cat.migrate(self);
        }
        self.selected_tab = nbt
            .get_string("PumpkinAdvancementTab")
            .map(ToString::to_string);
    }
}

impl Player {
    pub async fn increment_stat(&self, category: i32, stat_id: i32, delta: i32) {
        self.progression
            .lock()
            .await
            .increment_stat(category, stat_id, delta);
    }

    pub async fn send_stats(&self) {
        let stats: Vec<StatEntry> = {
            let guard = self.progression.lock().await;
            guard
                .stats
                .iter()
                .map(|(&(category_id, stat_id), &value)| StatEntry {
                    category_id: VarInt(category_id),
                    stat_id: VarInt(stat_id),
                    value: VarInt(value),
                })
                .collect()
        };
        self.client
            .enqueue_packet(&CAwardStats { stats: &stats })
            .await;
    }

    pub async fn set_title_animation(&self, fade_in: i32, stay: i32, fade_out: i32) {
        self.client
            .enqueue_packet(&CSetTitleAnimation {
                fade_in,
                stay,
                fade_out,
            })
            .await;
    }

    pub async fn select_advancements_tab(&self, tab: Option<String>) {
        self.progression.lock().await.selected_tab = tab.clone();
        self.client
            .enqueue_packet(&CSelectAdvancementsTab {
                tab_id: tab.as_deref(),
            })
            .await;
    }

    pub async fn send_advancements(&self, reset: bool) {
        let (added, progress, selected_tab) = {
            let guard = self.progression.lock().await;
            let mut added = CATALOG
                .as_ref()
                .map_or_else(default_advancements, |c| c.holders());
            added.extend(guard.custom_advancements.iter().cloned());
            let progress: Vec<(String, Vec<(String, Option<i64>)>)> = guard
                .progress
                .iter()
                .map(|(adv_id, criteria)| {
                    (
                        adv_id.clone(),
                        criteria
                            .iter()
                            .map(|(name, &ts)| (name.clone(), Some(ts)))
                            .collect(),
                    )
                })
                .collect();
            (added, progress, guard.selected_tab.clone())
        };
        self.client
            .enqueue_packet(&CUpdateAdvancements {
                reset,
                added: &added,
                removed: &[],
                progress: &progress,
            })
            .await;
        if let Some(tab) = selected_tab {
            self.client
                .enqueue_packet(&CSelectAdvancementsTab { tab_id: Some(&tab) })
                .await;
        }
    }

    pub(crate) async fn inventory_advancements(&self) {
        let dimension = self.world().await.dimension_type.name().path.to_string();
        let mut unlocked = Vec::new();
        if let Some(cat) = CATALOG.as_ref() {
            self.catalog_tick(cat).await;
        } else {
            let Ok(inv) = self.inventory.try_lock() else {
                return;
            };
            let slots = inv.item_slots();
            let armor = inv.armor_slots();
            let held = slots
                .iter()
                .chain(armor.iter())
                .flatten()
                .copied()
                .chain(inv.offhand_slot());
            if held.clone().any(|s| s.item.id == Item::CRAFTING_TABLE.id) {
                unlocked.push(("root", ROOT_CRITERION));
            }
            for (key, _, item, _, _) in story_tasks() {
                let criterion = story_criterion(key);
                let achieved = match criterion {
                    "dimension" => matches!(
                        (key, dimension.as_str()),
                        ("enter_the_nether", "the_nether") | ("enter_the_end", "the_end")
                    ),
                    "inventory" => held.clone().any(|s| {
                        s.item.id == item.id
                            || matches!(
                                (key, s.item.registry_key),
                                ("mine_stone", "blackstone" | "cobbled_deepslate")
                                    | (
                                        "obtain_armor",
                                        "iron_helmet" | "iron_leggings" | "iron_boots"
                                    )
                                    | (
                                        "shiny_gear",
                                        "diamond_helmet" | "diamond_leggings" | "diamond_boots"
                                    )
                            )
                    }),
                    _ => false,
                };
                if achieved {
                    unlocked.push((key, criterion));
                }
            }
        }
        let pos = self.living_entity.entity.block_pos.load().0;
        // The current generator stores stronghold floors at -38. Its ring index is cached.
        if dimension == "overworld"
            && (-38..=-28).contains(&pos.y)
            && !self
                .progression
                .lock()
                .await
                .progress
                .contains_key("minecraft:story/follow_ender_eye")
            && let Some([x, y, z]) = self.world().await.level.locate(
                "stronghold",
                pumpkin_util::math::vector2::Vector2::new(pos.x, pos.z),
            )
            && (pos.x - x).abs() <= 23
            && (pos.z - z).abs() <= 23
            && (y..=y + 10).contains(&pos.y)
        {
            unlocked.push(("follow_ender_eye", "stronghold"));
        }
        for (key, criterion) in unlocked {
            self.grant_advancement(&format!("minecraft:story/{key}"), criterion)
                .await;
        }
    }
    pub async fn grant_advancement(&self, id: &str, criterion: &str) {
        if let Some(cat) = CATALOG.as_ref()
            && let Some(entry) = catalog::explicit(id, criterion)
        {
            self.apply_criteria(cat, vec![&entry]).await;
            return;
        }
        let ts = now_millis();
        {
            let mut guard = self.progression.lock().await;
            let entry = guard.progress.entry(id.to_owned()).or_default();
            if entry.contains_key(criterion) {
                return;
            }
            entry.insert(criterion.to_owned(), ts);
        }
        if let Some((tab, key)) = id
            .strip_prefix("minecraft:")
            .and_then(|path| path.split_once('/'))
            && ((tab == "story" && story_tasks().iter().any(|row| row.0 == key))
                || (tab == "adventure" && matches!(key, "kill_a_mob" | "hero_of_the_village")))
        {
            if key == "hero_of_the_village" {
                self.add_experience_points(100).await;
            }
            let world = self.world().await;
            if world
                .gamerules
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .announce_advancements
            {
                let msg = TextComponent::translate(
                    if key == "hero_of_the_village" {
                        "chat.type.advancement.challenge"
                    } else if matches!(key, "enter_the_end" | "cure_zombie_villager") {
                        "chat.type.advancement.goal"
                    } else {
                        "chat.type.advancement.task"
                    },
                    [
                        TextComponent::text(self.gameprofile.name.clone()),
                        TextComponent::translate(format!("advancements.{tab}.{key}.title"), []),
                    ],
                );
                let online = world
                    .players
                    .read()
                    .await
                    .values()
                    .cloned()
                    .collect::<Vec<_>>();
                for viewer in online {
                    viewer.send_system_message(&msg).await;
                }
            }
        }
        let progress = [(id.to_string(), vec![(criterion.to_string(), Some(ts))])];
        self.client
            .enqueue_packet(&CUpdateAdvancements {
                reset: false,
                added: &[],
                removed: &[],
                progress: &progress,
            })
            .await;
    }

    pub async fn revoke_advancement(&self, id: &str) {
        let removed_entry = self.progression.lock().await.progress.remove(id);
        if let Some(criteria) = removed_entry {
            let progress = [(
                id.to_string(),
                criteria.into_keys().map(|k| (k, None)).collect(),
            )];
            self.client
                .enqueue_packet(&CUpdateAdvancements {
                    reset: false,
                    added: &[],
                    removed: &[],
                    progress: &progress,
                })
                .await;
        }
    }

    pub(crate) async fn handle_seen_advancements(
        &self,
        mut payload: &[u8],
    ) -> Result<(), ReadingError> {
        let action = payload.get_var_int()?.0;
        match action {
            0 => {
                let tab = payload.get_string_bounded(32767)?;
                if !payload.is_empty() {
                    return Err(ReadingError::Message(
                        "Trailing bytes in seen_advancements".into(),
                    ));
                }
                self.progression.lock().await.selected_tab = Some(tab);
            }
            1 => {
                if !payload.is_empty() {
                    return Err(ReadingError::Message(
                        "Trailing bytes in seen_advancements".into(),
                    ));
                }
                self.progression.lock().await.selected_tab = None;
            }
            _ => {
                return Err(ReadingError::Message(
                    "Invalid seen_advancements action".into(),
                ));
            }
        }
        Ok(())
    }
}
