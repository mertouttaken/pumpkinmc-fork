use super::{
    AdvancedConfiguration, CONFIG_ROOT_FOLDER, LoadConfiguration, Whitelist, advanced_config,
};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    sync::{Mutex, RwLock},
};
use uuid::Uuid;

static LIVE: RwLock<Option<Whitelist>> = RwLock::new(None);
static UPDATE: Mutex<()> = Mutex::new(());

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
        || matches!((Uuid::parse_str(a),Uuid::parse_str(b)),(Ok(x),Ok(y)) if x==y)
}
pub fn allows(name: &str, id: Uuid) -> bool {
    let live = LIVE.read().unwrap_or_else(|e| e.into_inner());
    let list = live
        .as_ref()
        .unwrap_or_else(|| &advanced_config().whitelist);
    !list.enabled
        || list
            .players
            .iter()
            .any(|p| p.eq_ignore_ascii_case(name) || Uuid::parse_str(p).ok() == Some(id))
}

#[derive(Clone, Copy)]
pub enum Action {
    On,
    Off,
    Add,
    Remove,
    List,
    Reload,
}

/// Serialize writers without holding the login read lock during file I/O.
pub fn manage(action: Action, target: Option<String>) -> Result<String, String> {
    let _guard = UPDATE.lock().unwrap_or_else(|e| e.into_inner());
    let current = LIVE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| advanced_config().whitelist.clone());
    if matches!(action, Action::List) {
        return Ok(format!(
            "Whitelist {} ({}): {}",
            if current.enabled { "on" } else { "off" },
            current.players.len(),
            current.players.join(", ")
        ));
    }
    let path = Path::new(CONFIG_ROOT_FOLDER).join(AdvancedConfiguration::get_path());
    let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let mut list = toml::from_str::<AdvancedConfiguration>(&raw)
        .map_err(|_| "Invalid features.toml, whitelist unchanged")?
        .whitelist;
    let mut doc = raw
        .parse::<toml_edit::DocumentMut>()
        .map_err(|_| "Invalid features.toml, whitelist unchanged")?;
    if matches!(action, Action::Reload) {
        // Startup defaults must never turn a missing access policy into a live opt-out.
        if doc
            .get("whitelist")
            .and_then(|table| table.get("enabled"))
            .and_then(toml_edit::Item::as_bool)
            .is_none()
        {
            return Err(
                "Missing boolean whitelist.enabled in features.toml, whitelist unchanged".into(),
            );
        }
    } else {
        if current != list {
            return Err("Whitelist changed on disk. Run /whitelist reload first".into());
        }
        match action {
            Action::On => list.enabled = true,
            Action::Off => list.enabled = false,
            Action::Add | Action::Remove => {
                let name = target.ok_or("Missing name or UUID")?;
                if list.players.iter().any(|p| same(p, &name)) {
                    if matches!(action, Action::Add) {
                        return Err("Already whitelisted".into());
                    }
                    list.players.retain(|p| !same(p, &name));
                } else if matches!(action, Action::Remove) {
                    return Err("Entry not found".into());
                } else if Uuid::parse_str(&name).is_ok()
                    || (1..=16).contains(&name.len())
                        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    list.players.push(name);
                } else {
                    return Err("Expected a player name or UUID".into());
                }
            }
            _ => unreachable!(),
        }
        if !doc.contains_key("whitelist") {
            doc["whitelist"] = toml_edit::Item::Table(toml_edit::Table::new());
        }
        let table = doc["whitelist"]
            .as_table_like_mut()
            .ok_or("Invalid whitelist table")?;
        if current.enabled != list.enabled || !table.contains_key("enabled") {
            table.insert("enabled", toml_edit::value(list.enabled));
        }
        if current.players != list.players {
            let players: toml_edit::Array = list.players.iter().map(String::as_str).collect();
            table.insert("players", toml_edit::value(players));
        }
        let output = doc.to_string();
        if toml::from_str::<AdvancedConfiguration>(&output)
            .map_err(|_| "Invalid whitelist update")?
            .whitelist
            != list
        {
            return Err("Whitelist update failed validation".into());
        }
        replace(&path, &raw, &output).map_err(|e| e.to_string())?;
    }
    let msg = format!(
        "Whitelist {} ({} entries)",
        if list.enabled { "on" } else { "off" },
        list.players.len()
    );
    *LIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(list);
    Ok(msg)
}
fn replace(path: &Path, original: &str, output: &str) -> io::Result<()> {
    let temp = path.with_extension(format!("toml.{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&temp)?;
    let result = (|| {
        f.set_permissions(fs::metadata(path)?.permissions())?;
        f.write_all(output.as_bytes())?;
        f.sync_all()?;
        drop(f);
        if fs::read_to_string(path)? != original {
            return Err(io::Error::other("Configuration changed while saving"));
        }
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
