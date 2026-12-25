use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

use super::unix;

const BUNDLE: &str = "VERTEXIA Launcher.app";
const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

pub fn destination(home: &Path, _: &Path) -> PathBuf {
    home.join("Applications")
        .join(BUNDLE)
        .join("Contents/MacOS/vertexia-launcher")
}

fn bundle(executable: &Path) -> io::Result<&Path> {
    executable
        .ancestors()
        .nth(3)
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "app")
                && path.join("Contents/Info.plist").is_file()
        })
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "run the macOS app bundle"))
}

pub fn copy_launcher(source: &Path, destination: &Path) -> io::Result<()> {
    let source = bundle(source)?;
    let destination = destination.ancestors().nth(3).expect("launcher app bundle");
    let applications = destination.parent().expect("user Applications directory");
    fs::create_dir_all(applications)?;
    let stage = tempfile::tempdir_in(applications)?;
    let staged_bundle = stage.path().join(BUNDLE);
    unix::run_command(
        Command::new("/usr/bin/ditto")
            .arg(source)
            .arg(&staged_bundle),
    )?;
    crate::files::replace_directory(stage, &staged_bundle, destination)
}

pub fn register(home: &Path, executable: &Path) -> io::Result<()> {
    unix::run_command(Command::new(LSREGISTER).arg("-f").arg(bundle(executable)?))?;
    unix::register_path(home, executable)
}
