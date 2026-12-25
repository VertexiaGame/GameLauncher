use std::{
    env, fs,
    io::{self, Write},
    path::Path,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
use windows as platform;

pub const SCHEMES: [&str; 2] = ["vertexia-client", "vertexia-studio"];
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn ensure_installed(
    home: &Path,
    local_data: &Path,
    on_install: impl FnOnce(),
) -> io::Result<()> {
    let data = local_data.join("Vertexia");
    let destination = platform::destination(home, &data);
    let marker = data.join("launcher-installed");
    if destination.is_file() && is_current(&marker) {
        return Ok(());
    }

    on_install();
    fs::create_dir_all(&data)?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(data.join("launcher-install.lock"))?;
    lock.lock()?;
    if destination.is_file() && is_current(&marker) {
        return Ok(());
    }

    let source = fs::canonicalize(env::current_exe()?)?;
    if fs::canonicalize(&destination).ok().as_ref() != Some(&source) {
        platform::copy_launcher(&source, &destination)?;
    }
    platform::register(home, &destination)?;
    let mut staged_marker = tempfile::NamedTempFile::new_in(&data)?;
    writeln!(staged_marker, "{VERSION}")?;
    staged_marker.persist(marker)?;
    Ok(())
}

fn is_current(marker: &Path) -> bool {
    let read_version = |version: &str| {
        let mut parts = version.trim().split('.');
        let version = (
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
            parts.next()?.parse::<u64>().ok()?,
        );
        parts.next().is_none().then_some(version)
    };
    fs::read_to_string(marker)
        .ok()
        .and_then(|version| read_version(&version))
        .is_some_and(|version| Some(version) >= read_version(VERSION))
}

#[cfg(not(target_os = "macos"))]
fn copy_executable(source: &Path, destination: &Path) -> io::Result<()> {
    let directory = destination
        .parent()
        .expect("launcher installation directory");
    let staged = tempfile::NamedTempFile::new_in(directory)?;
    fs::copy(source, staged.path())?;
    staged.persist(destination)?;
    Ok(())
}
