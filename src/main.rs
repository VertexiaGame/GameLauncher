#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod files;
mod install;
mod studio;

use std::{
    env,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use tauri::{Manager, Url, Webview, webview::PageLoadEvent};

const GAMES_URL: &str = "https://vertexia.xyz/games";
static STUDIO_LAUNCHING: AtomicBool = AtomicBool::new(false);

enum Route {
    Games,
    Client,
    Studio,
}

impl Route {
    fn from_url(url: &Url) -> Option<Self> {
        match url.scheme() {
            "vertexia-client" => Some(Self::Client),
            "vertexia-studio" => Some(Self::Studio),
            _ => None,
        }
    }
}

fn main() {
    let route = env::args_os()
        .skip(1)
        .find_map(|argument| Route::from_url(&Url::parse(argument.to_str()?).ok()?))
        .unwrap_or(Route::Games);
    let pending_route = Arc::new(Mutex::new(Some(route)));
    let startup_route = Arc::clone(&pending_route);
    let started = AtomicBool::new(false);

    tauri::Builder::default()
        .on_page_load(move |webview, payload| {
            if payload.event() != PageLoadEvent::Finished || started.swap(true, Ordering::Relaxed) {
                return;
            }
            let webview = webview.clone();
            let route = Arc::clone(&startup_route);
            tauri::async_runtime::spawn_blocking(move || launch(webview, &route));
        })
        .build(tauri::generate_context!())
        .expect("could not build the VERTEXIA launcher")
        .run(move |_app, _event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _event {
                if let Some(route) = urls.iter().find_map(Route::from_url) {
                    let mut pending = pending_route.lock().expect("launch route");
                    if pending.is_some() {
                        *pending = Some(route);
                    } else if matches!(route, Route::Studio) {
                        if let Some(window) = _app.get_webview_window("main") {
                            let webview = window.as_ref().clone();
                            tauri::async_runtime::spawn_blocking(move || launch_studio(&webview));
                        }
                    }
                }
            }
        });
}

fn launch(webview: Webview, pending_route: &Mutex<Option<Route>>) {
    if let Err(error) = install_launcher(&webview) {
        set_status(
            &webview,
            "Launcher installation failed.",
            &error.to_string(),
            true,
            None,
        );
        return;
    }

    #[cfg(target_os = "macos")]
    std::thread::sleep(std::time::Duration::from_millis(350));

    let route = pending_route.lock().expect("launch route").take();
    match route {
        Some(Route::Studio) => launch_studio(&webview),
        Some(Route::Client) => set_status(&webview, "Launcher ready.", "", true, None),
        Some(Route::Games) => open_games(&webview),
        None => (),
    }
}

fn open_games(webview: &Webview) {
    set_status(webview, "Opening VERTEXIA Games...", "", false, None);
    match open::that(GAMES_URL) {
        Ok(()) => webview.app_handle().exit(0),
        Err(error) => set_status(
            webview,
            "Could not open VERTEXIA Games.",
            &error.to_string(),
            true,
            None,
        ),
    }
}

fn launch_studio(webview: &Webview) {
    if STUDIO_LAUNCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let directory = webview.path().local_data_dir()?.join("Vertexia/studio");
        let executable = studio::prepare(&directory, |message, percent| {
            set_status(webview, message, "", false, percent);
        })?;
        set_status(webview, "Launching Studio...", "", false, None);
        Command::new(&executable)
            .current_dir(executable.parent().expect("Studio directory"))
            .spawn()?;
        Ok(())
    })();

    match result {
        Ok(()) => webview.app_handle().exit(0),
        Err(error) => {
            set_status(
                webview,
                "Could not start Studio.",
                &error.to_string(),
                true,
                None,
            );
            STUDIO_LAUNCHING.store(false, Ordering::Release);
        }
    }
}

fn install_launcher(webview: &Webview) -> Result<(), Box<dyn std::error::Error>> {
    let paths = webview.path();
    install::ensure_installed(&paths.home_dir()?, &paths.local_data_dir()?, || {
        set_status(webview, "Installing the launcher...", "", false, None);
    })?;
    Ok(())
}

fn set_status(webview: &Webview, message: &str, detail: &str, finished: bool, percent: Option<u8>) {
    let args = serde_json::json!([message, detail, finished, percent]);
    if let Err(error) = webview.eval(format!("window.setLauncherStatus(...{args})")) {
        eprintln!("could not update launcher status: {error}");
    }
}
