# VERTEXIA Launcher

Download the launcher for your operating system and processor, then run it once to install it for your account and register website links. On Windows, open the `.exe`. On Linux and macOS, make the downloaded file executable with `chmod +x <filename>`, then run `./<filename>`. [Unstable releases](https://github.com/VertexiaGame/GameLauncher/releases)

The Windows launcher uses WebView2. The Linux launcher uses WebKitGTK 4.1 and `xdg-mime`.

Opening a Studio edit link from VERTEXIA starts the launcher. It checks for the newest game release for your platform, installs it if needed, and opens the requested game in Studio. Opening a `vertexia-client://` link uses the same release archive and starts the Client (`VertexiaClient.exe` on Windows), passing it the link. Launching the app normally opens VERTEXIA Games.

On startup, the launcher checks for a newer launcher version on the unstable channel before it opens VERTEXIA Games or starts the Client or Studio. If an update is available, it verifies the download, replaces the installed launcher, and restarts with the original website link. If the update check or download fails, the current launcher continues.

Build the release executable with `cargo build --locked --release`. On macOS, the executable installs an app bundle in `~/Applications` so that macOS can open website links in the launcher.

Pushes to `main` publish `unstable-<commit>` prereleases. Manual runs upload the same executables as Actions artifacts.

Bump the launcher version in `Cargo.toml`, `tauri.conf.json`, and `web/index.html` to distribute a self-update. The updater selects a compatible prerelease with a higher version than the running launcher.
