#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

mod runtime;
#[cfg(windows)]
mod webview2;

use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use runtime::{Event, Mode, RunResult, SessionManager};
use serde::{Deserialize, Serialize};
use serial_tool_core::{
    DataBits, FlowControl, Parity, PortType, Sequence, SerialSettings, StopBits, TcpSettings,
    list_ports,
};
use tauri::{Manager, State, ipc::Channel};

#[derive(Deserialize)]
struct SettingsDto {
    port: String,
    baud_rate: u32,
    data_bits: u8,
    parity: String,
    stop_bits: u8,
    flow_control: String,
    timeout_ms: u64,
}

impl TryFrom<SettingsDto> for SerialSettings {
    type Error = String;

    fn try_from(value: SettingsDto) -> Result<Self, Self::Error> {
        let settings = Self {
            port: value.port,
            baud_rate: value.baud_rate,
            data_bits: match value.data_bits {
                5 => DataBits::Five,
                6 => DataBits::Six,
                7 => DataBits::Seven,
                8 => DataBits::Eight,
                _ => return Err("Data bits must be 5, 6, 7, or 8".into()),
            },
            parity: match value.parity.as_str() {
                "none" => Parity::None,
                "odd" => Parity::Odd,
                "even" => Parity::Even,
                _ => return Err("Invalid parity".into()),
            },
            stop_bits: match value.stop_bits {
                1 => StopBits::One,
                2 => StopBits::Two,
                _ => return Err("Stop bits must be 1 or 2".into()),
            },
            flow_control: match value.flow_control.as_str() {
                "none" => FlowControl::None,
                "software" => FlowControl::Software,
                "hardware" => FlowControl::Hardware,
                _ => return Err("Invalid flow control".into()),
            },
            timeout: Duration::from_millis(value.timeout_ms),
        };
        settings.validate().map_err(|error| error.to_string())?;
        Ok(settings)
    }
}

#[derive(Deserialize)]
struct TcpSettingsDto {
    host: String,
    port: u16,
    connect_timeout_ms: u64,
    io_timeout_ms: u64,
}

impl From<TcpSettingsDto> for TcpSettings {
    fn from(value: TcpSettingsDto) -> Self {
        Self {
            host: value.host,
            port: value.port,
            connect_timeout: Duration::from_millis(value.connect_timeout_ms),
            io_timeout: Duration::from_millis(value.io_timeout_ms),
        }
    }
}

#[derive(Serialize)]
struct PortDto {
    port_name: String,
    kind: &'static str,
    vid: Option<u16>,
    pid: Option<u16>,
    serial_number: Option<String>,
    manufacturer: Option<String>,
    product: Option<String>,
}

#[tauri::command]
fn list_serial_ports() -> Result<Vec<PortDto>, String> {
    list_ports()
        .map_err(|error| error.to_string())
        .map(|ports| {
            ports
                .into_iter()
                .map(|port| match port.port_type {
                    PortType::Usb(usb) => PortDto {
                        port_name: port.port_name,
                        kind: "usb",
                        vid: Some(usb.vid),
                        pid: Some(usb.pid),
                        serial_number: usb.serial_number,
                        manufacturer: usb.manufacturer,
                        product: usb.product,
                    },
                    other => PortDto {
                        port_name: port.port_name,
                        kind: match other {
                            PortType::Pci => "pci",
                            PortType::Bluetooth => "bluetooth",
                            _ => "unknown",
                        },
                        vid: None,
                        pid: None,
                        serial_number: None,
                        manufacturer: None,
                        product: None,
                    },
                })
                .collect()
        })
}

#[tauri::command]
async fn connect_serial(
    manager: State<'_, Arc<SessionManager>>,
    mode: String,
    settings: SettingsDto,
    events: Channel<Event>,
) -> Result<(), String> {
    let mode = match mode.as_str() {
        "live" => Mode::Live,
        "simulation" => Mode::Simulation,
        _ => return Err("Invalid connection mode".into()),
    };
    let mut settings = settings;
    if mode == Mode::Simulation {
        settings.port = "simulation".into();
    }
    let manager = Arc::clone(&manager);
    let settings = settings.try_into()?;
    tauri::async_runtime::spawn_blocking(move || {
        manager.connect(mode, settings, move |event| {
            let _ = events.send(event);
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn connect_tcp(
    manager: State<'_, Arc<SessionManager>>,
    mode: String,
    settings: TcpSettingsDto,
    events: Channel<Event>,
) -> Result<(), String> {
    let mode = match mode.as_str() {
        "live" => Mode::Live,
        "simulation" => Mode::Simulation,
        _ => return Err("Invalid connection mode".into()),
    };
    let settings: TcpSettings = settings.into();
    if mode == Mode::Live {
        settings.validate().map_err(|error| error.to_string())?;
    }
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || {
        manager.connect_tcp(mode, settings, move |event| {
            let _ = events.send(event);
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn disconnect_serial(manager: State<'_, Arc<SessionManager>>) -> Result<(), String> {
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || manager.disconnect())
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn send_serial(
    manager: State<'_, Arc<SessionManager>>,
    input: String,
    format: String,
) -> Result<(), String> {
    let bytes = send_bytes(input, &format)?;
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || manager.send(bytes))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn start_periodic_serial(
    manager: State<'_, Arc<SessionManager>>,
    input: String,
    format: String,
    interval_ms: u64,
) -> Result<(), String> {
    let bytes = send_bytes(input, &format)?;
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || {
        manager.start_periodic(bytes, Duration::from_millis(interval_ms))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn start_periodic_serial_file(
    manager: State<'_, Arc<SessionManager>>,
    path: String,
    interval_ms: u64,
) -> Result<(), String> {
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || {
        manager.start_periodic(
            periodic_file_payload(&path)?,
            Duration::from_millis(interval_ms),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn stop_periodic_serial(manager: State<'_, Arc<SessionManager>>) -> Result<(), String> {
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || manager.stop_periodic())
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn send_serial_file(
    manager: State<'_, Arc<SessionManager>>,
    path: String,
) -> Result<(), String> {
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
        if bytes.is_empty() {
            return Err("Send File (Raw): file must not be empty".into());
        }
        manager.send(bytes)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn save_text_file(path: String, content: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::write(path, content).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn save_binary_file(path: String, bytes: Vec<u8>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        std::fs::write(path, bytes).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

// Reads the whole file once; the returned bytes are the Auto TX snapshot.
fn periodic_file_payload(path: &str) -> Result<Vec<u8>, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if bytes.is_empty() {
        return Err("Auto TX (File Raw): file must not be empty".into());
    }
    Ok(bytes)
}

fn send_bytes(input: String, format: &str) -> Result<Vec<u8>, String> {
    let bytes = match format {
        "text" => input.into_bytes(),
        "hex" => parse_hex(&input)?,
        _ => return Err("Invalid input format".into()),
    };
    if bytes.is_empty() {
        return Err("Send data must not be empty".into());
    }
    Ok(bytes)
}

fn parse_hex(input: &str) -> Result<Vec<u8>, String> {
    let digits: Vec<_> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if digits.is_empty() || !digits.len().is_multiple_of(2) {
        return Err("Hex input must contain a nonempty, even number of digits".into());
    }
    digits
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            match (
                (pair[0] as char).to_digit(16),
                (pair[1] as char).to_digit(16),
            ) {
                (Some(high), Some(low)) => Ok(((high << 4) | low) as u8),
                _ => Err("Hex input contains invalid characters".into()),
            }
        })
        .collect()
}

#[tauri::command]
fn load_sequence(path: String) -> Result<String, String> {
    Sequence::load(Path::new(&path))
        .and_then(|sequence| sequence.to_json_pretty())
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn save_sequence(path: String, json: String) -> Result<(), String> {
    Sequence::from_json_str(&json)
        .and_then(|sequence| sequence.save(Path::new(&path)))
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn validate_sequence(json: String) -> Result<(), String> {
    Sequence::from_json_str(&json)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn run_sequence(
    manager: State<'_, Arc<SessionManager>>,
    json: String,
) -> Result<RunResult, String> {
    let sequence = Sequence::from_json_str(&json).map_err(|error| error.to_string())?;
    let manager = Arc::clone(&manager);
    tauri::async_runtime::spawn_blocking(move || manager.run(sequence))
        .await
        .map_err(|error| error.to_string())?
}

fn help_url(locale: &str, theme: &str) -> Result<tauri::WebviewUrl, String> {
    let page = match locale {
        "en" => "desktop.html",
        "zh-TW" => "desktop.zh-TW.html",
        _ => return Err("Help language must be en or zh-TW".into()),
    };
    match theme {
        "system" | "light" | "dark" => Ok(tauri::WebviewUrl::App(
            format!("help/{page}?theme={theme}").into(),
        )),
        _ => Err("Help theme must be system, light, or dark".into()),
    }
}

fn help_navigation_target(
    main_url: &tauri::Url,
    current_url: &tauri::Url,
    url: &tauri::WebviewUrl,
) -> Result<Option<tauri::Url>, String> {
    let tauri::WebviewUrl::App(path) = url else {
        return Err("Help requires an application asset".to_owned());
    };
    let target = main_url
        .join(&format!("/{}", path.to_string_lossy()))
        .map_err(|error| error.to_string())?;
    // Do not reload the current page merely to focus Help: retain its chapter.
    Ok((current_url.origin() != target.origin()
        || current_url.path() != target.path()
        || current_url.query() != target.query())
    .then_some(target))
}

#[tauri::command]
async fn open_help(app: tauri::AppHandle, locale: String, theme: String) -> Result<(), String> {
    let title = if locale == "zh-TW" {
        "Serial Tool 使用說明"
    } else {
        "Serial Tool Help"
    };
    let url = help_url(&locale, &theme)?;
    tauri::async_runtime::spawn_blocking(move || {
        static HELP_WINDOW: Mutex<()> = Mutex::new(());
        let _guard = HELP_WINDOW.lock().map_err(|error| error.to_string())?;
        if let Some(window) = app.get_webview_window("help") {
            let main_url = app
                .get_webview_window("main")
                .ok_or("Main window is unavailable")?
                .url()
                .map_err(|error| error.to_string())?;
            let current_url = window.url().map_err(|error| error.to_string())?;
            if let Some(target) = help_navigation_target(&main_url, &current_url, &url)? {
                window.navigate(target).map_err(|error| error.to_string())?;
            }
            window.set_title(title).map_err(|error| error.to_string())?;
            window.show().map_err(|error| error.to_string())?;
            window.set_focus().map_err(|error| error.to_string())?;
        } else {
            tauri::WebviewWindowBuilder::new(&app, "help", url)
                .title(title)
                .inner_size(1200.0, 800.0)
                .resizable(true)
                .build()
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn main() {
    #[cfg(windows)]
    if !webview2::preflight() {
        return;
    }

    if let Err(error) = tauri::Builder::default()
        .on_window_event(|window, event| {
            // Only the main window owns the session. Closing Help alone must
            // not disturb a running connection or Auto TX.
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                // Keep the window (and process) alive until the session
                // owner has stopped, so Help cannot keep Auto TX running.
                api.prevent_close();
                let manager = Arc::clone(&*window.state::<Arc<SessionManager>>());
                if !manager.begin_close() {
                    return;
                }
                let app = window.app_handle().clone();
                std::thread::spawn(move || {
                    if let Err(error) = manager.disconnect_for_close() {
                        eprintln!("Serial Tool close cleanup failed: {error}");
                    }
                    if let Some(help) = app.get_webview_window("help") {
                        let _ = help.close();
                    }
                    app.exit(0);
                });
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .manage(Arc::new(SessionManager::default()))
        .invoke_handler(tauri::generate_handler![
            open_help,
            list_serial_ports,
            connect_serial,
            connect_tcp,
            disconnect_serial,
            send_serial,
            start_periodic_serial,
            start_periodic_serial_file,
            stop_periodic_serial,
            send_serial_file,
            save_text_file,
            save_binary_file,
            load_sequence,
            save_sequence,
            validate_sequence,
            run_sequence
        ])
        .run(tauri::generate_context!())
    {
        #[cfg(windows)]
        webview2::show_startup_error(&error.to_string());
        #[cfg(not(windows))]
        panic!("failed to run Serial Tool desktop: {error}");
    }
}

#[cfg(test)]
mod help_tests {
    use super::{help_navigation_target, help_url};

    #[test]
    fn help_url_accepts_only_bundled_pages_and_supported_themes() {
        for (locale, page) in [("en", "desktop.html"), ("zh-TW", "desktop.zh-TW.html")] {
            for theme in ["system", "light", "dark"] {
                assert_eq!(
                    help_url(locale, theme).unwrap(),
                    tauri::WebviewUrl::App(format!("help/{page}?theme={theme}").into())
                );
            }
        }
        for locale in ["", "zh-CN", "../index.html", "en?x=1"] {
            assert!(help_url(locale, "light").is_err());
        }
        for theme in ["", "auto", "Dark", "light&url=https://example.com"] {
            assert!(help_url("en", theme).is_err());
        }
    }

    #[test]
    fn help_existing_window_updates_only_when_language_or_theme_changes() {
        let main = tauri::Url::parse("http://tauri.localhost/index.html").unwrap();
        let current =
            tauri::Url::parse("http://tauri.localhost/help/desktop.html?theme=dark#chapter")
                .unwrap();
        assert!(
            help_navigation_target(&main, &current, &help_url("en", "dark").unwrap())
                .unwrap()
                .is_none()
        );
        for (locale, theme, expected) in [
            ("zh-TW", "dark", "desktop.zh-TW.html?theme=dark"),
            ("en", "light", "desktop.html?theme=light"),
            ("en", "system", "desktop.html?theme=system"),
        ] {
            assert_eq!(
                help_navigation_target(&main, &current, &help_url(locale, theme).unwrap())
                    .unwrap()
                    .unwrap()
                    .as_str(),
                format!("http://tauri.localhost/help/{expected}")
            );
        }
        let external =
            tauri::Url::parse("https://example.com/help/desktop.html?theme=dark").unwrap();
        assert_eq!(
            help_navigation_target(&main, &external, &help_url("en", "dark").unwrap())
                .unwrap()
                .unwrap()
                .origin(),
            main.origin()
        );
    }
}
