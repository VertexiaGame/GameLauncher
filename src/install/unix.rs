use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::symlink,
    path::Path,
    process::Command,
};

pub fn register_path(home: &Path, executable: &Path) -> io::Result<()> {
    let bin = home.join(".local/bin");
    fs::create_dir_all(&bin)?;
    let command = bin.join("vertexia-launcher");
    match symlink(executable, &command) {
        Ok(()) => (),
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && fs::read_link(&command).is_ok_and(|target| target == executable) =>
        {
            ()
        }
        Err(error) => return Err(error),
    }

    if env::var_os("PATH").is_some_and(|path| env::split_paths(&path).any(|p| p == bin)) {
        return Ok(());
    }

    let shell = env::var_os("SHELL").unwrap_or_default();
    let shell = Path::new(&shell).file_name().and_then(|name| name.to_str());
    let path_entry = r#"case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH";; esac"#;
    let (profile, entry) = match shell {
        Some("fish") => {
            let config = env::var_os("XDG_CONFIG_HOME")
                .map(std::path::PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| home.join(".config"));
            let directory = config.join("fish/conf.d");
            fs::create_dir_all(&directory)?;
            (
                directory.join("vertexia.fish"),
                r#"fish_add_path "$HOME/.local/bin""#,
            )
        }
        Some("zsh") => {
            let directory = env::var_os("ZDOTDIR")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| home.to_path_buf());
            (directory.join(".zshrc"), path_entry)
        }
        Some("bash") if cfg!(target_os = "linux") => (home.join(".bashrc"), path_entry),
        Some("bash") => (
            [".bash_profile", ".bash_login", ".profile"]
                .map(|name| home.join(name))
                .into_iter()
                .find(|path| path.is_file())
                .unwrap_or_else(|| home.join(".profile")),
            path_entry,
        ),
        _ => (home.join(".profile"), path_entry),
    };

    match fs::read(&profile) {
        Ok(content)
            if content
                .split(|&byte| byte == b'\n')
                .any(|line| line == entry.as_bytes()) =>
        {
            return Ok(());
        }
        Ok(_) => (),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    let mut profile = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(profile)?;
    writeln!(profile, "\n{entry}")
}

pub fn run_command(command: &mut Command) -> io::Result<()> {
    let output = command.output().map_err(|error| {
        io::Error::other(format!(
            "{}: {error}",
            command.get_program().to_string_lossy()
        ))
    })?;
    if output.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "{} exited with {}: {}",
        command.get_program().to_string_lossy(),
        output.status,
        String::from_utf8_lossy(&output.stderr).trim(),
    )))
}
