use std::{fs, io, path::Path};

pub fn replace_directory(
    stage: tempfile::TempDir,
    staged: &Path,
    destination: &Path,
) -> io::Result<()> {
    let backup = stage.path().join("previous");
    if destination.exists() {
        fs::rename(destination, &backup)?;
    }
    if let Err(error) = fs::rename(staged, destination) {
        if backup.exists() {
            if let Err(restore) = fs::rename(&backup, destination) {
                let recovery = stage.keep();
                return Err(io::Error::other(format!(
                    "{error}; could not restore {}: {restore}",
                    recovery.join("previous").display(),
                )));
            }
        }
        return Err(error);
    }
    Ok(())
}
