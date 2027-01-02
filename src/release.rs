use std::{
    error::Error,
    fs::File,
    io::{self, Read, Seek, Write},
    path::Path,
    time::Duration,
};

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig, TlsProvider},
};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
pub struct Asset {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub digest: Option<String>,
    pub browser_download_url: String,
}

pub fn agent() -> Agent {
    Agent::config_builder()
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
        .into()
}

pub fn download(
    agent: &Agent,
    asset: &Asset,
    download_prefix: &str,
    directory: &Path,
    mut progress: impl FnMut(u8),
) -> Result<File> {
    if !asset.browser_download_url.starts_with(download_prefix) {
        return Err(io::Error::other("unexpected release download URL").into());
    }
    if asset.size == 0 {
        return Err(io::Error::other("the release asset is empty").into());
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
        return Err(io::Error::other("release download size did not match the release").into());
    }
    if let Some(expected) = &asset.digest {
        let checksum: String = digest
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if expected.strip_prefix("sha256:") != Some(checksum.as_str()) {
            return Err(
                io::Error::other("release download checksum did not match the release").into(),
            );
        }
    }
    archive.rewind()?;
    progress(100);
    Ok(archive)
}
