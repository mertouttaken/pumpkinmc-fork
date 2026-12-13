use crate::entity::ai::goal::target_goal::TargetGoal;

use super::MobEntity;

pub struct Zombie;

impl Zombie {
    pub async fn make(mob: &MobEntity) {
        mob.goal(TargetGoal::new(35.0)).await;
    }
}
