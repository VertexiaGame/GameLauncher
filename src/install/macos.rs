use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use super::unix;

const BUNDLE: &str = "VERTEXIA Launcher.app";
const EXECUTABLE: &str = "vertexia-launcher";
const ICON: &str = "icon.icns";
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

pub fn destination(home: &Path, _: &Path) -> PathBuf {
    home.join("Applications")
        .join(BUNDLE)
        .join("Contents/MacOS")
        .join(EXECUTABLE)
}

fn bundle(executable: &Path) -> Option<&Path> {
    executable.ancestors().nth(3).filter(|path| {
        path.extension().is_some_and(|ext| ext == "app")
            && path.join("Contents/Info.plist").is_file()
    })
}

pub fn copy_launcher(source: &Path, destination: &Path, version: &str) -> io::Result<()> {
    let destination = destination.ancestors().nth(3).expect("launcher app bundle");
    let applications = destination.parent().expect("user Applications directory");
    fs::create_dir_all(applications)?;
    let stage = tempfile::tempdir_in(applications)?;
    let staged_bundle = stage.path().join(BUNDLE);
    if let Some(source_bundle) = bundle(source) {
        unix::run_command(
            Command::new("/usr/bin/ditto")
                .arg(source_bundle)
                .arg(&staged_bundle),
        )?;
    } else {
        create_bundle(source, &staged_bundle, version)?;
        unix::run_command(
            Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-"])
                .arg(&staged_bundle),
        )?;
    }
    crate::files::replace_directory(stage, &staged_bundle, destination)
}

fn create_bundle(source: &Path, bundle: &Path, version: &str) -> io::Result<()> {
    let contents = bundle.join("Contents");
    let macos = contents.join("MacOS");
    let resources = contents.join("Resources");
    fs::create_dir_all(&macos)?;
    fs::create_dir_all(&resources)?;
    fs::copy(source, macos.join(EXECUTABLE))?;
    fs::write(
        resources.join(ICON),
        include_bytes!("../../icons/icon.icns"),
    )?;

    let mut info: plist::Dictionary =
        plist::from_bytes(include_bytes!("../../Info.plist")).map_err(io::Error::other)?;
    for (key, value) in [
        ("CFBundleName", "VERTEXIA Launcher"),
        ("CFBundleIdentifier", "com.vertexia.launcher"),
        ("CFBundlePackageType", "APPL"),
        ("CFBundleExecutable", EXECUTABLE),
        ("CFBundleIconFile", ICON),
        ("CFBundleShortVersionString", version),
        ("CFBundleVersion", version),
    ] {
        info.insert(key.into(), value.into());
    }
    plist::to_file_xml(contents.join("Info.plist"), &info).map_err(io::Error::other)
}

pub fn register(home: &Path, executable: &Path) -> io::Result<()> {
    let bundle = bundle(executable).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "missing launcher app bundle")
    })?;
    unix::run_command(Command::new(LSREGISTER).arg("-f").arg(bundle))?;
    unix::register_path(home, executable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn bare_executable_installs_bundle_metadata_and_url_schemes() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let source = fixture.path().join("download");
        fs::write(&source, b"launcher")?;
        fs::set_permissions(&source, fs::Permissions::from_mode(0o755))?;
        let executable = destination(fixture.path(), fixture.path());
        let app = executable.ancestors().nth(3).unwrap();
        create_bundle(&source, app, "1.2.3")?;
        assert_eq!(fs::read(&executable)?, b"launcher");
        assert_ne!(fs::metadata(&executable)?.permissions().mode() & 0o111, 0);
        assert_eq!(bundle(&executable), Some(app));
        let info: plist::Dictionary =
            plist::from_file(app.join("Contents/Info.plist")).map_err(io::Error::other)?;
        assert_eq!(info["CFBundleExecutable"].as_string(), Some(EXECUTABLE));
        assert_eq!(info["CFBundleVersion"].as_string(), Some("1.2.3"));
        let url_types = info["CFBundleURLTypes"].as_array().unwrap();
        let schemes = url_types[0].as_dictionary().unwrap()["CFBundleURLSchemes"]
            .as_array()
            .unwrap();
        assert_eq!(
            schemes
                .iter()
                .filter_map(plist::Value::as_string)
                .collect::<Vec<_>>(),
            crate::install::SCHEMES
        );
        Ok(())
    }
}
