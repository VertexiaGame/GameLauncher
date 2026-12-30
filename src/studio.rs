mod archive;
mod uri;

use std::{
    error::Error,
    fs::{self, File},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tauri::Url;
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

const RELEASES: &str = "https://api.github.com/repos/VertexiaGame/RaveEngine-Game/releases";
const DOWNLOADS: &str = "https://github.com/VertexiaGame/RaveEngine-Game/releases/download/";
const STUDIO: &str = if cfg!(windows) {
    "VertexiaStudio.exe"
} else {
    "VertexiaStudio"
};
const PREVIOUS_STUDIO: &str = if cfg!(windows) {
    "VERTEXIAStudio.exe"
} else {
    "VERTEXIAStudio"
};
const LEGACY_STUDIO: &str = if cfg!(windows) {
    "RaveEngineStudio.exe"
} else {
    "RaveEngineStudio"
};
const STUDIO_NAMES: [&str; 3] = [STUDIO, PREVIOUS_STUDIO, LEGACY_STUDIO];
const PLATFORM: &str = std::env::consts::OS;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub fn edit_argument(url: &Url, executable: &Path) -> Option<String> {
    let api_base = std::env::var("VERTIGO_API_DOMAIN").unwrap_or_default();
    let api_base = api_base.trim().trim_end_matches('/');
    let game_id = uri::parse_edit_uri(
        url,
        if api_base.is_empty() {
            "https://vertexia.xyz"
        } else {
            api_base
        },
    )?;
    if executable.file_name()? == LEGACY_STUDIO {
        return Some(url.to_string());
    }
    Some(format!("--edit-game={game_id}"))
}

fn studio_executable(directory: &Path) -> Option<PathBuf> {
    STUDIO_NAMES
        .map(|name| directory.join(name))
        .into_iter()
        .find(|path| path.is_file())
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    published_at: Option<String>,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    id: u64,
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

pub fn prepare(root: &Path, mut status: impl FnMut(&str, Option<u8>)) -> Result<PathBuf> {
    fs::create_dir_all(root)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join(".update.lock"))?;
    lock.lock()?;

    status("Checking for Studio updates...", None);
    let agent: Agent = Agent::config_builder()
        .https_only(true)
        .user_agent("Vertexia-Launcher")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(1800)))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let (version, asset) = newest_build(&agent)?;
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
    let installed = studio_executable(&build);
    if recorded.trim() == version {
        if let Some(executable) = installed.as_ref() {
            return Ok(executable.clone());
        }
        if let Some(executable) = studio_executable(root) {
            return Ok(executable);
        }
    }

    let executable = if let Some(executable) = installed {
        executable
    } else {
        fs::create_dir_all(&builds)?;
        let file = download(&agent, &asset, &builds, |percent| {
            status("Downloading Studio...", Some(percent));
        })?;
        status("Installing Studio...", None);
        let stage = tempfile::tempdir_in(&builds)?;
        let payload = stage.path().join("payload");
        fs::create_dir(&payload)?;
        archive::extract(file, &asset.name, &payload)?;
        let executable = studio_executable(&payload)
            .ok_or_else(|| io::Error::other("the archive did not contain the Studio executable"))?;
        crate::files::replace_directory(stage, &payload, &build).map_err(|error| {
            io::Error::other(format!("could not publish the Studio build: {error}"))
        })?;
        build.join(executable.file_name().expect("Studio executable name"))
    };

    let mut staged_marker = tempfile::NamedTempFile::new_in(root)?;
    writeln!(staged_marker, "{version}")?;
    staged_marker.as_file().sync_all()?;
    staged_marker
        .persist(marker)
        .map_err(|error| io::Error::other(format!("could not write ver.txt: {error}")))?;
    Ok(executable)
}

fn newest_build(agent: &Agent) -> Result<(String, Asset)> {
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
            "no Studio release is published for {PLATFORM}/{}",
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

fn download(
    agent: &Agent,
    asset: &Asset,
    directory: &Path,
    mut progress: impl FnMut(u8),
) -> Result<File> {
    if !asset.browser_download_url.starts_with(DOWNLOADS) {
        return Err(io::Error::other("unexpected Studio download URL").into());
    }
    if asset.size == 0 {
        return Err(io::Error::other("the Studio release archive is empty").into());
    }
    progress(0);
    let mut archive = tempfile::tempfile_in(directory)?;
    let mut response = agent.get(&asset.browser_download_url).call()?;
    let mut body = response
        .body_mut()
        .as_reader()
        .take(asset.size.saturating_add(1));
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut downloaded = 0;
    let mut previous = 0;
    loop {
        let count = body.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let chunk = &buffer[..count];
        archive.write_all(chunk)?;
        digest.update(chunk);
        downloaded += count as u64;
        let percent = (u128::from(downloaded) * 100 / u128::from(asset.size)).min(99) as u8;
        if percent != previous {
            progress(percent);
            previous = percent;
        }
    }
    if downloaded != asset.size {
        return Err(io::Error::other("Studio download size did not match the release").into());
    }
    if let Some(expected) = &asset.digest {
        let checksum: String = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if expected.strip_prefix("sha256:") != Some(checksum.as_str()) {
            return Err(
                io::Error::other("Studio download checksum did not match the release").into(),
            );
        }
    }
    archive.rewind()?;
    progress(100);
    Ok(archive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forwards_the_edit_to_current_and_legacy_builds() -> Result<()> {
        let url = Url::parse("vertexia-studio://edit?game=17")?;
        assert_eq!(
            edit_argument(&url, Path::new(STUDIO)).as_deref(),
            Some("--edit-game=17")
        );
        assert_eq!(
            edit_argument(&url, Path::new(LEGACY_STUDIO)).as_deref(),
            Some(url.as_str())
        );
        Ok(())
    }

    #[test]
    fn finds_current_and_legacy_studio_archive_layouts() -> Result<()> {
        let payload = tempfile::tempdir()?;
        let legacy = payload.path().join(LEGACY_STUDIO);
        fs::write(&legacy, "")?;
        assert_eq!(studio_executable(payload.path()), Some(legacy));
        let current = payload.path().join(STUDIO);
        fs::write(&current, "")?;
        assert_eq!(studio_executable(payload.path()), Some(current));
        Ok(())
    }
}
