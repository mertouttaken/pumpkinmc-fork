use std::collections::{HashMap, HashSet};

use pumpkin_data::scoreboard::ScoreboardDisplaySlot;
use pumpkin_protocol::{
    NumberFormat,
    client::play::{
        CDisplayObjective, CResetScore, CSetPlayerTeam, CUpdateObjectives, CUpdateScore, Mode,
        RenderType, TeamInfo, TeamMethod,
    },
    codec::var_int::VarInt,
};
use pumpkin_util::text::TextComponent;

use crate::entity::player::Player;

use super::World;

#[derive(Default)]
pub struct Scoreboard {
    objectives: HashMap<String, ScoreboardObjective>,
    display_slots: HashMap<i32, String>,
    scores: HashMap<(String, String), ScoreboardScore>,
    teams: HashMap<String, ScoreboardTeam>,
}

impl Scoreboard {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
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
