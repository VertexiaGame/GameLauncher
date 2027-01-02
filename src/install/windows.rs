use std::{
    env,
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, REG_EXPAND_SZ, REG_SZ},
    types::{FromRegValue, ToRegValue},
};

use super::{SCHEMES, copy_executable};

pub fn destination(_: &Path, data: &Path) -> PathBuf {
    data.join("launcher.exe")
}

pub fn copy_launcher(source: &Path, destination: &Path, _version: &str) -> io::Result<()> {
    copy_executable(source, destination)
}

pub fn register(_: &Path, executable: &Path) -> io::Result<()> {
    let user = RegKey::predef(HKEY_CURRENT_USER);
    if register_for_user(&user, executable)? {
        let area: Vec<u16> = "Environment\0".encode_utf16().collect();
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                area.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                100,
                std::ptr::null_mut(),
            );
        }
    }
    Ok(())
}

fn register_for_user(user: &RegKey, executable: &Path) -> io::Result<bool> {
    let (app, _) =
        user.create_subkey(r"Software\Microsoft\Windows\CurrentVersion\App Paths\launcher.exe")?;
    app.set_value("", &executable.as_os_str())?;

    register_schemes(user, executable)?;

    let (environment, _) = user.create_subkey("Environment")?;
    let directory = executable
        .parent()
        .expect("launcher installation directory");
    append_path(&environment, directory)
}

pub fn repair_protocol_registration(executable: &Path) -> io::Result<()> {
    register_schemes(&RegKey::predef(HKEY_CURRENT_USER), executable)
}

fn register_schemes(user: &RegKey, executable: &Path) -> io::Result<()> {
    for scheme in SCHEMES {
        register_scheme(user, scheme, executable)?;
    }
    Ok(())
}

fn register_scheme(user: &RegKey, scheme: &str, executable: &Path) -> io::Result<()> {
    let (key, _) = user.create_subkey(format!(r"Software\Classes\{scheme}"))?;
    let (handler, _) = key.create_subkey(r"shell\open\command")?;
    let mut command = OsString::from("\"");
    command.push(executable);
    command.push("\" \"%1\"");

    if key.get_value::<String, _>("URL Protocol").as_deref().ok() != Some("")
        || handler.get_value::<OsString, _>("").ok().as_ref() != Some(&command)
    {
        key.set_value("", &format!("URL:{scheme}"))?;
        key.set_value("URL Protocol", &"")?;
        handler.set_value("", &command)?;
    }
    Ok(())
}

fn append_path(environment: &RegKey, directory: &Path) -> io::Result<bool> {
    let (mut value, kind) = match environment.get_raw_value("Path") {
        Ok(raw) if matches!(raw.vtype, REG_SZ | REG_EXPAND_SZ) => {
            (OsString::from_reg_value(&raw)?, raw.vtype)
        }
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid user PATH type",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => (OsString::new(), REG_SZ),
        Err(error) => return Err(error),
    };
    if env::split_paths(&value).any(|path| {
        path == directory
            || path
                .to_string_lossy()
                .eq_ignore_ascii_case(&directory.to_string_lossy())
            || (kind == REG_EXPAND_SZ
                && path
                    .to_string_lossy()
                    .eq_ignore_ascii_case(r"%LOCALAPPDATA%\Vertexia"))
    }) {
        return Ok(false);
    }
    if !value.is_empty() && !value.as_encoded_bytes().ends_with(b";") {
        value.push(";");
    }
    value.push(env::join_paths([directory]).map_err(io::Error::other)?);
    let mut raw = value.to_reg_value();
    raw.vtype = kind;
    environment.set_raw_value("Path", &raw)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_preserves_path_and_quotes_protocol_commands() -> io::Result<()> {
        let fixture = tempfile::tempdir()?;
        let fixture_name = fixture.path().file_name().expect("fixture name");
        let key = format!(
            r"Software\VertexiaLauncherTest-{}",
            fixture_name.to_string_lossy()
        );
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let (root, _) = user.create_subkey(&key)?;
        let result = verify_registration(&root);
        drop(root);
        let cleanup = user.delete_subkey_all(key);
        result.and(cleanup)
    }

    fn verify_registration(root: &RegKey) -> io::Result<()> {
        let (environment, _) = root.create_subkey("Environment")?;
        let mut path = r"%USERPROFILE%\bin".to_reg_value();
        path.vtype = REG_EXPAND_SZ;
        environment.set_raw_value("Path", &path)?;
        let executable = Path::new(r"C:\Test User\Vertexia\launcher.exe");
        let first = register_for_user(root, executable)?;
        let second = register_for_user(root, executable)?;
        let studio_handler = root.open_subkey_with_flags(
            r"Software\Classes\vertexia-studio\shell\open\command",
            winreg::enums::KEY_SET_VALUE,
        )?;
        studio_handler.set_value("", &r#""C:\Studio\RaveEngineStudio.exe" "%1""#)?;
        root.delete_subkey_all(r"Software\Classes\vertexia-client")?;
        register_schemes(root, executable)?;

        let path = environment.get_raw_value("Path")?;
        let actual = OsString::from_reg_value(&path)?;
        if !first
            || second
            || path.vtype != REG_EXPAND_SZ
            || actual != r"%USERPROFILE%\bin;C:\Test User\Vertexia"
        {
            return Err(io::Error::other(
                "PATH was not preserved or was registered twice",
            ));
        }
        for scheme in SCHEMES {
            let key = root.open_subkey(format!(r"Software\Classes\{scheme}\shell\open\command"))?;
            let command: OsString = key.get_value("")?;
            if command != r#""C:\Test User\Vertexia\launcher.exe" "%1""# {
                return Err(io::Error::other("protocol command was not quoted"));
            }
        }
        Ok(())
    }
}
