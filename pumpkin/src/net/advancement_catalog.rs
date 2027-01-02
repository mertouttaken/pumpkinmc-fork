//! Runtime adapter for an operator's local Java 1.21.4 data. Never unpack the archive.
use super::*;
use pumpkin_data::tag::{RegistryKey, get_tag_values};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Read},
    path::PathBuf,
    sync::LazyLock,
};

pub(super) static CATALOG: LazyLock<Option<Catalog>> = LazyLock::new(|| {
    let path = std::env::var_os("PUMPKIN_JAVA_1214")
        .map(PathBuf::from)
        .or_else(|| {
            Some(
                PathBuf::from(std::env::var_os("APPDATA")?)
                    .join(".minecraft/versions/1.21.4/1.21.4.jar"),
            )
        })?;
    match Catalog::read(path) {
        Ok(c) => {
            log::info!(
                "Loaded {} advancement definitions and {} recipe mappings",
                c.nodes.len(),
                c.recipes.len()
            );
            Some(c)
        }
        Err(e) => {
            log::warn!("Local advancement catalog unavailable: {e}. Using built-in tasks.");
            None
        }
    }
});

struct Node {
    holder: AdvancementHolder,
    criteria: BTreeMap<String, Value>,
    xp: i32,
    announce: bool,
    recipes: Vec<i32>,
}
impl Node {
    fn complete(&self, earned: &HashMap<String, i64>) -> bool {
        self.holder
            .requirements
            .iter()
            .all(|group| group.iter().any(|k| earned.contains_key(k)))
    }
}

pub(super) struct Catalog {
    nodes: BTreeMap<String, Node>,
    events: HashMap<String, Vec<(String, String)>>,
    recipes: HashMap<i32, String>,
    inventory: HashMap<u16, Vec<(String, String)>>,
}
fn key(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}
fn strings(v: &Value) -> Vec<&str> {
    if let Some(s) = v.as_str() {
        vec![s]
    } else {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect()
    }
}
fn items(v: &Value) -> Vec<u16> {
    let mut out = Vec::new();
    for name in strings(v) {
        if let Some(tag) = name.strip_prefix('#') {
            if let Some(names) = get_tag_values(RegistryKey::Item, key(tag)) {
                out.extend(
                    names
                        .iter()
                        .filter_map(|n| Item::from_registry_key(key(n)).map(|i| i.id)),
                );
            }
        } else if let Some(i) = Item::from_registry_key(key(name)) {
            out.push(i.id);
        }
    }
    out
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Incompatible Java 1.21.4 advancement archive",
    )
}
impl Catalog {
    fn read(path: PathBuf) -> io::Result<Self> {
        let mut archive = zip::ZipArchive::new(std::fs::File::open(path)?)?;
        let mut data = BTreeMap::new();
        let mut recipes = HashMap::new();
        let local: HashMap<&Value, i32> = crate::net::recipes::DATA
            .iter()
            .enumerate()
            .map(|(n, v)| (v, n as i32))
            .collect();
        let mut budget = 32 * 1024 * 1024u64;
        // Skip unrelated game resources without opening each entry.
        let resources = archive
            .file_names()
            .filter(|path| {
                (path.starts_with("data/minecraft/advancement/")
                    || path.starts_with("data/minecraft/recipe/"))
                    && path.ends_with(".json")
            })
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for name in resources {
            let f = archive.by_name(&name)?;
            let Some(name) = name
                .strip_prefix("data/minecraft/")
                .and_then(|s| s.strip_suffix(".json"))
            else {
                continue;
            };
            let Some((kind, id)) = name.split_once('/') else {
                continue;
            };
            if !matches!(kind, "advancement" | "recipe") {
                continue;
            }
            if f.size() > 1024 * 1024 || id.len() > 256 || id.contains("..") {
                return Err(invalid());
            }
            let mut bytes = Vec::new();
            f.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
            budget = budget.checked_sub(bytes.len() as u64).ok_or_else(invalid)?;
            let value: Value = serde_json::from_slice(&bytes)?;
            let id = format!("minecraft:{id}");
            if kind == "recipe" {
                if let Some(index) = local.get(&value) {
                    recipes.insert(id, *index);
                }
            } else {
                data.insert(id, value);
            }
        }
        if data.len() != 1481
            || !data.contains_key(ROOT_ADVANCEMENT_ID)
            || recipes.len() != local.len()
        {
            return Err(invalid());
        }
        let mut c = Self {
            nodes: BTreeMap::new(),
            events: HashMap::new(),
            recipes: HashMap::new(),
            inventory: HashMap::new(),
        };
        let mut rows = HashMap::new();
        for (id, v) in &data {
            let parent_id = v["parent"].as_str().map(str::to_owned);
            let display = if let Some(d) = v.get("display") {
                let mut depth = 0;
                let mut parent = parent_id.as_deref();
                while let Some(p) = parent {
                    depth += 1;
                    if depth > 64 {
                        return Err(invalid());
                    }
                    parent = data.get(p).ok_or_else(invalid)?["parent"].as_str();
                }
                let row = rows
                    .entry((id.split('/').next().unwrap(), depth))
                    .or_insert(0);
                let y = *row as f32;
                *row += 1;
                Some(AdvancementDisplay {
                    title: TextComponent::translate(
                        d["title"]["translate"]
                            .as_str()
                            .ok_or_else(invalid)?
                            .to_owned(),
                        [],
                    ),
                    description: TextComponent::translate(
                        d["description"]["translate"]
                            .as_str()
                            .ok_or_else(invalid)?
                            .to_owned(),
                        [],
                    ),
                    icon_item_id: i32::from(
                        Item::from_registry_key(key(d["icon"]["id"]
                            .as_str()
                            .ok_or_else(invalid)?))
                        .ok_or_else(invalid)?
                        .id,
                    ),
                    frame_type: VarInt(match d["frame"].as_str() {
                        Some("challenge") => 1,
                        Some("goal") => 2,
                        _ => 0,
                    }),
                    background_texture: d["background"].as_str().map(str::to_owned),
                    show_toast: d["show_toast"].as_bool().unwrap_or(true),
                    hidden: d["hidden"].as_bool().unwrap_or(false),
                    x: depth as f32,
                    y,
                })
            } else {
                None
            };
            let criteria: BTreeMap<String, Value> = serde_json::from_value(v["criteria"].clone())?;
            let requirements: Vec<Vec<String>> = serde_json::from_value(v["requirements"].clone())?;
            if requirements.is_empty()
                || requirements
                    .iter()
                    .any(|g| g.is_empty() || g.iter().any(|k| !criteria.contains_key(k)))
            {
                return Err(invalid());
            }
            for (name, criterion) in &criteria {
                let trigger = key(criterion["trigger"].as_str().ok_or_else(invalid)?);
                if trigger == "inventory_changed" && criterion["conditions"].get("slots").is_some()
                {
                    c.events
                        .entry("inventory_slots".to_string())
                        .or_default()
                        .push((id.clone(), name.clone()));
                } else if trigger == "inventory_changed" {
                    for predicate in criterion["conditions"]["items"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        for item in items(&predicate["items"]) {
                            c.inventory
                                .entry(item)
                                .or_default()
                                .push((id.clone(), name.clone()));
                        }
                    }
                } else {
                    c.events
                        .entry(trigger.to_owned())
                        .or_default()
                        .push((id.clone(), name.clone()));
                }
            }
            let rewards: Vec<_> = strings(&v["rewards"]["recipes"])
                .into_iter()
                .filter_map(|r| recipes.get(r).copied())
                .collect();
            for &recipe in &rewards {
                c.recipes.insert(recipe, id.clone());
            }
            c.nodes.insert(
                id.clone(),
                Node {
                    holder: AdvancementHolder {
                        id: id.clone(),
                        parent_id,
                        display,
                        requirements,
                        sends_telemetry_event: false,
                    },
                    criteria,
                    xp: v["rewards"]["experience"]
                        .as_i64()
                        .unwrap_or(0)
                        .clamp(0, 100000) as i32,
                    recipes: rewards,
                    announce: v["display"]["announce_to_chat"].as_bool().unwrap_or(true),
                },
            );
        }
        Ok(c)
    }
    pub(super) fn holders(&self) -> Vec<AdvancementHolder> {
        self.nodes.values().map(|n| n.holder.clone()).collect()
    }
    pub(super) fn migrate(&self, p: &mut PlayerProgression) {
        for (id, map) in &mut p.progress {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            // Only convert criterion names written by the previous built-in tree.
            if !(id.starts_with("minecraft:story/")
                || matches!(
                    id.as_str(),
                    "minecraft:adventure/root"
                        | "minecraft:adventure/kill_a_mob"
                        | "minecraft:adventure/hero_of_the_village"
                ))
                || !map.keys().any(|k| {
                    matches!(
                        k.as_str(),
                        "event"
                            | "blocked"
                            | "cured"
                            | "enchanted"
                            | "dimension"
                            | "stronghold"
                            | "inventory"
                    )
                })
                || map.keys().any(|k| node.criteria.contains_key(k))
            {
                continue;
            }
            let Some(&ts) = map.values().min() else {
                continue;
            };
            if let Some(name) = node.holder.requirements.first().and_then(|g| g.first()) {
                map.insert(name.clone(), ts);
            }
        }
    }
    fn matches_event(c: &Value, trigger: &str, value: &str) -> bool {
        let Some(fields) = c.as_object() else {
            return c.is_null();
        };
        if fields.is_empty() {
            return true;
        }
        if trigger == "bred_animals"
            && fields.len() == 2
            && fields.contains_key("parent")
            && fields.contains_key("partner")
        {
            return ["parent", "partner"].iter().all(|&k| {
                let p = &c[k][0]["predicate"];
                p.as_object().is_some_and(|m| m.len() == 1)
                    && p["type"].as_str().is_some_and(|t| key(t) == value)
            });
        }
        if fields.len() != 1 {
            return false;
        }
        match trigger {
            "recipe_crafted" => c["recipe_id"].as_str().is_some_and(|id| key(id) == value),
            "construct_beacon" => value.parse::<i64>().is_ok_and(|level| {
                c["level"].as_i64() == Some(level)
                    || c["level"]["min"].as_i64().is_some_and(|min| level >= min)
            }),
            "placed_block" => c["location"].as_array().is_some_and(|conditions| {
                conditions.len() == 1
                    && conditions[0]["condition"] == "minecraft:block_state_property"
                    && conditions[0]["block"]
                        .as_str()
                        .is_some_and(|s| key(s) == value)
                    && conditions[0].get("properties").is_none()
            }),
            "player_hurt_entity" => c["damage"]["type"]["direct_entity"]["type"]
                .as_str()
                .is_some_and(|t| {
                    matches!(
                        (t, value),
                        ("#minecraft:arrows", "arrow") | ("minecraft:trident", "trident")
                    )
                }),
            "villager_trade" => c["player"][0]["predicate"]["location"]["position"]["y"]["min"]
                .as_f64()
                .is_some_and(|min| value.parse::<f64>().is_ok_and(|y| y >= min)),
            "consume_item" | "filled_bucket" | "used_totem" | "shot_crossbow"
            | "fishing_rod_hooked" => {
                c["item"].as_object().is_some_and(|m| m.len() == 1)
                    && Item::from_registry_key(value)
                        .is_some_and(|i| items(&c["item"]["items"]).contains(&i.id))
            }
            "changed_dimension" => c["to"].as_str().is_some_and(|s| key(s) == value),
            "enter_block" => c["block"].as_str().is_some_and(|s| key(s) == value),
            "location" => {
                c["player"].as_array().is_some_and(|a| a.len() == 1)
                    && c["player"][0]["predicate"]["location"]["biomes"]
                        .as_str()
                        .is_some_and(|s| key(s) == value)
            }
            "player_killed_entity" | "tame_animal" | "summoned_entity" | "bred_animals" => {
                let predicates = if trigger == "bred_animals" {
                    &c["child"]
                } else {
                    &c["entity"]
                };
                let pred = &predicates[0]["predicate"];
                predicates.as_array().is_some_and(|a| a.len() == 1)
                    && pred.as_object().is_some_and(|m| m.len() == 1)
                    && strings(&pred["type"]).iter().any(|s| key(s) == value)
            }
            _ => false,
        }
    }
}

impl Player {
    /// The caller has already validated and committed this specific action.
    pub(crate) async fn grant_action(&self, id: &str) {
        if let Some(cat) = CATALOG.as_ref()
            && let Some(node) = cat.nodes.get(id)
            && node.criteria.len() == 1
            && let Some(name) = node.criteria.keys().next()
        {
            self.apply_criteria(cat, vec![&(id.to_owned(), name.clone())])
                .await;
        }
    }

    pub(crate) async fn advancement_event(&self, trigger: &str, value: &str) {
        let Some(cat) = CATALOG.as_ref() else {
            return;
        };
        let Some(list) = cat.events.get(trigger) else {
            return;
        };
        let candidates = list.iter().filter(|(id, k)| {
            Catalog::matches_event(&cat.nodes[id].criteria[k]["conditions"], trigger, value)
        });
        self.apply_criteria(cat, candidates.collect()).await;
    }

    pub(super) async fn catalog_tick(&self, cat: &Catalog) {
        let mut owned = HashSet::new();
        let mut occupied = 0u64;
        let leather_boots;
        {
            let Ok(inv) = self.inventory.try_lock() else {
                return;
            };
            let slots = inv.item_slots();
            let armor = inv.armor_slots();
            leather_boots = armor
                .last()
                .is_some_and(|s| s.is_some_and(|i| i.item.id == Item::LEATHER_BOOTS.id));
            for s in slots
                .iter()
                .chain(armor.iter())
                .flatten()
                .copied()
                .chain(inv.offhand_slot())
            {
                if s.item_count > 0 {
                    owned.insert(s.item.id);
                    occupied += 1;
                }
            }
        }
        let mut matched = Vec::new();
        if let Some(entries) = cat.events.get("inventory_slots") {
            for entry in entries {
                let slots = &cat.nodes[&entry.0].criteria[&entry.1]["conditions"]["slots"];
                if slots["occupied"]["min"]
                    .as_u64()
                    .is_some_and(|min| occupied >= min)
                {
                    matched.push(entry);
                }
            }
        }
        for id in &owned {
            if let Some(entries) = cat.inventory.get(id) {
                for entry in entries {
                    let predicates = &cat.nodes[&entry.0].criteria[&entry.1]["conditions"]["items"];
                    if predicates.as_array().is_some_and(|ps| {
                        ps.len() == 1
                            || ps
                                .iter()
                                .all(|p| items(&p["items"]).iter().any(|i| owned.contains(i)))
                    }) {
                        matched.push(entry);
                    }
                }
            }
        }
        if let Some(entries) = cat.events.get("effects_changed") {
            let active = self.living_entity.active_effects.lock().await;
            for entry in entries {
                if let Some(required) =
                    cat.nodes[&entry.0].criteria[&entry.1]["conditions"]["effects"].as_object()
                    && !required.is_empty()
                    && required.iter().all(|(name, limits)| {
                        limits.as_object().is_some_and(|m| m.is_empty())
                            && pumpkin_data::entity::EffectType::from_name(key(name))
                                .is_some_and(|kind| active.contains_key(&kind))
                    })
                {
                    matched.push(entry);
                }
            }
        }
        let w = self.world().await;
        let at = self.living_entity.entity.block_pos.load();
        if leather_boots
            && self
                .living_entity
                .entity
                .on_ground
                .load(std::sync::atomic::Ordering::Relaxed)
            && crate::entity::ai::path::loaded_state(&w, at.down())
                .await
                .and_then(pumpkin_data::block::Block::from_state_id)
                .is_some_and(|b| b.name == "powder_snow")
        {
            self.grant_action("minecraft:adventure/walk_on_powder_snow_with_leather_boots")
                .await;
        }
        let (chunk, _) = at.chunk_and_chunk_relative_position();
        let section = (at.0.y.div_euclid(16) + 4) as usize;
        let biome = w
            .section_biome_id(chunk, section, at)
            .await
            .and_then(|id| pumpkin_registry::SYNCED_REGISTRIES.biome_name(id));
        let block = crate::entity::ai::path::loaded_state(&w, at)
            .await
            .and_then(pumpkin_data::block::Block::from_state_id);
        for (trigger, value) in [
            ("tick", ""),
            ("location", biome.map(key).unwrap_or("")),
            ("enter_block", block.map_or("", |b| b.name)),
            ("changed_dimension", w.dimension_type.name().path.as_ref()),
        ] {
            if let Some(entries) = cat.events.get(trigger) {
                for entry in entries {
                    if Catalog::matches_event(
                        &cat.nodes[&entry.0].criteria[&entry.1]["conditions"],
                        trigger,
                        value,
                    ) {
                        matched.push(entry);
                    }
                }
            }
        }
        self.apply_criteria(cat, matched).await;
    }

    pub(super) async fn apply_criteria(&self, cat: &Catalog, candidates: Vec<&(String, String)>) {
        if candidates.is_empty() {
            return;
        }
        let now = now_millis();
        let mut completed = Vec::new();
        let mut updates = BTreeMap::new();
        {
            let mut state = self.progression.lock().await;
            for (id, name) in candidates {
                let node = &cat.nodes[id];
                if state
                    .progress
                    .get(id)
                    .is_some_and(|m| m.contains_key(name) || node.complete(m))
                {
                    continue;
                }
                let earned = state.progress.entry(id.clone()).or_default();
                earned.insert(name.clone(), now);
                if node.complete(earned) {
                    completed.push(node);
                }
                updates.insert(
                    id.clone(),
                    earned
                        .iter()
                        .map(|(k, &t)| (k.clone(), Some(t)))
                        .collect::<Vec<_>>(),
                );
            }
        }
        if updates.is_empty() {
            return;
        }
        let progress = updates.into_iter().collect::<Vec<_>>();
        self.client
            .enqueue_packet(&CUpdateAdvancements {
                reset: false,
                added: &[],
                removed: &[],
                progress: &progress,
            })
            .await;
        let mut recipes = Vec::new();
        for node in completed {
            recipes.extend(node.recipes.iter().copied());
            if node.xp > 0 {
                self.add_experience_points(node.xp).await;
            }
            let Some(display) = &node.holder.display else {
                continue;
            };
            let world = self.world().await;
            if node.announce
                && world
                    .gamerules
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .announce_advancements
            {
                let mode = match display.frame_type.0 {
                    1 => "challenge",
                    2 => "goal",
                    _ => "task",
                };
                let msg = TextComponent::translate(
                    format!("chat.type.advancement.{mode}"),
                    [
                        TextComponent::text(self.gameprofile.name.clone()),
                        display.title.clone(),
                    ],
                );
                let viewers = world
                    .players
                    .read()
                    .await
                    .values()
                    .cloned()
                    .collect::<Vec<_>>();
                for p in viewers {
                    p.send_system_message(&msg).await;
                }
            }
        }
        if !recipes.is_empty() {
            self.send_new_recipes(&recipes).await;
        }
    }

    pub(crate) async fn locked_recipes(&self) -> HashSet<i32> {
        let Some(cat) = CATALOG.as_ref() else {
            return HashSet::new();
        };
        let state = self.progression.lock().await;
        cat.recipes
            .iter()
            .filter_map(|(&recipe, id)| {
                (!state
                    .progress
                    .get(id)
                    .is_some_and(|p| cat.nodes[id].complete(p)))
                .then_some(recipe)
            })
            .collect()
    }
    pub(crate) async fn unlock_recipe_criterion(&self, id: i32) {
        let Some(cat) = CATALOG.as_ref() else {
            return;
        };
        let Some(node) = cat.recipes.get(&id) else {
            return;
        };
        if let Some(entry) = cat
            .events
            .get("recipe_unlocked")
            .and_then(|rows| rows.iter().find(|(k, _)| k == node))
        {
            self.apply_criteria(cat, vec![entry]).await;
        }
    }

    pub(crate) async fn recipe_locked(&self, id: i32) -> bool {
        let Some(cat) = CATALOG.as_ref() else {
            return false;
        };
        let Some(node) = cat.recipes.get(&id) else {
            return false;
        };
        !self
            .progression
            .lock()
            .await
            .progress
            .get(node)
            .is_some_and(|p| cat.nodes[node].complete(p))
    }
}

pub(super) fn explicit(node: &str, criterion: &str) -> Option<(String, String)> {
    let definition = CATALOG.as_ref()?.nodes.get(node)?;
    let name = if definition.criteria.contains_key(criterion) {
        criterion
    } else if definition.criteria.len() == 1 {
        definition.criteria.keys().next()?.as_str()
    } else if node == "minecraft:adventure/root" && criterion == "event" {
        "killed_something"
    } else {
        return None;
    };
    Some((node.to_string(), name.to_owned()))
}
