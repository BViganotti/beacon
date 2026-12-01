//! Launcher integration tests: a real child process, a real loopback request.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Duration;

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_beacon")
}

#[test]
fn launcher_starts_a_reachable_studio_without_opening_a_browser() {
    let mut child = Command::new(binary())
        .args(["--no-open", "--port", "0", "--scenario", "line"])
        .env("BEACON_NO_OPEN", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launcher starts");
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut first = String::new();
    reader.read_line(&mut first).expect("launcher prints a URL");
    assert!(
        first.starts_with("BEACON_URL="),
        "unexpected line {first:?}"
    );
    let url = first.trim().split('=').nth(1).unwrap().to_string();
    assert!(url.starts_with("http://127.0.0.1:"));
    let without_scheme = url.trim_start_matches("http://");
    let authority = without_scheme.split('/').next().unwrap();
    let mut stream = TcpStream::connect(authority).expect("studio is reachable");
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .write_all(b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
    assert!(response.contains("\"app\":\"beacon\""));
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn unknown_arguments_fail_before_starting() {
    let output = Command::new(binary())
        .arg("--not-a-flag")
        .output()
        .expect("launcher runs");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown argument"), "{stderr}");
}

#[test]
fn invalid_scenario_fails_cleanly() {
    let output = Command::new(binary())
        .args(["--no-open", "--port", "0", "--scenario", "not-real"])
        .output()
        .expect("launcher runs");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("scenario"), "{stderr}");
}

#[test]
fn help_and_invalid_port_exit_without_starting_a_server() {
    let help = Command::new(binary()).arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--no-open"));
    let invalid = Command::new(binary())
        .args(["--port", "not-a-number"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid port"));
}
