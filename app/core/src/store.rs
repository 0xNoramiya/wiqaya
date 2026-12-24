//! JSON files on disk. A crash mid-write or a damaged file must never cost someone their reflections.

use serde::{Serialize, de::DeserializeOwned};
use std::io::{self, Write};
use std::{fs, path::Path};

/// Reads a file. A missing one gives the default. A damaged one is set aside, never overwritten.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(bytes) = fs::read(path) else { return T::default() };
    serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        let mut n = 1;
        let aside = loop {
            let p = path.with_extension(format!("damaged-{n}.json"));
            if !p.exists() {
                break p;
            }
            n += 1;
        };
        let _ = fs::rename(path, aside);
        T::default()
    })
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write(path, &serde_json::to_vec_pretty(value)?)
}

/// Writes beside the file, then swaps it in.
pub fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_damaged_file_is_kept() {
        let dir = std::env::temp_dir().join(format!("wiqaya-store-{}", std::process::id()));
        let file = dir.join("journal.json");
        assert_eq!(load::<Vec<u32>>(&file), Vec::<u32>::new());
        save(&file, &vec![1u32, 2]).unwrap();
        assert_eq!(load::<Vec<u32>>(&file), vec![1, 2]);
        fs::write(&file, b"[1, 2").unwrap();
        assert_eq!(load::<Vec<u32>>(&file), Vec::<u32>::new());
        assert_eq!(fs::read(dir.join("journal.damaged-1.json")).unwrap(), b"[1, 2");
        fs::remove_dir_all(dir).unwrap();
    }
}
