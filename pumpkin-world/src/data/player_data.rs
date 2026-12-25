use pumpkin_config::advanced_config;
use pumpkin_nbt::compound::NbtCompound;
use std::fs::{File, create_dir_all};
use std::io;
use std::path::PathBuf;
use uuid::Uuid;

/// Stores one compressed NBT file per player.
pub struct PlayerDataStorage {
    /// Path to the directory where player data is stored
    data_path: PathBuf,
    /// Whether player data saving is enabled
    save_enabled: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum PlayerDataError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    #[error("NBT error: {0}")]
    Nbt(String),
}

impl PlayerDataStorage {
    /// Creates a new `PlayerDataStorage` with the specified data path.
    pub fn new(data_path: impl Into<PathBuf>) -> Self {
        let path = data_path.into();
        if !path.exists() {
            if let Err(e) = create_dir_all(&path) {
                log::error!(
                    "Failed to create player data directory at {:?}: {}",
                    path,
                    e
                );
            }
        }

        Self {
            data_path: path,
            save_enabled: advanced_config().player_data.save_player_data,
        }
    }

    #[must_use]
    pub fn get_data_path(&self) -> &PathBuf {
        &self.data_path
    }

    #[must_use]
    pub fn is_save_enabled(&self) -> bool {
        self.save_enabled
    }

    pub fn set_save_enabled(&mut self, enabled: bool) {
        self.save_enabled = enabled;
    }

    /// Returns the path for a player's data file based on their UUID.
    pub fn get_player_data_path(&self, uuid: &Uuid) -> PathBuf {
        self.get_data_path().join(format!("{uuid}.dat"))
    }

    /// Missing profiles and disabled storage return false. Read failures propagate.
    pub fn load_player_data(&self, uuid: &Uuid) -> Result<(bool, NbtCompound), PlayerDataError> {
        // If player data saving is disabled, return empty data
        if !self.is_save_enabled() {
            return Ok((false, NbtCompound::new()));
        }

        let path = self.get_player_data_path(uuid);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                return Ok((false, NbtCompound::new()));
            }
            Err(e) => {
                log::error!("Failed to open player data file for {}: {}", uuid, e);
                return Err(PlayerDataError::Io(e));
            }
        };

        match pumpkin_nbt::nbt_compress::read_gzip_compound_tag(file) {
            Ok(nbt) => {
                log::debug!("Loaded player data for {} from disk", uuid);
                Ok((true, nbt))
            }
            Err(e) => {
                log::error!("Failed to read player data for {}: {}", uuid, e);
                Err(PlayerDataError::Nbt(e.to_string()))
            }
        }
    }

    /// Replace the profile only after the compressed NBT has been flushed.
    pub fn save_player_data(&self, uuid: &Uuid, data: NbtCompound) -> Result<(), PlayerDataError> {
        self.save_snapshot(uuid, &data)
    }

    pub fn save_snapshot(&self, uuid: &Uuid, data: &NbtCompound) -> Result<(), PlayerDataError> {
        // Skip saving if disabled in config
        if !self.is_save_enabled() {
            return Ok(());
        }

        let path = self.get_player_data_path(uuid);

        // Ensure parent directory exists
        if let Some(parent) = path.parent() {
            if let Err(e) = create_dir_all(parent) {
                log::error!("Failed to create player data directory for {}: {}", uuid, e);
                return Err(PlayerDataError::Io(e));
            }
        }

        super::write_atomic(&path, |file| {
            pumpkin_nbt::nbt_compress::write_gzip_compound_tag(data, file)
                .map_err(|e| io::Error::other(e.to_string()))
        })?;
        Ok(())
    }
}
