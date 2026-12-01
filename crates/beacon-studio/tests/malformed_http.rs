//! Malformed HTTP request hardening for the Studio parser.

use beacon_core::rng::Rng;
use beacon_studio::http::read_request;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[test]
fn one_thousand_random_http_requests_never_panic() {
    let mut rng = Rng::new(0x4854_5450);
    for _ in 0..1000 {
        let length = rng.below(600) as usize;
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            bytes.push(rng.below(256) as u8);
        }
        match catch_unwind(AssertUnwindSafe(|| read_request(&mut Cursor::new(bytes)))) {
            Ok(Ok(request)) => {
                assert!(!request.method.is_empty());
                assert!(request.path.starts_with('/'));
            }
            Ok(Err(error)) => {
                assert!(!error.message.is_empty());
                assert!(error.status >= 400);
            }
            Err(_) => panic!("http parser panicked"),
        }
    }
}

#[test]
fn one_thousand_malformed_structured_requests_never_panic() {
    let mut rng = Rng::new(0x4854_5451);
    let methods = ["GET", "POST", "PUT", "DELETE", "get", "POSTING", ""];
    let paths = [
        "/",
        "/api/state",
        "/assets/app.js",
        "http://x/y",
        "relative",
        "",
        "/a?b=c",
    ];
    for _ in 0..1000 {
        let method = methods[rng.below(methods.len() as u64) as usize];
        let path = paths[rng.below(paths.len() as u64) as usize];
        let version = match rng.below(4) {
            0 => "HTTP/1.1",
            1 => "HTTP/1.0",
            2 => "HTTP/2.0",
            _ => "nonsense",
        };
        let body = match rng.below(3) {
            0 => String::new(),
            1 => "{\"a\":1}".to_string(),
            _ => "x".repeat(rng.below(32) as usize),
        };
        let mut raw = format!("{method} {path} {version}\r\nHost: 127.0.0.1\r\n");
        if rng.below(2) == 0 {
            raw.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        raw.push_str("\r\n");
        raw.push_str(&body);
        match catch_unwind(AssertUnwindSafe(|| {
            read_request(&mut Cursor::new(raw.into_bytes()))
        })) {
            Ok(_) => {}
            Err(_) => panic!("http parser panicked on structured input"),
        }
    }
}

#[test]
fn header_and_query_limits_are_enforced() {
    let mut many_headers = String::from("GET / HTTP/1.1\r\n");
    for index in 0..100 {
        many_headers.push_str(&format!("X-{index}: value\r\n"));
    }
    many_headers.push_str("\r\n");
    assert!(read_request(&mut Cursor::new(many_headers.into_bytes())).is_err());

    let long_query = format!("GET /?x={} HTTP/1.1\r\n\r\n", "a".repeat(3000));
    assert!(read_request(&mut Cursor::new(long_query.into_bytes())).is_err());

    let bad_percent = b"GET /?token=%GG HTTP/1.1\r\n\r\n";
    assert!(read_request(&mut Cursor::new(bad_percent.to_vec())).is_err());
}

#[test]
fn valid_requests_survive_the_corpus() {
    let raw = b"GET /api/state?token=abc HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n";
    let request = read_request(&mut Cursor::new(raw.to_vec())).unwrap();
    assert_eq!(request.method, "GET");
    assert_eq!(request.path, "/api/state");
    assert_eq!(request.query_get("token"), Some("abc"));
}
