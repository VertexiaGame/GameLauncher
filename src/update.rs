use std::{
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use semver::Version;
use serde::Deserialize;

use crate::{
    install,
    release::{self, Asset, Result},
};

const RELEASES: &str = "https://api.github.com/repos/VertexiaGame/GameLauncher/releases";
const DOWNLOADS: &str = "https://github.com/VertexiaGame/GameLauncher/releases/download/";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    name: Option<String>,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

pub fn prepare(
    home: &Path,
    local_data: &Path,
    mut status: impl FnMut(&str, Option<u8>),
) -> Result<Option<PathBuf>> {
    let Some(asset_name) = platform_asset(env::consts::OS, env::consts::ARCH) else {
        return Ok(None);
    };
    let data = local_data.join("Vertexia");
    let running = dunce::canonicalize(env::current_exe()?)?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(data.join("launcher-install.lock"))?;
    lock.lock()?;
    if let Some(installed) = install::newer_installation(home, &data) {
        return Ok(Some(installed));
    }

    status("Checking for launcher updates...", None);
    let agent = release::agent();
    let releases: Vec<Release> = agent
        .get(RELEASES)
        .config()
        .timeout_global(Some(Duration::from_secs(8)))
        .build()
        .query("per_page", "100")
        .header("Accept", "application/vnd.github+json")
        .call()?
        .body_mut()
        .read_json()?;
    let Some((version, tag, asset)) =
        newest_update(releases, &install::version_running(), asset_name)
    else {
        return Ok(None);
    };

    let mut file = release::download(
        &agent,
        &asset,
        &format!("{DOWNLOADS}{tag}/"),
        &data,
        |percent| {
            status("Downloading launcher update...", Some(percent));
        },
    )?;
    status("Installing launcher update...", None);
    let stage = tempfile::tempdir_in(&data)?;
    let source = stage.path().join(asset_name);
    {
        let mut executable = fs::File::create(&source)?;
        io::copy(&mut file, &mut executable)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            executable.set_permissions(fs::Permissions::from_mode(0o755))?;
        }
    }
    install::replace_launcher(home, &data, &running, &source, &version)
        .map(Some)
        .map_err(Into::into)
}

fn newest_update(
    releases: Vec<Release>,
    running: &Version,
    asset_name: &str,
) -> Option<(Version, String, Asset)> {
    releases
        .into_iter()
        .filter_map(|release| {
            let commit = release.tag_name.strip_prefix("unstable-")?;
            if release.draft
                || !release.prerelease
                || commit.len() != 40
                || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return None;
            }
            let version =
                Version::parse(release.name?.strip_prefix("VERTEXIA Launcher v")?).ok()?;
            if &version <= running || !version.pre.is_empty() || !version.build.is_empty() {
                return None;
            }
            let asset = release.assets.into_iter().find(|asset| {
                asset.name == asset_name
                    && asset
                        .digest
                        .as_deref()
                        .and_then(|digest| digest.strip_prefix("sha256:"))
                        .is_some_and(|digest| {
                            digest.len() == 64
                                && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
                        })
            })?;
            Some((version, release.tag_name, asset))
        })
        .max_by(|left, right| left.0.cmp(&right.0).then(left.2.id.cmp(&right.2.id)))
}

fn platform_asset(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("windows", "x86_64") => Some("VERTEXIA-Launcher-Windows-x86_64.exe"),
        ("linux", "x86_64") => Some("VERTEXIA-Launcher-Linux-x86_64"),
        ("macos", "aarch64") => Some("VERTEXIA-Launcher-macOS-aarch64"),
        ("macos", "x86_64") => Some("VERTEXIA-Launcher-macOS-x86_64"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_only_newer_compatible_unstable_releases_with_digests() {
        let package = platform_asset("windows", "x86_64").unwrap();
        let release = |version, name, draft, prerelease, digest| Release {
            tag_name: format!("unstable-{}", "a".repeat(40)),
            name: Some(format!("VERTEXIA Launcher v{version}")),
            draft,
            prerelease,
            assets: vec![Asset {
                id: 1,
                name,
                size: 1,
                digest,
                browser_download_url: String::new(),
            }],
        };
        let candidate = |version| {
            release(
                version,
                package.to_string(),
                false,
                true,
                Some(format!("sha256:{}", "a".repeat(64))),
            )
        };
        let mut wrong_platform = candidate("5.0.0");
        wrong_platform.assets[0].name = platform_asset("linux", "x86_64").unwrap().into();
        let mut stable = candidate("6.0.0");
        stable.prerelease = false;
        let mut draft = candidate("7.0.0");
        draft.draft = true;
        let mut unverified = candidate("8.0.0");
        unverified.assets[0].digest = None;
        let selected = newest_update(
            vec![
                candidate("0.1.4"),
                candidate("0.1.6"),
                candidate("0.1.5"),
                wrong_platform,
                stable,
                draft,
                unverified,
            ],
            &Version::new(0, 1, 5),
            package,
        )
        .unwrap();
        assert_eq!(selected.0, Version::new(0, 1, 6));
        assert!(newest_update(vec![candidate("0.1.5")], &Version::new(0, 1, 5), package).is_none());
    }
}
