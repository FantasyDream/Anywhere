//! Preparing a private local data file is an OS concern, independent of SQLite.
use anyhow::{ensure, Context, Result};
use std::{
    fs::{File, OpenOptions},
    io::Write as _,
    path::Path,
    sync::{Mutex, MutexGuard},
};

static REPLACE_LOCK: Mutex<()> = Mutex::new(());

fn replacement_lock() -> Result<MutexGuard<'static, ()>> {
    REPLACE_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("private replacement lock is poisoned"))
}

/// Replace a private data file with a synced temporary file in its own directory.
///
/// # Errors
/// Returns an error if the temporary file cannot be written, synced or persisted.
pub fn replace_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().context("private file needs a directory")?;
    let _guard = replacement_lock()?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    #[cfg(unix)]
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

pub fn open_private_file(path: &Path) -> Result<File> {
    if let Ok(metadata) = std::fs::symlink_metadata(path) {
        ensure!(
            metadata.file_type().is_file(),
            "private storage requires a regular file"
        );
    }
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    ensure!(
        file.metadata()?.is_file(),
        "private storage requires a regular file"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

pub fn prepare_file(path: &Path) -> Result<()> {
    open_private_file(path).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[cfg(unix)]
    #[test]
    fn existing_and_new_files_are_private_and_symlinks_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("history");
        prepare_file(&file).unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        prepare_file(&file).unwrap();
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let alias = directory.path().join("alias");
        symlink(&file, &alias).unwrap();
        assert!(prepare_file(&alias).is_err());
    }

    #[test]
    fn failed_replacement_cleans_up_only_its_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("occupied");
        std::fs::create_dir(&target).unwrap();
        let sentinel = target.join("keep");
        std::fs::write(&sentinel, b"existing").unwrap();

        assert!(replace_file(&target, b"replacement").is_err());
        assert_eq!(std::fs::read(sentinel).unwrap(), b"existing");
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    #[test]
    fn concurrent_replacements_only_publish_complete_private_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings");
        let original = vec![b'o'; 4096];
        let left = vec![b'l'; 4096];
        let right = vec![b'r'; 8192];
        replace_file(&path, &original).unwrap();

        std::thread::scope(|scope| {
            let first = scope.spawn(|| replace_file(&path, &left));
            let second = scope.spawn(|| replace_file(&path, &right));
            #[cfg(unix)]
            for _ in 0..16 {
                let current = std::fs::read(&path).unwrap();
                assert!(current == original || current == left || current == right);
            }
            first.join().unwrap().unwrap();
            second.join().unwrap().unwrap();
        });
        let result = std::fs::read(&path).unwrap();
        assert!(result == left || result == right);
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
        #[cfg(unix)]
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
