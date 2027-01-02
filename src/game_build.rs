use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::Deserialize;
use ureq::Agent;

use crate::{
    archive,
    release::{self, Asset, Result},
};

const RELEASES: &str = "https://api.github.com/repos/VertexiaGame/RaveEngine-Game/releases";
const DOWNLOADS: &str = "https://github.com/VertexiaGame/RaveEngine-Game/releases/download/";
pub const STUDIO: &str = if cfg!(windows) {
    "VertexiaStudio.exe"
} else {
    "VertexiaStudio"
};
const PREVIOUS_STUDIO: &str = if cfg!(windows) {
    "VERTEXIAStudio.exe"
} else {
    "VERTEXIAStudio"
};
pub const LEGACY_STUDIO: &str = if cfg!(windows) {
    "RaveEngineStudio.exe"
} else {
    "RaveEngineStudio"
};
const STUDIO_NAMES: [&str; 3] = [STUDIO, PREVIOUS_STUDIO, LEGACY_STUDIO];
const CLIENT: &str = if cfg!(windows) {
    "VertexiaClient.exe"
} else {
    "VertexiaClient"
};
const PLATFORM: &str = std::env::consts::OS;

#[derive(Clone, Copy)]
pub enum Application {
    Client,
    Studio,
}

impl Application {
    pub fn name(self) -> &'static str {
        match self {
            Self::Client => "Client",
            Self::Studio => "Studio",
        }
    }

    fn executable(self, directory: &Path) -> Option<PathBuf> {
        let names: &[&str] = match self {
            Self::Client => &[CLIENT],
            Self::Studio => &STUDIO_NAMES,
        };
        names
            .iter()
            .map(|name| directory.join(name))
            .find(|path| path.is_file())
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: Option<String>,
    draft: bool,
    assets: Vec<Asset>,
}

pub fn prepare(
    root: &Path,
    application: Application,
    mut status: impl FnMut(&str, Option<u8>),
) -> Result<PathBuf> {
    fs::create_dir_all(root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".update.lock"))?;
    lock.lock()?;

    let name = application.name();
    status(&format!("Checking for {name} updates..."), None);
    let agent = release::agent();
    let (version, asset) = newest_build(&agent, application)?;
    let marker = root.join("ver.txt");
    let recorded = match fs::read_to_string(&marker) {
        Ok(version) => version,
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) =>
        {
            String::new()
        }
        Err(error) => return Err(error.into()),
    };
    let builds = root.join("builds");
    let build = builds.join(asset.id.to_string());
    let installed = application.executable(&build);
    if recorded.trim() == version {
        if let Some(executable) = installed.as_ref() {
            return Ok(executable.clone());
        }
        if let Some(executable) = application.executable(root) {
            return Ok(executable);
        }
    }

    let executable = if let Some(executable) = installed {
        executable
    } else {
        fs::create_dir_all(&builds)?;
        let downloading = format!("Downloading {name}...");
        let file = release::download(&agent, &asset, DOWNLOADS, &builds, |percent| {
            status(&downloading, Some(percent));
        })?;
        status(&format!("Installing {name}..."), None);
        let stage = tempfile::tempdir_in(&builds)?;
        let payload = stage.path().join("payload");
        fs::create_dir(&payload)?;
        archive::extract(file, &asset.name, &payload, |path| {
            path == Path::new(CLIENT) || STUDIO_NAMES.iter().any(|name| path == Path::new(name))
        })?;
        let executable = application.executable(&payload).ok_or_else(|| {
            io::Error::other(format!("the archive did not contain the {name} executable"))
        })?;
        crate::files::replace_directory(stage, &payload, &build).map_err(|error| {
            io::Error::other(format!("could not publish the {name} build: {error}"))
        })?;
        build.join(executable.file_name().expect("game executable name"))
    };

    let mut staged_marker = tempfile::NamedTempFile::new_in(root)?;
    writeln!(staged_marker, "{version}")?;
    staged_marker.as_file().sync_all()?;
    staged_marker
        .persist(marker)
        .map_err(|error| io::Error::other(format!("could not write ver.txt: {error}")))?;
    Ok(executable)
}

fn newest_build(agent: &Agent, application: Application) -> Result<(String, Asset)> {
    const PER_PAGE: usize = 100;
    let mut newest: Option<(String, String, Asset)> = None;
    for page in 1.. {
        let releases: Vec<Release> = agent
            .get(RELEASES)
            .query("per_page", PER_PAGE.to_string())
            .query("page", page.to_string())
            .header("Accept", "application/vnd.github+json")
            .call()?
            .body_mut()
            .read_json()?;
        let last = releases.len() < PER_PAGE;
        for release in releases {
            let Some(published_at) = release.published_at else {
                continue;
            };
            if release.draft
                || newest
                    .as_ref()
                    .is_some_and(|(date, _, _)| date >= &published_at)
            {
                continue;
            }
            if let Some(asset) = release
                .assets
                .into_iter()
                .find(|asset| matches_platform(&asset.name))
            {
                newest = Some((published_at, release.tag_name, asset));
            }
        }
        if last {
            break;
        }
    }
    newest.map(|(_, tag, asset)| (tag, asset)).ok_or_else(|| {
        io::Error::other(format!(
            "no {} release is published for {PLATFORM}/{}",
            application.name(),
            std::env::consts::ARCH
        ))
        .into()
    })
}

fn matches_platform(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    match (PLATFORM, std::env::consts::ARCH) {
        ("windows", "x86_64" | "aarch64") => name == "raveengine-game-windows-release.zip",
        ("linux", "x86_64") => name == "raveengine-game-linux-release.tar.gz",
        ("macos", arch) => ["zip", "tar.gz"].into_iter().any(|extension| {
            name == format!("raveengine-game-macos-{arch}-release.{extension}")
                || (arch == "aarch64"
                    && name == format!("raveengine-game-macos-arm64-release.{extension}"))
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_requested_executable_in_a_shared_build() -> Result<()> {
        let payload = tempfile::tempdir()?;
        let legacy = payload.path().join(LEGACY_STUDIO);
        fs::write(&legacy, "")?;
        assert_eq!(Application::Studio.executable(payload.path()), Some(legacy));
        assert_eq!(Application::Client.executable(payload.path()), None);
        let current = payload.path().join(STUDIO);
        let client = payload.path().join(CLIENT);
        fs::write(&current, "")?;
        fs::write(&client, "")?;
        assert_eq!(
            Application::Studio.executable(payload.path()),
            Some(current)
        );
        assert_eq!(Application::Client.executable(payload.path()), Some(client));
        Ok(())
    }
}
