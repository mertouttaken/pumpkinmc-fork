use super::{EntityBase, NBTStorage, player::Player};
use async_trait::async_trait;
use crossbeam::atomic::AtomicCell;
use pumpkin_data::damage::DamageType;
use pumpkin_nbt::compound::NbtCompound;

pub struct HungerManager {
    /// The current hunger level.
    pub level: AtomicCell<u32>,
    /// The food saturation level.
    pub saturation: AtomicCell<f32>,
    pub exhaustion: AtomicCell<f32>,
    pub tick_timer: AtomicCell<u32>,
}

impl Default for HungerManager {
    fn default() -> Self {
        Self {
            level: AtomicCell::new(20),
            saturation: AtomicCell::new(5.0),
            exhaustion: AtomicCell::new(0.0),
            tick_timer: AtomicCell::new(0),
        }
    }
}

impl HungerManager {
    pub fn reset(&self) {
        self.level.store(20);
        self.saturation.store(5.0);
        self.exhaustion.store(0.0);
        self.tick_timer.store(0);
    }

    pub async fn tick(&self, player: &Player) {
        use pumpkin_util::{Difficulty, GameMode};
        if player.living_entity.health.load() <= 0.0
            || matches!(
                player.gamemode.load(),
                GameMode::Creative | GameMode::Spectator
            )
        {
            return;
        }
        let world = player.world().await;
        let difficulty = world.current_difficulty();
        let natural_regen = world
            .gamerules
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .natural_regeneration;
        let mut saturation = self.saturation.load();
        let mut level = self.level.load();
        let exhaustion = self.exhaustion.load();
        if exhaustion > 4.0 {
            self.exhaustion.store(exhaustion - 4.0);
            if saturation > 0.0 {
                saturation = (saturation - 1.0).max(0.0);
                self.saturation.store(saturation);
            } else if level > 0 && difficulty != Difficulty::Peaceful {
                level -= 1;
                self.level.store(level);
            }
        }
        if difficulty == Difficulty::Peaceful && natural_regen {
            let ticks = player
                .tick_counter
                .load(std::sync::atomic::Ordering::Relaxed);
            if ticks % 10 == 0 && level < 20 {
                level += 1;
                self.level.store(level);
            }
            if ticks % 20 == 0 && player.can_food_heal() {
                player.heal(1.0).await;
            }
        }
        if natural_regen && level >= 18 && player.can_food_heal() {
            let fast = level >= 20 && saturation > 0.0;
            self.tick_timer.fetch_add(1);
            if self.tick_timer.load() >= if fast { 10 } else { 80 } {
                let cost = if fast { saturation.min(6.0) } else { 6.0 };
                player.heal(cost / 6.0).await;
                self.add_exhausten(cost);
                self.tick_timer.store(0);
            }
        } else if level == 0 && difficulty != Difficulty::Peaceful {
            self.tick_timer.fetch_add(1);
            if self.tick_timer.load() >= 80 {
                let floor = match difficulty {
                    Difficulty::Hard => 0.0,
                    Difficulty::Normal => 1.0,
                    _ => 10.0,
                };
                if player.living_entity.health.load() > floor {
                    player.damage(1.0, DamageType::STARVE).await;
                }
                self.tick_timer.store(0);
            }
        } else {
            self.tick_timer.store(0);
        }
    }

    pub fn add_exhausten(&self, exhaustion: f32) {
        self.exhaustion
            .store((self.exhaustion.load() + exhaustion).min(40.0));
    }
}

#[async_trait]
impl NBTStorage for HungerManager {
    async fn write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.put_int("foodLevel", self.level.load() as i32);
        nbt.put_float("foodSaturationLevel", self.saturation.load());
        nbt.put_float("foodExhaustionLevel", self.exhaustion.load());
        nbt.put_int("foodTickTimer", self.tick_timer.load() as i32);
    }

    async fn read_nbt(&mut self, nbt: &mut NbtCompound) {
        self.level
            .store(nbt.get_int("foodLevel").unwrap_or(20).clamp(0, 20) as u32);
        self.saturation.store(
            nbt.get_float("foodSaturationLevel")
                .unwrap_or(5.0)
                .clamp(0.0, self.level.load() as f32),
        );
        self.exhaustion.store(
            nbt.get_float("foodExhaustionLevel")
                .unwrap_or(0.0)
                .clamp(0.0, 40.0),
        );
        self.tick_timer
            .store(nbt.get_int("foodTickTimer").unwrap_or(0).clamp(0, 80) as u32);
    }
}
