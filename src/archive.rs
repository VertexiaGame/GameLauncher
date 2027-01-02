use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

use crate::release::Result;

pub fn extract(
    file: File,
    name: &str,
    directory: &Path,
    executable: impl Fn(&Path) -> bool,
) -> Result<()> {
    if name.to_ascii_lowercase().ends_with(".zip") {
        return extract_zip(file, directory, executable);
    }
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let Some(path) = archive_path(&entry.path()?)? else {
            continue;
        };
        let mode = entry.header().mode()?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            create_directory(&directory.join(path))?;
        } else if kind.is_file() {
            write_file(directory, &path, &mut entry, mode, &executable)?;
        } else {
            return Err(io::Error::other("unexpected entry type in release archive").into());
        }
    }
    Ok(())
}

fn extract_zip(file: File, directory: &Path, executable: impl Fn(&Path) -> bool) -> Result<()> {
    let mut archive = zip::ZipArchive::new(file)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let path = entry
            .enclosed_name()
            .ok_or_else(|| io::Error::other("invalid ZIP entry path"))?;
        let Some(path) = archive_path(&path)? else {
            continue;
        };
        if entry.is_symlink() {
            return Err(io::Error::other("unexpected link in release archive").into());
        }
        if entry.is_dir() {
            create_directory(&directory.join(path))?;
        } else {
            let mode = entry.unix_mode().unwrap_or(0o644);
            write_file(directory, &path, &mut entry, mode, &executable)?;
        }
    }
    Ok(())
}

fn archive_path(path: &Path) -> io::Result<Option<PathBuf>> {
    let mut relative = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => relative.push(name),
            Component::CurDir => (),
            _ => return Err(io::Error::other("unsafe entry path in release archive")),
        }
    }
    Ok((!relative.as_os_str().is_empty()).then_some(relative))
}

fn write_file(
    directory: &Path,
    path: &Path,
    reader: &mut impl Read,
    mode: u32,
    executable: &impl Fn(&Path) -> bool,
) -> io::Result<()> {
    let destination = directory.join(path);
    create_directory(destination.parent().expect("archive file directory"))?;
    let mut write = || -> io::Result<File> {
        let mut file = File::create_new(&destination)?;
        io::copy(reader, &mut file)?;
        Ok(file)
    };
    let _file = write().map_err(|error| {
        io::Error::other(format!("could not extract {}: {error}", path.display()))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable(path) { mode | 0o700 } else { mode };
        _file.set_permissions(fs::Permissions::from_mode(mode & 0o777))?;
    }
    #[cfg(not(unix))]
    let _ = (mode, executable);
    Ok(())
}

fn create_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
        .map_err(|error| io::Error::other(format!("could not create {}: {error}", path.display())))
}
