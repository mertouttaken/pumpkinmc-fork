//! Recovery runs under session.lock, before reading level.dat or any sidecar.
//! Only the manifest rename commits a generation. A failed restore is replayable.
use super::{write_atomic, write_bytes_atomic};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const STORE: &str = ".pumpkin-checkpoints-v1";
const HEAD: &str = "session.json";
const SIDECARS: &[&str] = &[
    "level.dat",
    "level.dat_old",
    "pumpkin-admin-v1.json",
    "pumpkin-beacons-v1.json",
    "pumpkin-bossbars-v1.json",
    "pumpkin-furnaces-v1.json",
    "pumpkin-gamerules-v1.json",
    "pumpkin-interactive-v1.json",
    "pumpkin-pending-outputs-v1.json",
    "pumpkin-maps-v1.json",
    "pumpkin-mobs-v1.json",
    "pumpkin-scoreboard-v1.json",
    "pumpkin-signs.json",
    "pumpkin-spawners-v1.json",
    "pumpkin-villagers-v1.json",
];

#[derive(Serialize, Deserialize)]
struct Manifest {
    slot: u8,
    running: bool,
    files: BTreeMap<String, [u8; 32]>,
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn valid(key: &str) -> bool {
    if SIDECARS.contains(&key) {
        return true;
    }
    if let Some(id) = key
        .strip_prefix("playerdata/")
        .and_then(|s| s.strip_suffix(".dat"))
    {
        return uuid::Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id);
    }
    let mut parts = key.split('.');
    matches!(
        (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next()
        ),
        (
            Some("region/r"),
            Some(x),
            Some(z),
            Some("mca" | "linear"),
            None
        ) if x.parse::<i32>().is_ok() && z.parse::<i32>().is_ok()
    )
}

fn directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    if !fs::symlink_metadata(path)?.is_dir() {
        return Err(invalid("Unsafe checkpoint directory"));
    }
    Ok(())
}

fn list(root: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for &name in SIDECARS {
        match fs::symlink_metadata(root.join(name)) {
            Ok(meta) if meta.is_file() => names.push(name.to_owned()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
            _ => return Err(invalid("Unsafe world file")),
        }
    }
    for sub in ["region", "playerdata"] {
        let path = root.join(sub);
        directory(&path)?;
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let name = format!("{sub}/{}", entry.file_name().to_string_lossy());
            if valid(&name) {
                if !entry.file_type()?.is_file() {
                    return Err(invalid("Unsafe world entry"));
                }
                names.push(name);
            }
        }
    }
    Ok(names)
}

thread_local! {
    static IO_BUF: std::cell::RefCell<Vec<u8>> = std::cell::RefCell::new(vec![0; 128 * 1024]);
}

fn transfer(src: &Path, mut dst: impl Write) -> io::Result<[u8; 32]> {
    if !fs::symlink_metadata(src)?.is_file() {
        return Err(invalid("Unsafe checkpoint file"));
    }
    let mut reader = fs::File::open(src)?;
    let mut hash = Sha256::new();
    let mut copy_with = |buf: &mut [u8]| -> io::Result<()> {
        loop {
            let n = reader.read(buf)?;
            if n == 0 {
                return Ok(());
            }
            hash.update(&buf[..n]);
            dst.write_all(&buf[..n])?;
        }
    };
    IO_BUF.with(|cell| match cell.try_borrow_mut() {
        Ok(mut buf) => copy_with(&mut buf),
        Err(_) => {
            let mut fallback = vec![0; 128 * 1024];
            copy_with(&mut fallback)
        }
    })?;
    Ok(hash.finalize().into())
}

fn copy(src: &Path, dst: &Path, expected: Option<[u8; 32]>) -> io::Result<[u8; 32]> {
    let mut hash = [0; 32];
    write_atomic(dst, |file| {
        hash = transfer(src, file)?;
        if expected.is_some_and(|value| value != hash) {
            return Err(invalid("Checkpoint changed while restoring"));
        }
        Ok(())
    })?;
    Ok(hash)
}

fn read_head(root: &Path) -> io::Result<Option<Manifest>> {
    let store = root.join(STORE);
    directory(&store)?;
    let bytes = match fs::read(store.join(HEAD)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let head: Manifest = serde_json::from_slice(&bytes)?;
    if head.slot > 1 || head.files.keys().any(|s| !valid(s)) {
        return Err(invalid("Invalid checkpoint manifest"));
    }
    Ok(Some(head))
}

fn folder(root: &Path, slot: u8) -> io::Result<PathBuf> {
    let path = root.join(STORE).join(slot.to_string());
    directory(&path)?;
    directory(&path.join("region"))?;
    directory(&path.join("playerdata"))?;
    Ok(path)
}

fn publish(root: &Path, head: &Manifest) -> io::Result<()> {
    write_bytes_atomic(&root.join(STORE).join(HEAD), &serde_json::to_vec(head)?)
}

/// The caller must hold the simulation and chunk-save barriers for the full copy.
pub fn commit(root: &Path) -> io::Result<()> {
    snapshot(root, true)
}

// On shutdown the last region flush and the final sidecar writes can differ
// from the periodic checkpoint. Publish their hashes and clean flag together.
pub fn finish(root: &Path) -> io::Result<()> {
    snapshot(root, false)
}

fn snapshot(root: &Path, running: bool) -> io::Result<()> {
    let slot = read_head(root)?.map_or(0, |old| 1 - old.slot);
    let dest = folder(root, slot)?;
    let entries = list(root)?;
    // Hash and copy independent world files across CPU cores in parallel.
    let hashed: io::Result<Vec<(String, [u8; 32])>> = entries
        .into_par_iter()
        .map(|name| {
            let from = root.join(&name);
            let to = dest.join(&name);
            // Keep an unchanged copy in the inactive slot without re-writing and
            // syncing every cold region on every save. Never link live world files.
            let same_size_dest = match fs::symlink_metadata(&to) {
                Ok(to_meta) if to_meta.is_file() => {
                    let from_meta = fs::symlink_metadata(&from)?;
                    if !from_meta.is_file() {
                        return Err(invalid("Unsafe checkpoint file"));
                    }
                    from_meta.len() == to_meta.len()
                }
                Ok(_) => return Err(invalid("Unsafe checkpoint file")),
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(e),
            };
            let hash = if same_size_dest {
                let current = transfer(&from, io::sink())?;
                if transfer(&to, io::sink())? == current {
                    current
                } else {
                    copy(&from, &to, Some(current))?
                }
            } else {
                copy(&from, &to, None)?
            };
            Ok((name, hash))
        })
        .collect();
    let files: BTreeMap<String, [u8; 32]> = hashed?.into_iter().collect();
    let head = Manifest {
        slot,
        running,
        files,
    };
    // Detect a new or removed region/profile during the parallel snapshot.
    check_file_set(root, &head)?;
    publish(root, &head)
}

fn check_file_set(root: &Path, head: &Manifest) -> io::Result<()> {
    let names = list(root)?;
    if names.len() != head.files.len() || names.iter().any(|name| !head.files.contains_key(name)) {
        return Err(invalid("World file set changed during checkpoint"));
    }
    Ok(())
}

fn verify_files(root: &Path, head: &Manifest) -> io::Result<()> {
    head.files.par_iter().try_for_each(|(name, expected)| {
        if transfer(&root.join(name), io::sink())? != *expected {
            return Err(invalid(&format!(
                "Checkpoint verification failed for {name}"
            )));
        }
        Ok(())
    })
}

pub(crate) fn recover(root: &Path) -> io::Result<()> {
    let Some(mut head) = read_head(root)? else {
        return Ok(());
    };
    if !head.running {
        return Ok(());
    }
    let source = folder(root, head.slot)?;
    // Verify everything across CPU cores before touching even one live world file.
    verify_files(&source, &head)?;
    let current = list(root)?;
    let archive = root
        .join(STORE)
        .join(format!("interrupted-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&archive)?;
    for sub in ["region", "playerdata"] {
        fs::create_dir(archive.join(sub))?;
    }
    for name in current {
        let path = root.join(&name);
        if let Some(hash) = head.files.get(&name) {
            if transfer(&path, io::sink())? == *hash {
                continue;
            }
            copy(&path, &archive.join(name), None)?;
        } else {
            // Retain post-checkpoint creations outside the live namespace.
            fs::rename(path, archive.join(name))?;
        }
    }
    for (name, hash) in &head.files {
        let dst = root.join(name);
        if !dst.try_exists()? || archive.join(name).try_exists()? {
            copy(&source.join(name), &dst, Some(*hash))?;
        }
    }
    // Keep the original slot replayable until every restored live file has
    // been verified, including files previously skipped as unchanged.
    check_file_set(root, &head)?;
    verify_files(root, &head)?;
    head.running = false;
    publish(root, &head)?;
    log::warn!(
        "Recovered checkpoint {}. Interrupted files retained in {}",
        head.slot,
        archive.display()
    );
    Ok(())
}
