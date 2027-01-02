use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use semver::Version;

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
pub fn repair_protocol_registration(home: &Path, local_data: &Path) -> io::Result<()> {
    let destination = platform::destination(home, &local_data.join("Vertexia"));
    platform::repair_protocol_registration(&destination)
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

    #[cfg(windows)]
    #[test]
    fn replaces_the_running_windows_launcher() -> io::Result<()> {
        const FIXTURE: &str = "VERTEXIA_TEST_SELF_REPLACE_FIXTURE";
        const TEST: &str = "install::tests::replaces_the_running_windows_launcher";
        let version = Version::new(1, 0, 0);
        let running = dunce::canonicalize(env::current_exe()?)?;
        if let Some(directory) = env::var_os(FIXTURE) {
            let directory = Path::new(&directory);
            return replace_launcher(
                directory,
                directory,
                &running,
                &directory.join("replacement.exe"),
                &version,
            )
            .map(|_| ());
        }

        let fixture = tempfile::tempdir()?;
        let destination = platform::destination(fixture.path(), fixture.path());
        fs::copy(&running, &destination)?;
        let replacement = fixture.path().join("replacement.exe");
        fs::copy(&running, &replacement)?;
        fs::OpenOptions::new()
            .append(true)
            .open(&replacement)?
            .write_all(b"replacement test")?;
        let status = std::process::Command::new(&destination)
            .args(["--exact", TEST])
            .env(FIXTURE, fixture.path())
            .status()?;
        assert!(status.success());
        assert_eq!(fs::read(destination)?, fs::read(replacement)?);
        assert_eq!(
            read_version(&fixture.path().join("launcher-installed")),
            Some(version)
        );
        Ok(())
    }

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
    read_version(marker).is_some_and(|version| version >= version_running())
}

pub fn version_running() -> Version {
    Version::parse(VERSION).expect("Cargo package version")
}

fn read_version(marker: &Path) -> Option<Version> {
    fs::read_to_string(marker)
        .ok()
        .and_then(|version| Version::parse(version.trim()).ok())
}

pub fn newer_installation(home: &Path, data: &Path) -> Option<PathBuf> {
    let destination = platform::destination(home, data);
    let version = read_version(&data.join("launcher-installed"))?;
    (destination.is_file() && version > version_running()).then_some(destination)
}

pub fn replace_launcher(
    home: &Path,
    data: &Path,
    running: &Path,
    source: &Path,
    version: &Version,
) -> io::Result<PathBuf> {
    let destination = platform::destination(home, data);
    let mut marker = tempfile::NamedTempFile::new_in(data)?;
    writeln!(marker, "{version}")?;
    marker.as_file().sync_all()?;

    #[cfg(windows)]
    if dunce::canonicalize(&destination).ok().as_deref() == Some(running) {
        self_replace::self_replace(source)?;
    } else {
        platform::copy_launcher(source, &destination, &version.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let _ = running;
        platform::copy_launcher(source, &destination, &version.to_string())?;
    }

    if let Err(error) = marker.persist(data.join("launcher-installed")) {
        eprintln!("could not save launcher version: {error}");
    }
    Ok(destination)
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
