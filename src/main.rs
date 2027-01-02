#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod archive;
mod files;
mod game_build;
mod install;
mod release;
mod studio;
mod update;

use std::{
    env,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use tauri::{Manager, Url, Webview, webview::PageLoadEvent};

use game_build::Application;

const GAMES_URL: &str = "https://vertexia.xyz/games";
static APPLICATION_LAUNCHING: AtomicBool = AtomicBool::new(false);

enum Route {
    Games,
    Client(Url),
    Studio(Url),
}

impl Route {
    fn from_url(url: &Url) -> Option<Self> {
        match url.scheme() {
            "vertexia-client" => Some(Self::Client(url.clone())),
            "vertexia-studio" => Some(Self::Studio(url.clone())),
            _ => None,
        }
    }

    fn url(&self) -> Option<&Url> {
        match self {
            Self::Studio(url) | Self::Client(url) => Some(url),
            Self::Games => None,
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
                    } else if let Some(window) = _app.get_webview_window("main") {
                        let webview = window.as_ref().clone();
                        tauri::async_runtime::spawn_blocking(move || dispatch(&webview, route));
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

    let update = (|| -> release::Result<_> {
        let paths = webview.path();
        update::prepare(
            &paths.home_dir()?,
            &paths.local_data_dir()?,
            |message, percent| {
                set_status(&webview, message, "", false, percent);
            },
        )
    })();

    #[cfg(target_os = "macos")]
    std::thread::sleep(std::time::Duration::from_millis(350));

    match update {
        Ok(Some(executable)) => {
            set_status(&webview, "Restarting the launcher...", "", false, None);
            let mut command = Command::new(executable);
            let pending = pending_route.lock().expect("launch route");
            if let Some(url) = pending.as_ref().and_then(Route::url) {
                command.arg(url.as_str());
            }
            let restarted = command.spawn();
            drop(pending);
            match restarted {
                Ok(_) => {
                    webview.app_handle().exit(0);
                    return;
                }
                Err(error) => eprintln!("could not restart the launcher: {error}"),
            }
        }
        Ok(None) => {}
        Err(error) => eprintln!("could not update the launcher: {error}"),
    }
    let route = pending_route.lock().expect("launch route").take();
    if let Some(route) = route {
        dispatch(&webview, route);
    }
}

fn dispatch(webview: &Webview, route: Route) {
    match route {
        Route::Client(url) => launch_application(webview, Application::Client, &url),
        Route::Studio(url) => launch_application(webview, Application::Studio, &url),
        Route::Games => open_games(webview),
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

fn launch_application(webview: &Webview, application: Application, url: &Url) {
    if APPLICATION_LAUNCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let name = application.name();
    let result = (|| -> release::Result<()> {
        let directory = webview.path().local_data_dir()?.join("Vertexia/studio");
        let executable = game_build::prepare(&directory, application, |message, percent| {
            set_status(webview, message, "", false, percent);
        })?;
        set_status(webview, &format!("Launching {name}..."), "", false, None);
        let mut command = Command::new(&executable);
        command.current_dir(executable.parent().expect("game executable directory"));
        match application {
            Application::Client => {
                command.arg(url.as_str());
            }
            Application::Studio => {
                if let Some(argument) = studio::edit_argument(url, &executable) {
                    command.arg(argument);
                }
            }
        }
        command.spawn()?;
        Ok(())
    })();

    match result {
        Ok(()) => webview.app_handle().exit(0),
        Err(error) => {
            set_status(
                webview,
                &format!("Could not start {name}."),
                &error.to_string(),
                true,
                None,
            );
            APPLICATION_LAUNCHING.store(false, Ordering::Release);
        }
    }
}

fn install_launcher(webview: &Webview) -> Result<(), Box<dyn std::error::Error>> {
    let paths = webview.path();
    let home = paths.home_dir()?;
    let local_data = paths.local_data_dir()?;
    install::ensure_installed(&home, &local_data, || {
        set_status(webview, "Installing the launcher...", "", false, None);
    })?;
    #[cfg(windows)]
    install::repair_protocol_registration(&home, &local_data)?;
    Ok(())
}

fn set_status(webview: &Webview, message: &str, detail: &str, finished: bool, percent: Option<u8>) {
    let args = serde_json::json!([message, detail, finished, percent]);
    if let Err(error) = webview.eval(format!("window.setLauncherStatus(...{args})")) {
        eprintln!("could not update launcher status: {error}");
    }
}
