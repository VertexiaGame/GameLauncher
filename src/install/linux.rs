use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};

use super::{SCHEMES, copy_executable, unix};

const DESKTOP_ENTRY: &str = "com.vertexia.launcher.desktop";

pub fn destination(_: &Path, data: &Path) -> PathBuf {
    data.join("launcher")
}

pub fn copy_launcher(source: &Path, destination: &Path, _version: &str) -> io::Result<()> {
    copy_executable(source, destination)
}

pub fn register(home: &Path, executable: &Path) -> io::Result<()> {
    let data = executable.ancestors().nth(2).expect("XDG data directory");
    let applications = data.join("applications");
    fs::create_dir_all(&applications)?;

    let directory = executable
        .parent()
        .expect("launcher installation directory")
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid desktop entry path"))?
        .replace('\\', "\\\\");
    let mime_types = SCHEMES.map(|scheme| format!("x-scheme-handler/{scheme}"));
    let mut desktop = tempfile::NamedTempFile::new_in(&applications)?;
    write!(
        desktop,
        "[Desktop Entry]\nType=Application\nName=VERTEXIA Launcher\nExec=/usr/bin/env ./launcher %u\nPath={directory}\nTerminal=false\nMimeType={};{};\n",
        mime_types[0], mime_types[1],
    )?;
    desktop.persist(applications.join(DESKTOP_ENTRY))?;

    for mime_type in mime_types {
        unix::run_command(Command::new("xdg-mime").args(["default", DESKTOP_ENTRY, &mime_type]))?;
    }
    unix::register_path(home, executable)
}
