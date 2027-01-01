use std::{
    error::Error,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::{run_return::EventLoopExtRunReturn, windows::IconExtWindows},
    window::{Icon, Window, WindowBuilder},
};
use tokio::task::JoinHandle;
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows};

use crate::installer::{self, InstallError, Progress, VerifiedInstaller};

const ORBIT: &[u8] = include_bytes!("../../desktop/src/assets/prism/orbit.png");

enum Message {
    Ready,
    Checked,
    Retry,
    Releases,
    Close,
    Minimize,
    Drag,
    Render(Progress),
    Verified(VerifiedInstaller),
    Installed,
    Failed(InstallError),
}

#[derive(PartialEq)]
enum Phase {
    Loading,
    Testing,
    Downloading,
    Installing,
    Failed,
}

fn center(window: &Window) {
    if let Some(monitor) = window.current_monitor() {
        let start = monitor.position();
        let area = monitor.size();
        let size = window.outer_size();
        let offset =
            |span: u32, length| i32::try_from(span.saturating_sub(length) / 2).unwrap_or(0);
        window.set_outer_position(PhysicalPosition::new(
            start.x + offset(area.width, size.width),
            start.y + offset(area.height, size.height),
        ));
    }
}

fn build_view(
    window: &Window,
    context: &mut WebContext,
    proxy: EventLoopProxy<Message>,
) -> wry::Result<WebView> {
    let html = include_str!("window.html").replace("__ORBIT__", &STANDARD.encode(ORBIT));
    // WebView2 reports NavigateToString as a data URL during NavigationStarting
    // and as about:blank after it commits. Only accept this exact embedded page.
    let document = STANDARD.encode(html.as_bytes());
    WebViewBuilder::new_with_web_context(context)
        .with_background_color((3, 3, 3, 255))
        .with_html(html)
        .with_devtools(false)
        .with_hotkeys_zoom(false)
        .with_browser_accelerator_keys(false)
        .with_default_context_menus(false)
        .with_drag_drop_handler(|_| true)
        .with_navigation_handler(move |url| {
            url == "about:blank"
                || url.strip_prefix("data:text/html;charset=utf-8;base64,")
                    == Some(document.as_str())
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            let _ = proxy.send_event(match request.body().as_str() {
                "ready" => Message::Ready,
                "checked" => Message::Checked,
                "retry" => Message::Retry,
                "releases" => Message::Releases,
                "close" => Message::Close,
                "minimize" => Message::Minimize,
                "drag" => Message::Drag,
                _ => return,
            });
        })
        .build(window)
}

fn transfer(proxy: EventLoopProxy<Message>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let result = installer::download(|update| {
            let _ = proxy.send_event(Message::Render(update));
        })
        .await;
        let _ = proxy.send_event(match result {
            Ok(file) => Message::Verified(file),
            Err(error) => Message::Failed(error),
        });
    })
}

fn install(proxy: EventLoopProxy<Message>, file: VerifiedInstaller) -> JoinHandle<()> {
    tokio::spawn(async move {
        let _ = proxy.send_event(match file.install().await {
            Ok(()) => Message::Installed,
            Err(error) => Message::Failed(error),
        });
    })
}

fn render(view: &WebView, state: &Progress) {
    if let Ok(data) = serde_json::to_string(state) {
        let _ = view.evaluate_script(&format!("window.render({data})"));
    }
}

// A local sample exercises the real embedded page and Rust-to-JS bridge.
fn check_page(view: &WebView) {
    render(
        view,
        &Progress::Download {
            version: format!("v{}", env!("CARGO_PKG_VERSION")),
            done: 3,
            total: 4,
        },
    );
    let _ = view.evaluate_script("window.selfCheck()");
}

// Keep the embedded view offline. The page can request this one fixed
// destination after a failed transfer, never pass a URL or command.
fn open_releases(view: &WebView) {
    let url = installer::releases_url();
    let opened = std::env::var_os("SystemRoot").is_some_and(|root| {
        std::process::Command::new(std::path::PathBuf::from(root).join("explorer.exe"))
            .arg(&url)
            .spawn()
            .map(drop)
            .is_ok()
    });
    if !opened {
        render(
            view,
            &Progress::Error {
                message: format!("Откройте в браузере {url}"),
            },
        );
    }
}

pub fn run(check: bool) -> Result<(), Box<dyn Error>> {
    let mut events = EventLoopBuilder::<Message>::with_user_event().build();
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Chelauncher")
        .with_window_icon(Icon::from_resource(32512, None).ok())
        .with_visible(false)
        .with_inner_size(LogicalSize::new(520.0, 360.0))
        .with_resizable(false)
        .with_decorations(false)
        .build(&events)?;
    center(&window);
    let profile = tempfile::tempdir()?;
    let mut context = WebContext::new(Some(profile.path().join("view")));
    let view = build_view(&window, &mut context, proxy.clone())?;
    let deadline = Instant::now() + Duration::from_secs(25);
    let mut phase = Phase::Loading;
    let mut worker = None;
    let mut startup_error = true;
    events.run_return(|event, _, flow| {
        *flow = if startup_error {
            if Instant::now() >= deadline {
                *flow = ControlFlow::Exit;
                return;
            }
            ControlFlow::WaitUntil(deadline)
        } else {
            ControlFlow::Wait
        };
        let message = match event {
            Event::UserEvent(message) => message,
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => Message::Close,
            _ => return,
        };
        match message {
            Message::Ready if phase == Phase::Loading && check => {
                phase = Phase::Testing;
                check_page(&view);
            }
            Message::Checked if phase == Phase::Testing => {
                startup_error = false;
                *flow = ControlFlow::Exit;
            }
            Message::Ready | Message::Retry
                if !check
                    && matches!(
                        (&message, &phase),
                        (Message::Ready, Phase::Loading) | (Message::Retry, Phase::Failed)
                    ) =>
            {
                phase = Phase::Downloading;
                startup_error = false;
                render(&view, &Progress::Checking);
                window.set_visible(true);
                worker = Some(transfer(proxy.clone()));
            }
            Message::Render(state) if phase == Phase::Downloading => render(&view, &state),
            // The UI thread owns the transition. A cancelled download cannot
            // start setup in the background, even if the last chunk arrived.
            Message::Verified(file) if phase == Phase::Downloading => {
                phase = Phase::Installing;
                render(&view, &Progress::Installing);
                window.set_visible(false);
                worker = Some(install(proxy.clone(), file));
            }
            Message::Installed => *flow = ControlFlow::Exit,
            Message::Releases if phase == Phase::Failed => open_releases(&view),
            Message::Failed(error) => {
                phase = Phase::Failed;
                render(
                    &view,
                    &Progress::Error {
                        message: error.to_string(),
                    },
                );
                window.set_visible(true);
                window.set_minimized(false);
            }
            Message::Close if phase != Phase::Installing => {
                startup_error = check;
                *flow = ControlFlow::Exit;
            }
            Message::Minimize => window.set_minimized(true),
            Message::Drag => {
                let _ = window.drag_window();
            }
            _ => {}
        }
    });
    if let Some(task) = worker {
        task.abort();
    }
    if startup_error {
        return Err("Не удалось открыть интерфейс загрузчика".into());
    }
    Ok(())
}

pub async fn native_fallback() -> Result<(), String> {
    let mut detail = "Чтобы установить Chelauncher, нужно загрузить и проверить установщик с GitHub. Продолжить?".to_owned();
    loop {
        if MessageDialog::new()
            .set_level(MessageLevel::Info)
            .set_title("Chelauncher")
            .set_description(&detail)
            .set_buttons(MessageButtons::OkCancel)
            .show()
            != MessageDialogResult::Ok
        {
            return Ok(());
        }
        let result = match installer::download(|_| {}).await {
            Ok(setup) => setup.install().await,
            Err(error) => Err(error),
        };
        match result {
            Ok(()) => return Ok(()),
            Err(error) => {
                detail = format!(
                    "{error}\n\nУстановщик доступен на {}.\n\nПовторить попытку?",
                    installer::releases_url()
                );
            }
        }
    }
}
