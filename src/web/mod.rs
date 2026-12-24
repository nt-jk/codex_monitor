//! web과 app은 실행별 루프백 리스너와 모니터 하나를 사용합니다.
mod assets;
mod conversation;
mod detail;
mod snapshot;
#[cfg(test)]
mod tests;

use crate::{
    backend::{Monitor, Scope},
    i18n::Language,
    model::Range,
};
use anyhow::{Context, Result};
use assets::Assets;
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Request, State, rejection::JsonRejection},
    http::{HeaderMap, Method, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{
        IntoResponse, Response, Sse,
        sse::{Event, KeepAlive},
    },
    routing::{get, post, put},
};
use chrono::Utc;
use futures_util::stream;
use serde::Deserialize;
use serde_json::json;
use snapshot::Snapshot;
use std::{convert::Infallible, net::Ipv4Addr, path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    sync::{Semaphore, mpsc, oneshot, watch},
};

struct App {
    host: String,
    origin: String,
    authorization: String,
    assets: Assets,
    socket: PathBuf,
    history_slots: Arc<Semaphore>,
    latest: watch::Receiver<Arc<Snapshot>>,
    controls: mpsc::Sender<Control>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SelectionChange {
    thread_ids: Vec<String>,
    source: Option<crate::backend::Source>,
    range: Range,
    scope: Scope,
    selection_version: u64,
}

enum Control {
    Detail(String, oneshot::Sender<Option<serde_json::Value>>),
    Select(
        SelectionChange,
        oneshot::Sender<Result<Arc<Snapshot>, StatusCode>>,
    ),
    Refresh,
}

pub fn run(socket: PathBuf, lang: Language, ui: Option<PathBuf>) -> Result<()> {
    let assets = Assets::new(ui.as_deref())?;
    run_local(
        socket,
        lang,
        assets,
        |access| {
            eprintln!(
                "{}",
                if lang == Language::Kor {
                    "브라우저에서 아래 주소를 여세요. 접근 키가 포함되어 있으니 공유하지 마세요. 종료는 Ctrl+C"
                } else {
                    "Open this private link in your browser. Do not share the access key. Press Ctrl+C to stop."
                }
            );
            println!("{}/#{}", access.origin, access.key);
        },
        std::future::pending(),
    )
}

// Debug를 구현하지 않는다. app은 준비된 주소와 키를 프로세스 내부에서만 전달한다.
struct Access {
    origin: String,
    key: String,
}

#[cfg(feature = "desktop")]
pub mod desktop;

fn run_local(
    socket: PathBuf,
    lang: Language,
    assets: Assets,
    ready: impl FnOnce(Access),
    stop: impl Future<Output = ()>,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(serve(socket, lang, assets, ready, stop));
    // 열려 있는 SSE 또는 응답이 느린 데몬이 Ctrl+C 종료를 막지 않게 합니다.
    runtime.shutdown_timeout(Duration::from_millis(500));
    result
}

async fn serve(
    socket: PathBuf,
    lang: Language,
    assets: Assets,
    ready: impl FnOnce(Access),
    stop: impl Future<Output = ()>,
) -> Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .context("Cannot bind loopback")?;
    let host = listener.local_addr()?.to_string();
    let origin = format!("http://{host}");
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| anyhow::anyhow!("Cannot generate web access key"))?;
    let key = format!("{:032x}", u128::from_be_bytes(random));

    let monitor = Monitor::new(socket.clone());
    let now = Utc::now();
    let initial = Snapshot::new(&monitor, monitor.targets(now), now, lang);
    let (publish, latest) = watch::channel(Arc::new(initial));
    let (controls, commands) = mpsc::channel(16);
    let app = Arc::new(App {
        host,
        origin: origin.clone(),
        authorization: format!("Bearer {key}"),
        assets,
        socket,
        history_slots: Arc::new(Semaphore::new(4)),
        latest,
        controls,
    });
    let router = Router::new()
        .route("/api/snapshot", get(snapshot))
        .route("/api/events", get(events))
        .route("/api/selection", put(selection))
        .route("/api/refresh", post(refresh))
        .route("/api/history", get(conversation::history))
        .route("/api/detail", get(detail::detail))
        .fallback(get(asset))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app);
    ready(Access { origin, key });
    tokio::select! {
        _ = stop => Ok(()),
        result = axum::serve(listener, router) => result.context("Web server stopped"),
        result = drive(monitor, lang, publish, commands) => result,
        result = shutdown_signal() => result.context("Cannot listen for console shutdown"),
    }
}

async fn shutdown_signal() -> std::io::Result<()> {
    #[cfg(not(windows))]
    return tokio::signal::ctrl_c().await;
    // Windows에서는 특정 콘솔 프로세스 그룹에만 Ctrl+Break를 보낼 수 있다.
    #[cfg(windows)]
    {
        let mut ctrl_break = tokio::signal::windows::ctrl_break()?;
        tokio::select! {
            _ = ctrl_break.recv() => Ok(()),
            result = tokio::signal::ctrl_c() => result,
        }
    }
}

/// 단일 소유자만 tick과 선택 변경을 실행합니다. watch는 구독자 속도와 무관하게 최신 한 건만 보관합니다.
async fn drive(
    mut monitor: Monitor,
    lang: Language,
    publish: watch::Sender<Arc<Snapshot>>,
    mut commands: mpsc::Receiver<Control>,
) -> Result<()> {
    let mut interval = tokio::time::interval(Duration::from_millis(200));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut version = 0;
    loop {
        let mut reply = None;
        let mut detail = None;
        tokio::select! {
            _ = interval.tick() => {},
            command = commands.recv() => match command {
                None => return Ok(()),
                Some(Control::Refresh) => monitor.refresh(),
                Some(Control::Detail(id, sender)) => detail = Some((id, sender)),
                Some(Control::Select(change, sender)) => {
                    if change.selection_version != version {
                        let _ = sender.send(Err(StatusCode::CONFLICT));
                        continue;
                    }
                    let source = change.source.unwrap_or(monitor.state().source);
                    if (monitor.scope() == Scope::Selected && source != monitor.state().source)
                        || !monitor.replace_selection(change.thread_ids, change.range, change.scope)
                    {
                        let _ = sender.send(Err(StatusCode::UNPROCESSABLE_ENTITY));
                        continue;
                    }
                    monitor.set_source(source);
                    version += 1;
                    reply = Some(sender);
                }
            }
        }
        let now = Utc::now();
        let targets = monitor.tick_summary(now)?;
        let requested = detail.as_ref().map(|(id, _)| id);
        let allowed = monitor.poll_detail(&targets, requested, now);
        if let Some((id, sender)) = detail {
            let result = allowed
                .then(|| detail::render(monitor.activity(), &id, monitor.state().threads.get(&id)));
            let _ = sender.send(result);
        }
        let mut next = Snapshot::new(&monitor, targets, now, lang);
        next.selection_version = version;
        let current = publish.borrow().clone();
        next.revision = current.revision;
        if next != *current {
            next.revision += 1;
            publish.send_replace(Arc::new(next));
        }
        if let Some(sender) = reply {
            let _ = sender.send(Ok(publish.borrow().clone()));
        }
    }
}

fn single_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(first)
}

fn allowed(app: &App, request: &Request) -> bool {
    let headers = request.headers();
    if single_header(headers, "host") != Some(&app.host) || request.uri().authority().is_some() {
        return false;
    }
    // 동일 출처 GET은 Origin을 생략할 수 있습니다. 선택·갱신 요청에서는 필수입니다.
    let require_origin = !matches!(*request.method(), Method::GET | Method::HEAD);
    if (require_origin || headers.contains_key("origin"))
        && single_header(headers, "origin") != Some(&app.origin)
    {
        return false;
    }
    if headers.contains_key("sec-fetch-site")
        && !matches!(
            single_header(headers, "sec-fetch-site"),
            Some("same-origin" | "none")
        )
    {
        return false;
    }
    !request.uri().path().starts_with("/api/")
        || single_header(headers, "authorization") == Some(&app.authorization)
}

async fn guard(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let mut response = if !allowed(&app, &request) {
        StatusCode::FORBIDDEN.into_response()
    } else if request.uri().query().is_some()
        && !matches!(request.uri().path(), "/api/history" | "/api/detail")
    {
        StatusCode::BAD_REQUEST.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    headers.insert(header::REFERRER_POLICY, "same-origin".parse().unwrap());
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(
        "cross-origin-resource-policy",
        "same-origin".parse().unwrap(),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; font-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'".parse().unwrap());
    response
}

async fn asset(State(app): State<Arc<App>>, uri: Uri) -> Response {
    let name = match uri.path() {
        "/" => "index.html",
        path => path.strip_prefix('/').unwrap_or(""),
    };
    let Some(mime) = assets::mime(name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let name = name.to_owned();
    match tokio::task::spawn_blocking(move || app.assets.read(&name)).await {
        Ok(Ok(data)) => ([(header::CONTENT_TYPE, mime)], data).into_response(),
        _ => (StatusCode::NOT_FOUND, "UI asset unavailable").into_response(),
    }
}

async fn snapshot(State(app): State<Arc<App>>) -> Response {
    Json(app.latest.borrow().as_ref()).into_response()
}

async fn events(State(app): State<Arc<App>>) -> Response {
    let mut latest = app.latest.clone();
    latest.mark_changed();
    let updates = stream::unfold(latest, |mut rx| async move {
        rx.changed().await.ok()?;
        let snapshot = rx.borrow_and_update().clone();
        let event = Event::default()
            .id(snapshot.revision.to_string())
            .json_data(snapshot.as_ref())
            .expect("snapshot is serializable");
        Some((Ok::<_, Infallible>(event), rx))
    });
    Sse::new(updates)
        .keep_alive(KeepAlive::default())
        .into_response()
}

async fn selection(
    State(app): State<Arc<App>>,
    body: Result<Json<SelectionChange>, JsonRejection>,
) -> Result<Response, StatusCode> {
    let Json(change) = body.map_err(|e| e.status())?;
    let (sender, result) = oneshot::channel();
    app.controls
        .try_send(Control::Select(change, sender))
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    let updated = result
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)??;
    Ok(Json(updated.as_ref()).into_response())
}

async fn refresh(State(app): State<Arc<App>>, body: Bytes) -> Result<Response, StatusCode> {
    if !body.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    app.controls
        .try_send(Control::Refresh)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    Ok((StatusCode::ACCEPTED, Json(json!({"scheduled":true}))).into_response())
}
