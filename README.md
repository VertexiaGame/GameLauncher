# VERTEXIA Launcher

Download and extract the archive for your operating system. Run the launcher once to install it for your account and register the website links. The current macOS archive contains the Intel app bundle. [Unstable releases](https://github.com/VertexiaGame/launcher/releases)

The Windows launcher uses WebView2. The Linux launcher uses WebKitGTK 4.1 and `xdg-mime`.

Opening a Studio edit link from VERTEXIA starts the launcher. It checks for the newest Studio release for your platform, installs it if needed, and opens the requested game in Studio. Launching the app normally opens VERTEXIA Games.

On Windows and Linux, build the release executable with `cargo build --locked --release`. On macOS, use Tauri to build the app bundle so macOS can deliver the website link to the launcher.

```sh
npm exec --yes --package=@tauri-apps/cli@2.13.1 -- tauri build --ci --bundles app -- --locked
```

Pushes to `main` publish `unstable-<commit>` prereleases. Manual runs build the same archives as Actions artifacts.
