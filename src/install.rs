use std::{
    env, fs,
    io::{self, Write},
    path::Path,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod performance;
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

#[cfg(windows)]
pub fn repair_studio_registration(home: &Path, local_data: &Path) -> io::Result<()> {
    let destination = platform::destination(home, &local_data.join("Vertexia"));
    platform::repair_studio_registration(&destination)
}

pub fn ensure_installed(
    home: &Path,
    local_data: &Path,
    on_install: impl FnOnce(),
) -> io::Result<()> {
    let data = local_data.join("Vertexia");
    let destination = platform::destination(home, &data);
    let report = performance::report_path(&destination);
    let marker = data.join("launcher-installed");
    if report.is_file() && destination.is_file() && is_current(&marker) {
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
        if !report.is_file() {
            performance::write_report(&report)?;
        }
        return Ok(());
    }

    let source = fs::canonicalize(env::current_exe()?)?;
    if fs::canonicalize(&destination).ok().as_ref() != Some(&source) {
        platform::copy_launcher(&source, &destination, VERSION)?;
    }
    platform::register(home, &destination)?;
    performance::write_report(&report)?;
    let mut staged_marker = tempfile::NamedTempFile::new_in(&data)?;
    writeln!(staged_marker, "{VERSION}")?;
    staged_marker.persist(marker)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_installation_gets_a_missing_performance_report() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let home = fixture.path();
        let data = home.join("Vertexia");
        let destination = platform::destination(home, &data);
        fs::create_dir_all(&data)?;
        fs::create_dir_all(destination.parent().unwrap())?;
        fs::write(&destination, b"launcher")?;
        fs::write(data.join("launcher-installed"), VERSION)?;

        ensure_installed(home, home, || ())?;
        let report = performance::report_path(&destination);
        let contents = fs::read_to_string(&report)?;
        let rating = contents
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("Rating: "))
            .and_then(|rating| rating.strip_suffix("/10"))
            .and_then(|rating| rating.parse::<u8>().ok());
        assert!(rating.is_some_and(|rating| rating <= 10));
        for component in ["CPU:", "GPU:", "RAM:", "Storage:"] {
            assert!(contents.lines().any(|line| line.starts_with(component)));
        }
        ensure_installed(home, home, || panic!("installation is already current"))?;
        assert_eq!(fs::read_to_string(report)?, contents);
        assert_eq!(fs::read(destination)?, b"launcher");
        Ok(())
    }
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
