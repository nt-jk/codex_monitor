//! 로컬 서비스의 경계와 공개 필드 계약을 합성 데이터로 확인합니다.
use super::conversation::HistoryQuery;
use super::*;
use crate::storage::test_dir;
use serde_json::json;
use std::fs;

#[test]
fn closing_a_window_stops_its_listener_even_with_an_open_stream() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpStream,
    };
    let root = test_dir();
    let socket = root.path().join("missing.sock");
    let (ready, address) = std::sync::mpsc::channel();
    let (stop, stopped) = oneshot::channel();
    let worker = std::thread::spawn(move || {
        run_local(
            socket,
            Language::Eng,
            Assets::new(None).unwrap(),
            move |access| {
                let _ = ready.send(access);
            },
            async {
                let _ = stopped.await;
            },
        )
    });
    let access = address.recv_timeout(Duration::from_secs(5)).unwrap();
    let host = access.origin.strip_prefix("http://127.0.0.1:").unwrap();
    let endpoint = (Ipv4Addr::LOCALHOST, host.parse::<u16>().unwrap());
    let mut stream = TcpStream::connect(endpoint).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{host}\r\nAuthorization: Bearer {}\r\n\r\n",
        access.key
    )
    .unwrap();
    let mut status = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut status).unwrap();
    assert!(status.starts_with("HTTP/1.1 200"));
    stop.send(()).unwrap();
    worker.join().unwrap().unwrap();
    assert!(TcpStream::connect(endpoint).is_err());
}

#[test]
fn only_the_selected_asset_source_is_used() {
    let root = test_dir();
    assert!(Assets::new(Some(root.path())).is_err());
    let embedded = Assets::new(None).unwrap();
    let paths = [
        "index.html",
        "app.js",
        "style.css",
        "assets/theme.css",
        "assets/view.js",
        "assets/dialogs.js",
        "assets/icons.svg",
        "assets/mark.svg",
    ];
    fs::create_dir(root.path().join("assets")).unwrap();
    for path in paths {
        fs::write(root.path().join(path), embedded.read(path).unwrap()).unwrap();
    }
    let external = Assets::new(Some(root.path())).unwrap();
    for path in paths {
        assert_eq!(external.read(path).unwrap(), embedded.read(path).unwrap());
    }
    fs::write(root.path().join("style.css"), "body{color:red}").unwrap();
    assert_eq!(
        external.read("style.css").unwrap(),
        "body{color:red}".as_bytes()
    );
    assert_ne!(
        external.read("style.css").unwrap(),
        embedded.read("style.css").unwrap()
    );
    fs::remove_file(root.path().join("index.html")).unwrap();
    assert!(external.read("index.html").is_err());
    assert!(!embedded.read("index.html").unwrap().is_empty());
}

#[test]
fn external_assets_reject_links_and_paths_outside_the_ui() {
    let root = test_dir();
    let dir = root.path().join("ui");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("index.html"), "test").unwrap();
    let secret = root.path().join("secret.js");
    fs::write(&secret, "private").unwrap();
    let external = Assets::new(Some(&dir)).unwrap();
    fs::create_dir_all(dir.join("assets/icons")).unwrap();
    fs::write(dir.join("assets/icons/icon.svg"), "<svg/>").unwrap();
    assert_eq!(external.read("assets/icons/icon.svg").unwrap(), b"<svg/>");
    for path in [
        "../secret.js",
        "%2e%2e/secret.js",
        "/secret.js",
        "..\\secret.js",
        "C:/secret.js",
        "index.html:secret.js",
        "data/a.js",
        "logs/a.css",
        ".env",
        "",
    ] {
        assert!(external.read(path).is_err(), "{path}");
    }
    fs::hard_link(&secret, dir.join("app.js")).unwrap();
    assert!(external.read("app.js").is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&secret, dir.join("style.css")).unwrap();
        symlink(root.path(), dir.join("assets/link")).unwrap();
        assert!(external.read("style.css").is_err());
        assert!(external.read("assets/link/secret.js").is_err());
        symlink(&dir, root.path().join("link")).unwrap();
        assert!(Assets::new(Some(&root.path().join("link"))).is_err());
        assert!(Assets::new(Some(&root.path().join("link/"))).is_err());
    }
}

#[test]
fn only_known_controls_and_history_fields_are_accepted() {
    let change = json!({"threadIds":["a"], "range":"7d", "scope":"selected", "selectionVersion":0});
    assert!(serde_json::from_value::<SelectionChange>(change.clone()).is_ok());
    for (key, bad) in [
        ("scope", "all"),
        ("range", "year"),
        ("method", "thread/start"),
        ("socket", "other"),
    ] {
        let mut invalid = change.clone();
        invalid[key] = json!(bad);
        assert!(serde_json::from_value::<SelectionChange>(invalid).is_err());
    }
    assert!(serde_json::from_value::<HistoryQuery>(json!({"threadId":"a","path":"bad"})).is_err());
}
