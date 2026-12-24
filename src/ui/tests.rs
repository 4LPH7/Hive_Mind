use super::*;

fn app() -> (App, String, String) {
    let (access, code) = Access::new(4100).unwrap();
    let cfg = crate::common::load_config(
        Some("/no/such/vault".into()),
        Some("/no/such/projects".into()),
        Some("/no/such/hive.sqlite".into()),
        None,
    );
    let app = App::new(cfg, Vault::Broken("no vault".into()), access);
    let token = app.access.swap(&code, Instant::now()).unwrap();
    (app, code, token)
}

fn request(method: &str, path: &str, token: Option<&str>) -> Request {
    Request {
        method: method.into(),
        path: path.into(),
        host: "127.0.0.1:4100".into(),
        token: token.map(Into::into),
        ..Request::default()
    }
}

#[test]
fn test_only_the_static_page_answers_without_the_token() {
    let (app, code, token) = app();
    for (path, ..) in FILES {
        let status = app.respond(&request("GET", path, None)).status;
        assert_eq!(status, 200, "{path}");
    }
    for bad in [None, Some(""), Some("wrong"), Some(code.as_str())] {
        for (method, path) in [
            ("GET", "/api/home"),
            ("POST", "/api/quit"),
            ("GET", "/api/stay"),
            ("POST", "/api/connect"),
            ("POST", "/api/disconnect"),
            ("POST", "/api/undo"),
            ("POST", "/api/look"),
            ("POST", "/api/pick"),
            ("POST", "/api/setup"),
            ("POST", "/api/open"),
            ("POST", "/api/calm"),
            ("POST", "/api/look-newer"),
            ("POST", "/api/update"),
            ("POST", "/api/updates"),
            ("GET", "/api/x"),
        ] {
            assert_eq!(
                app.respond(&request(method, path, bad)).status,
                401,
                "{path}"
            );
        }
    }
    assert_eq!(
        app.respond(&request("GET", "/api/home", Some(&token)))
            .status,
        200
    );
    assert_eq!(
        app.respond(&request("GET", "/api/quit", Some(&token)))
            .status,
        404
    );
}

#[test]
fn test_other_sites_and_other_names_are_refused() {
    let (app, _, token) = app();
    let ok = request("GET", "/api/home", Some(&token));
    for host in [
        "localhost:4100",
        "evil.test:4100",
        "127.0.0.1",
        "127.0.0.1:4101",
        "",
    ] {
        let req = Request {
            host: host.into(),
            ..ok.clone()
        };
        assert_eq!(app.respond(&req).status, 403, "{host}");
    }
    for (origin, status) in [
        ("http://127.0.0.1:4100", 200),
        ("http://127.0.0.1:4101", 403),
        ("https://evil.test", 403),
        ("null", 403),
    ] {
        let req = Request {
            origin: Some(origin.into()),
            ..ok.clone()
        };
        assert_eq!(app.respond(&req).status, status, "{origin}");
    }
}

#[test]
fn test_the_code_works_once_briefly_and_not_by_guessing() {
    let now = Instant::now();
    let (access, code) = Access::new(1).unwrap();
    assert!(access.swap("wrong", now).is_none());
    assert!(access.swap(&code, now).is_some());
    assert!(access.swap(&code, now).is_none(), "used up");

    let (access, code) = Access::new(1).unwrap();
    assert!(
        access.swap(&code, now + Duration::from_secs(90)).is_none(),
        "too old"
    );

    let (access, code) = Access::new(1).unwrap();
    for _ in 0..5 {
        assert!(access.swap("guess", now).is_none());
    }
    assert!(access.swap(&code, now).is_none(), "too many guesses");
    assert!(code.len() == 64 && Access::new(1).unwrap().1 != code);
}

#[test]
fn test_request_heads() {
    let head = |lines: &str| http::parse(format!("GET / HTTP/1.1\r\n{lines}\r\n").as_bytes());
    let req = head("Host: a:1\r\nAuthorization: Bearer t\r\nX-Hive-Code: c\r\n")
        .unwrap()
        .unwrap();
    assert_eq!(
        (req.host.as_str(), req.token.as_deref(), req.code.as_deref()),
        ("a:1", Some("t"), Some("c"))
    );
    assert!(http::parse(b"GET / HTTP/1.1\r\nHost: a").unwrap().is_none());
    for bad in [
        "Host: a\r\nHost: b\r\n",
        "Transfer-Encoding: chunked\r\n",
        "Content-Length: 5\r\n",
    ] {
        assert!(head(bad).is_err(), "{bad}");
    }
    assert!(http::parse(b"\x00\x01\r\n\r\n").is_err());
}

/// The page runs without inline script or style (its security policy forbids them) and loads nothing from elsewhere.
#[test]
fn test_the_page_keeps_to_its_own_policy() {
    let html = include_str!("assets/index.html");
    assert!(!html.contains("<style") && !html.contains(" style=") && !html.contains("onclick"));
    for part in html.split("<script").skip(1) {
        assert!(part.starts_with(" src=\"/"), "inline script");
    }
    let js = concat!(
        include_str!("assets/app.js"),
        include_str!("assets/scene.js"),
        include_str!("assets/setup.js"),
        include_str!("../../docs/glass.js")
    );
    for word in [
        "innerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "https://",
    ] {
        assert!(!js.contains(word), "{word}");
    }
    for name in ["Marvel", "Venom", "Agony"] {
        assert!(
            !html.contains(name)
                && !js.contains(name)
                && !include_str!("assets/app.css").contains(name)
        );
    }
}

#[test]
fn test_what_a_click_carries() {
    let wish = |data: &str| {
        let req = Request {
            data: Some(data.into()),
            ..Request::default()
        };
        req.wish::<Wish>()
    };
    let wanted =
        wish("%7B%22vault%22%3A%22D%3A%5C%5CMy%20n%C3%B6tes%22%2C%22demo%22%3Atrue%7D").unwrap();
    assert_eq!(
        wanted.vault.as_deref(),
        Some(Path::new("D:\\My n\u{f6}tes"))
    );
    assert!(wanted.demo && !wanted.shortcut && wanted.projects.is_none());
    for bad in ["%", "%7", "%zz", "%7B", "[]", "%C3%B6%", "a%\u{f6}"] {
        assert!(wish(bad).is_none(), "{bad}");
    }
    assert!(Request::default().wish::<Wish>().is_some());
}
