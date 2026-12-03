//! First launch of RustyCode: bring the user's settings, drafts and window position across from the old
//! "OpenCode Tauri" folder. Copy only, never overwrite, never delete: the old folder stays as a backup.
use std::path::Path;

/// The old app's identifier, so its folder can be found next to the new one.
pub const OLD_IDENTIFIER: &str = "dev.iandrummond.opencode-tauri";

/// Files that make up the user's data (the sqlite file with its write-ahead companions).
const FILES: [&str; 5] = ["desktop.sqlite", "desktop.sqlite-wal", "desktop.sqlite-shm", "settings.json", ".window-state.json"];

/// Copies the data files from `old` to `new` when `new` holds no database yet. Returns how many files were copied.
pub fn copy_from_old(old: &Path, new: &Path) -> std::io::Result<usize> {
    if new.join("desktop.sqlite").exists() || !old.join("desktop.sqlite").exists() {
        return Ok(0);
    }
    std::fs::create_dir_all(new)?;
    let mut copied = 0;
    for name in FILES {
        let (from, to) = (old.join(name), new.join(name));
        if from.is_file() && !to.exists() {
            std::fs::copy(&from, &to)?;
            copied += 1;
        }
    }
    Ok(copied)
}

/// The old app's folder, a sibling of the new one (macOS keeps both under Application Support).
pub fn old_dir(new: &Path) -> Option<std::path::PathBuf> {
    Some(new.parent()?.join(OLD_IDENTIFIER))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rustycode-migrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn copies_data_and_leaves_the_old_folder_whole() {
        let root = dir("copy");
        let (old, new) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        for f in ["desktop.sqlite", "settings.json", ".window-state.json"] {
            std::fs::write(old.join(f), f).unwrap();
        }
        assert_eq!(copy_from_old(&old, &new).unwrap(), 3);
        assert_eq!(std::fs::read_to_string(new.join("settings.json")).unwrap(), "settings.json");
        assert!(old.join("desktop.sqlite").exists());
    }

    #[test]
    fn never_overwrites_an_existing_database() {
        let root = dir("keep");
        let (old, new) = (root.join("old"), root.join("new"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("desktop.sqlite"), "old").unwrap();
        std::fs::write(new.join("desktop.sqlite"), "new").unwrap();
        assert_eq!(copy_from_old(&old, &new).unwrap(), 0);
        assert_eq!(std::fs::read_to_string(new.join("desktop.sqlite")).unwrap(), "new");
    }

    #[test]
    fn does_nothing_when_there_is_no_old_data() {
        let root = dir("none");
        assert_eq!(copy_from_old(&root.join("old"), &root.join("new")).unwrap(), 0);
        assert!(!root.join("new").exists());
    }
}
