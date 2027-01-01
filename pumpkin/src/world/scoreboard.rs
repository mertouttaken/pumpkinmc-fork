use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::Path,
};

use pumpkin_data::scoreboard::ScoreboardDisplaySlot;
use pumpkin_protocol::{
    NumberFormat,
    client::play::{
        CDisplayObjective, CResetScore, CSetPlayerTeam, CUpdateObjectives, CUpdateScore, Mode,
        RenderType, TeamInfo, TeamMethod,
    },
    codec::var_int::VarInt,
};
use pumpkin_util::text::{TextComponent, style::Style};
use serde::{Deserialize, Serialize};

use crate::entity::player::Player;

use super::World;

const SCOREBOARD_FILE: &str = "pumpkin-scoreboard-v1.json";

#[derive(Serialize, Deserialize)]
enum SavedNumberFormat {
    Blank,
    Styled(Style),
    Fixed(TextComponent),
}

impl From<&NumberFormat> for SavedNumberFormat {
    fn from(value: &NumberFormat) -> Self {
        match value {
            NumberFormat::Blank => Self::Blank,
            NumberFormat::Styled(style) => Self::Styled(style.clone()),
            NumberFormat::Fixed(text) => Self::Fixed(text.clone()),
        }
    }
}

impl From<SavedNumberFormat> for NumberFormat {
    fn from(value: SavedNumberFormat) -> Self {
        match value {
            SavedNumberFormat::Blank => Self::Blank,
            SavedNumberFormat::Styled(style) => Self::Styled(style),
            SavedNumberFormat::Fixed(text) => Self::Fixed(text),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct SavedObjective {
    name: String,
    display_name: TextComponent,
    render_type: u8,
    number_format: Option<SavedNumberFormat>,
}

#[derive(Serialize, Deserialize)]
struct SavedScore {
    entity_name: String,
    objective_name: String,
    value: i32,
    display_name: Option<TextComponent>,
    number_format: Option<SavedNumberFormat>,
}

#[derive(Serialize, Deserialize)]
struct SavedTeam {
    name: String,
    display_name: TextComponent,
    friendly_flags: u8,
    name_tag_visibility: String,
    collision_rule: String,
    color: i32,
    prefix: TextComponent,
    suffix: TextComponent,
    members: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct SavedScoreboard {
    objectives: Vec<SavedObjective>,
    display_slots: Vec<(i32, String)>,
    scores: Vec<SavedScore>,
    teams: Vec<SavedTeam>,
}

#[derive(Default)]
pub struct Scoreboard {
    objectives: HashMap<String, ScoreboardObjective>,
    display_slots: HashMap<i32, String>,
    scores: HashMap<(String, String), ScoreboardScore>,
    teams: HashMap<String, ScoreboardTeam>,
    failed: bool,
}

impl Scoreboard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn failed() -> Self {
        Self {
            failed: true,
            ..Self::default()
        }
    }

    pub fn load(world_path: &Path) -> io::Result<Self> {
        let path = world_path.join(SCOREBOARD_FILE);
        let data = match fs::read(&path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            res => res?,
        };
        let saved: SavedScoreboard = serde_json::from_slice(&data)?;
        let mut board = Self::default();
        for obj in saved.objectives {
            let render_type = match obj.render_type {
                1 => RenderType::Hearts,
                _ => RenderType::Integer,
            };
            board.objectives.insert(
                obj.name.clone(),
                ScoreboardObjective {
                    name: obj.name,
                    display_name: obj.display_name,
                    render_type,
                    number_format: obj.number_format.map(Into::into),
                },
            );
        }
        for (slot, obj) in saved.display_slots {
            if board.objectives.contains_key(&obj) {
                board.display_slots.insert(slot, obj);
            }
        }
        for score in saved.scores {
            if board.objectives.contains_key(&score.objective_name) {
                board.scores.insert(
                    (score.entity_name.clone(), score.objective_name.clone()),
                    ScoreboardScore {
                        entity_name: score.entity_name,
                        objective_name: score.objective_name,
                        value: VarInt(score.value),
                        display_name: score.display_name,
                        number_format: score.number_format.map(Into::into),
                    },
                );
            }
        }
        for team in saved.teams {
            board.teams.insert(
                team.name,
                ScoreboardTeam {
                    info: TeamInfo {
                        display_name: team.display_name,
                        friendly_flags: team.friendly_flags,
                        name_tag_visibility: team.name_tag_visibility,
                        collision_rule: team.collision_rule,
                        color: VarInt(team.color),
                        prefix: team.prefix,
                        suffix: team.suffix,
                    },
                    members: team.members.into_iter().collect(),
                },
            );
        }
        Ok(board)
    }

    pub fn save(&self, world_path: &Path) -> io::Result<()> {
        if self.failed {
            return Err(io::Error::other(
                "Refusing to overwrite unreadable scoreboard state",
            ));
        }
        let path = world_path.join(SCOREBOARD_FILE);
        if self.objectives.is_empty()
            && self.display_slots.is_empty()
            && self.scores.is_empty()
            && self.teams.is_empty()
        {
            if path.exists() {
                fs::remove_file(path)?;
            }
            return Ok(());
        }
        let saved = SavedScoreboard {
            objectives: self
                .objectives
                .values()
                .map(|o| SavedObjective {
                    name: o.name.clone(),
                    display_name: o.display_name.clone(),
                    render_type: o.render_type as u8,
                    number_format: o.number_format.as_ref().map(Into::into),
                })
                .collect(),
            display_slots: self
                .display_slots
                .iter()
                .map(|(&slot, obj)| (slot, obj.clone()))
                .collect(),
            scores: self
                .scores
                .values()
                .map(|s| SavedScore {
                    entity_name: s.entity_name.clone(),
                    objective_name: s.objective_name.clone(),
                    value: s.value.0,
                    display_name: s.display_name.clone(),
                    number_format: s.number_format.as_ref().map(Into::into),
                })
                .collect(),
            teams: self
                .teams
                .iter()
                .map(|(name, t)| SavedTeam {
                    name: name.clone(),
                    display_name: t.info.display_name.clone(),
                    friendly_flags: t.info.friendly_flags,
                    name_tag_visibility: t.info.name_tag_visibility.clone(),
                    collision_rule: t.info.collision_rule.clone(),
                    color: t.info.color.0,
                    prefix: t.info.prefix.clone(),
                    suffix: t.info.suffix.clone(),
                    members: t.members.iter().cloned().collect(),
                })
                .collect(),
        };
        fs::create_dir_all(world_path)?;
        let bytes = serde_json::to_vec(&saved)?;
        pumpkin_world::data::write_bytes_atomic(&path, &bytes)
    }

    #[must_use]
    pub fn has_objective(&self, name: &str) -> bool {
        self.objectives.contains_key(name)
    }

    #[must_use]
    pub fn objective_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.objectives.keys().cloned().collect();
        names.sort();
        names
    }

    #[must_use]
    pub fn get_score(&self, entity_name: &str, objective_name: &str) -> Option<i32> {
        self.scores
            .get(&(entity_name.to_string(), objective_name.to_string()))
            .map(|s| s.value.0)
    }

    #[must_use]
    pub fn team_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.teams.keys().cloned().collect();
        names.sort();
        names
    }

    #[must_use]
    pub fn team_members(&self, name: &str) -> Option<Vec<String>> {
        self.teams.get(name).map(|t| {
            let mut members: Vec<String> = t.members.iter().cloned().collect();
            members.sort();
            members
        })
    }

    #[must_use]
    pub fn get_team_info(&self, name: &str) -> Option<TeamInfo> {
        self.teams.get(name).map(|t| t.info.clone())
    }

    pub async fn create_objective(
        &mut self,
        world: &World,
        objective: ScoreboardObjective,
    ) -> bool {
        if self.objectives.contains_key(&objective.name) {
            return false;
        }
        let name = objective.name.clone();
        world
            .broadcast_packet_all(&CUpdateObjectives::new(
                name.clone(),
                Mode::Add,
                objective.display_name.clone(),
                objective.render_type,
                objective.number_format.clone(),
            ))
            .await;
        self.objectives.insert(name, objective);
        true
    }

    pub async fn set_display_slot_raw(
        &mut self,
        world: &World,
        slot_id: i32,
        objective_name: Option<String>,
    ) -> bool {
        let name = match objective_name {
            Some(ref obj) if self.objectives.contains_key(obj) => {
                self.display_slots.insert(slot_id, obj.clone());
                obj.clone()
            }
            Some(_) => return false,
            None => {
                self.display_slots.remove(&slot_id);
                String::new()
            }
        };
        world
            .broadcast_packet_all(&CDisplayObjective::from_raw(VarInt(slot_id), name))
            .await;
        true
    }

    pub async fn add_objective(&mut self, world: &World, objective: ScoreboardObjective) {
        if self.objectives.contains_key(&objective.name) {
            log::warn!(
                "Tried to create an objective which already exists: {}",
                &objective.name
            );
            return;
        }
        let name = objective.name.clone();
        world
            .broadcast_packet_all(&CUpdateObjectives::new(
                name.clone(),
                Mode::Add,
                objective.display_name.clone(),
                objective.render_type,
                objective.number_format.clone(),
            ))
            .await;
        self.objectives.insert(name.clone(), objective);
        self.set_display_slot(world, ScoreboardDisplaySlot::Sidebar, Some(name))
            .await;
    }

    pub async fn remove_objective(&mut self, world: &World, name: &str) -> bool {
        let Some(objective) = self.objectives.remove(name) else {
            return false;
        };
        self.scores.retain(|(_, obj), _| obj != name);
        self.display_slots.retain(|_, obj| obj != name);
        world
            .broadcast_packet_all(&CUpdateObjectives::new(
                objective.name,
                Mode::Remove,
                objective.display_name,
                objective.render_type,
                objective.number_format,
            ))
            .await;
        true
    }

    pub async fn set_display_slot(
        &mut self,
        world: &World,
        slot: ScoreboardDisplaySlot,
        objective_name: Option<String>,
    ) {
        let slot_id = slot as i32;
        let name = match objective_name {
            Some(ref obj) if self.objectives.contains_key(obj) => {
                self.display_slots.insert(slot_id, obj.clone());
                obj.clone()
            }
            Some(_) => return,
            None => {
                self.display_slots.remove(&slot_id);
                String::new()
            }
        };
        world
            .broadcast_packet_all(&CDisplayObjective::from_raw(VarInt(slot_id), name))
            .await;
    }

    pub async fn update_score(&mut self, world: &World, score: ScoreboardScore) {
        if !self.objectives.contains_key(&score.objective_name) {
            log::warn!(
                "Tried to place a score into an objective which does not exist: {}",
                &score.objective_name
            );
            return;
        }
        world
            .broadcast_packet_all(&CUpdateScore::new(
                score.entity_name.clone(),
                score.objective_name.clone(),
                score.value,
                score.display_name.clone(),
                score.number_format.clone(),
            ))
            .await;
        self.scores.insert(
            (score.entity_name.clone(), score.objective_name.clone()),
            score,
        );
    }

    pub async fn reset_score(
        &mut self,
        world: &World,
        entity_name: &str,
        objective_name: Option<&str>,
    ) {
        if let Some(objective) = objective_name {
            self.scores
                .remove(&(entity_name.to_string(), objective.to_string()));
        } else {
            self.scores.retain(|(entity, _), _| entity != entity_name);
        }
        world
            .broadcast_packet_all(&CResetScore::new(
                entity_name.to_string(),
                objective_name.map(str::to_string),
            ))
            .await;
    }

    pub async fn create_team(
        &mut self,
        world: &World,
        name: String,
        info: TeamInfo,
        members: Vec<String>,
    ) -> bool {
        if self.teams.contains_key(&name) {
            return false;
        }
        let mut unique = Vec::new();
        let mut set = HashSet::new();
        for member in members {
            if set.insert(member.clone()) {
                unique.push(member);
            }
        }
        world
            .broadcast_packet_all(&CSetPlayerTeam {
                name: &name,
                method: TeamMethod::Create {
                    info: &info,
                    entities: &unique,
                },
            })
            .await;
        self.teams
            .insert(name, ScoreboardTeam { info, members: set });
        true
    }

    pub async fn remove_team(&mut self, world: &World, name: &str) -> bool {
        if self.teams.remove(name).is_none() {
            return false;
        }
        world
            .broadcast_packet_all(&CSetPlayerTeam {
                name,
                method: TeamMethod::Remove,
            })
            .await;
        true
    }

    pub async fn update_team(&mut self, world: &World, name: &str, info: TeamInfo) -> bool {
        let Some(team) = self.teams.get_mut(name) else {
            return false;
        };
        team.info = info;
        world
            .broadcast_packet_all(&CSetPlayerTeam {
                name,
                method: TeamMethod::Update(&team.info),
            })
            .await;
        true
    }

    pub async fn add_team_members(
        &mut self,
        world: &World,
        name: &str,
        members: &[String],
    ) -> bool {
        if !self.teams.contains_key(name) {
            return false;
        }
        // Vanilla rule: an entity belongs to at most one team at a time.
        let mut removals: Vec<(String, Vec<String>)> = Vec::new();
        for (other_name, other_team) in &mut self.teams {
            if other_name == name {
                continue;
            }
            let removed: Vec<String> = members
                .iter()
                .filter(|m| other_team.members.remove(m.as_str()))
                .cloned()
                .collect();
            if !removed.is_empty() {
                removals.push((other_name.clone(), removed));
            }
        }
        for (other_name, removed) in removals {
            world
                .broadcast_packet_all(&CSetPlayerTeam {
                    name: &other_name,
                    method: TeamMethod::RemoveEntities(&removed),
                })
                .await;
        }
        let Some(team) = self.teams.get_mut(name) else {
            return false;
        };
        let added: Vec<String> = members
            .iter()
            .filter(|m| team.members.insert((*m).clone()))
            .cloned()
            .collect();
        if !added.is_empty() {
            world
                .broadcast_packet_all(&CSetPlayerTeam {
                    name,
                    method: TeamMethod::AddEntities(&added),
                })
                .await;
        }
        true
    }

    pub async fn empty_team(&mut self, world: &World, name: &str) -> Option<usize> {
        let team = self.teams.get_mut(name)?;
        let removed: Vec<String> = team.members.drain().collect();
        let count = removed.len();
        if !removed.is_empty() {
            world
                .broadcast_packet_all(&CSetPlayerTeam {
                    name,
                    method: TeamMethod::RemoveEntities(&removed),
                })
                .await;
        }
        Some(count)
    }

    pub async fn leave_team(&mut self, world: &World, members: &[String]) -> usize {
        let mut removals: Vec<(String, Vec<String>)> = Vec::new();
        let mut total = 0;
        for (team_name, team) in &mut self.teams {
            let removed: Vec<String> = members
                .iter()
                .filter(|m| team.members.remove(m.as_str()))
                .cloned()
                .collect();
            total += removed.len();
            if !removed.is_empty() {
                removals.push((team_name.clone(), removed));
            }
        }
        for (team_name, removed) in removals {
            world
                .broadcast_packet_all(&CSetPlayerTeam {
                    name: &team_name,
                    method: TeamMethod::RemoveEntities(&removed),
                })
                .await;
        }
        total
    }

    pub async fn remove_team_members(
        &mut self,
        world: &World,
        name: &str,
        members: &[String],
    ) -> bool {
        let Some(team) = self.teams.get_mut(name) else {
            return false;
        };
        let removed: Vec<String> = members
            .iter()
            .filter(|m| team.members.remove(m.as_str()))
            .cloned()
            .collect();
        if !removed.is_empty() {
            world
                .broadcast_packet_all(&CSetPlayerTeam {
                    name,
                    method: TeamMethod::RemoveEntities(&removed),
                })
                .await;
        }
        true
    }

    pub async fn sync_to_player(&self, player: &Player) {
        for objective in self.objectives.values() {
            player
                .client
                .enqueue_packet(&CUpdateObjectives::new(
                    objective.name.clone(),
                    Mode::Add,
                    objective.display_name.clone(),
                    objective.render_type,
                    objective.number_format.clone(),
                ))
                .await;
        }
        for (&slot, objective_name) in &self.display_slots {
            player
                .client
                .enqueue_packet(&CDisplayObjective::from_raw(
                    VarInt(slot),
                    objective_name.clone(),
                ))
                .await;
        }
        for score in self.scores.values() {
            player
                .client
                .enqueue_packet(&CUpdateScore::new(
                    score.entity_name.clone(),
                    score.objective_name.clone(),
                    score.value,
                    score.display_name.clone(),
                    score.number_format.clone(),
                ))
                .await;
        }
        for (name, team) in &self.teams {
            let members: Vec<String> = team.members.iter().cloned().collect();
            player
                .client
                .enqueue_packet(&CSetPlayerTeam {
                    name,
                    method: TeamMethod::Create {
                        info: &team.info,
                        entities: &members,
                    },
                })
                .await;
        }
    }
}

pub struct ScoreboardTeam {
    pub info: TeamInfo,
    pub members: HashSet<String>,
}

#[derive(Clone)]
pub struct ScoreboardObjective {
    name: String,
    display_name: TextComponent,
    render_type: RenderType,
    number_format: Option<NumberFormat>,
}

impl ScoreboardObjective {
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        display_name: TextComponent,
        render_type: RenderType,
        number_format: Option<NumberFormat>,
    ) -> Self {
        Self {
            name: name.into(),
            display_name,
            render_type,
            number_format,
        }
    }
}

#[derive(Clone)]
pub struct ScoreboardScore {
    entity_name: String,
    objective_name: String,
    value: VarInt,
    display_name: Option<TextComponent>,
    number_format: Option<NumberFormat>,
}

impl ScoreboardScore {
    #[must_use]
    pub fn new(
        entity_name: impl Into<String>,
        objective_name: impl Into<String>,
        value: VarInt,
        display_name: Option<TextComponent>,
        number_format: Option<NumberFormat>,
    ) -> Self {
        Self {
            entity_name: entity_name.into(),
            objective_name: objective_name.into(),
            value,
            display_name,
            number_format,
        }
    }
}
