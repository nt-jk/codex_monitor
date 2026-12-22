//! 전용 창은 로컬 HTTP 서버의 클라이언트다. 데몬 조회나 UI 자산을 복제하지 않는다.
use super::{Access, Assets, run_local};
use crate::i18n::Language;
use anyhow::{Context, Result, ensure};
use std::{path::PathBuf, sync::mpsc, thread};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::{Theme, Window, WindowBuilder},
};
use tokio::sync::oneshot;
use wry::{NewWindowResponse, PermissionResponse, WebView, WebViewBuilder};

enum Action {
    Exit,
    #[cfg(target_os = "macos")]
    Reload,
}

/// 메인 스레드에서 한 번 호출한다. 서버 준비에 실패하면 창을 열지 않고 오류를 반환한다.
/// Ctrl+C와 창 닫기 모두 이 프로세스의 서버만 종료하며, 웹 링크는 출력하지 않는다.
pub fn run(socket: PathBuf, lang: Language, ui: Option<PathBuf>) -> Result<()> {
    let assets = Assets::new(ui.as_deref())?;
    let mut events = EventLoopBuilder::<Action>::with_user_event().build();
    #[cfg(target_os = "macos")]
    {
        // 사용자가 전환한 다른 앱을 무시하고 강제로 활성화하지 않는다.
        use tao::platform::macos::EventLoopExtMacOS;
        events.set_activate_ignoring_other_apps(false);
    }
    let proxy = events.create_proxy();
    let (ready, receive) = mpsc::channel();
    let (stop, stopped) = oneshot::channel();
    let server = thread::Builder::new()
        .name("monitor-web".into())
        .spawn(move || {
            let result = run_local(
                socket,
                lang,
                assets,
                move |access| {
                    let _ = ready.send(access);
                },
                async {
                    let _ = stopped.await;
                },
            );
            let _ = proxy.send_event(Action::Exit);
            result
        })?;

    let result = receive
        .recv()
        .context("Local server did not start")
        .and_then(|access| show(&mut events, access, lang));
    let _ = stop.send(());
    server
        .join()
        .map_err(|_| anyhow::anyhow!("Local server thread failed"))??;
    result
}

// 키는 최상위의 정확한 시작 문서에만 제공한다. 페이지를 다시 열 때마다 초기화하고
// app.js가 읽은 직후 제거한다. 브라우저 모드의 URL fragment는 그대로 둔다.
fn initialization(access: &Access) -> String {
    format!(
        "if (window === window.top && location.href === '{}/') {{ window.__codexMonitorKey = '{}'; }}",
        access.origin, access.key
    )
}

fn webview(window: &Window, access: Access) -> Result<WebView> {
    let root = format!("{}/", access.origin);
    let builder = WebViewBuilder::new()
        .with_incognito(true)
        .with_focused(!cfg!(target_os = "macos"))
        .with_devtools(false)
        .with_background_color((15, 17, 21, 255))
        .with_initialization_script(initialization(&access))
        .with_url(root.clone())
        .with_navigation_handler(move |url| url == root)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| PermissionResponse::Deny)
        .with_drag_drop_handler(|_| true);

    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let container = window.default_vbox().context("Missing GTK container")?;
        Ok(builder.build_gtk(container)?)
    }
    #[cfg(not(target_os = "linux"))]
    Ok(builder.build(window)?)
}

fn show(events: &mut EventLoop<Action>, access: Access, lang: Language) -> Result<()> {
    let window = WindowBuilder::new()
        .with_title("Codex Monitor")
        .with_theme(Some(Theme::Dark))
        .with_inner_size(LogicalSize::new(1160, 780))
        .with_min_inner_size(LogicalSize::new(320, 360))
        .with_visible(false)
        .build(events)?;
    #[cfg(target_os = "macos")]
    let _menu = menu(events, lang)?;
    #[cfg(not(target_os = "macos"))]
    let _ = lang;
    let view = webview(&window, access)?;
    window.set_visible(true);
    // macOS에서 WebView를 이 창의 키 입력 대상으로만 지정한다.
    view.focus()?;
    let code = events.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested | WindowEvent::Destroyed,
                ..
            }
            | Event::UserEvent(Action::Exit) => *flow = ControlFlow::Exit,
            #[cfg(target_os = "macos")]
            Event::UserEvent(Action::Reload) => {
                let _ = view.reload();
            }
            _ => {}
        }
    });
    ensure!(code == 0, "Window event loop stopped ({code})");
    Ok(())
}

#[cfg(target_os = "macos")]
fn menu(events: &EventLoop<Action>, lang: Language) -> Result<muda::Menu> {
    use muda::{
        Menu, MenuEvent, MenuItem, PredefinedMenuItem as Item, Submenu,
        accelerator::{Accelerator, Code, Modifiers},
    };
    let t = |ko: &'static str, en: &'static str| if lang == Language::Kor { ko } else { en };
    let command = |key| Some(Accelerator::new(Modifiers::META, key));
    let menu = Menu::with_items(&[
        &Submenu::with_items(
            "Codex Monitor",
            true,
            &[
                &Item::hide(Some(t("Codex Monitor 가리기", "Hide Codex Monitor"))),
                &Item::separator(),
                &MenuItem::with_id(
                    "quit",
                    t("Codex Monitor 종료", "Quit Codex Monitor"),
                    true,
                    command(Code::KeyQ),
                ),
            ],
        )?,
        &Submenu::with_items(
            t("편집", "Edit"),
            true,
            &[
                &Item::copy(Some(t("복사", "Copy"))),
                &Item::select_all(Some(t("전체 선택", "Select All"))),
            ],
        )?,
        &Submenu::with_items(
            t("창", "Window"),
            true,
            &[
                &Item::minimize(Some(t("최소화", "Minimize"))),
                &MenuItem::with_id(
                    "reload",
                    t("화면 다시 불러오기", "Reload Window"),
                    true,
                    command(Code::KeyR),
                ),
                &Item::close_window(Some(t("창 닫기", "Close Window"))),
            ],
        )?,
    ])?;
    let proxy = events.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event| {
        let action = match event.id().as_ref() {
            "quit" => Action::Exit,
            "reload" => Action::Reload,
            _ => return,
        };
        let _ = proxy.send_event(action);
    })));
    menu.init_for_nsapp();
    Ok(menu)
}
