//! Hyprland's window rounding, asked from a fake socket on any host.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::thread;

use guided_review::platform::{Hyprland, WindowRounding};

fn answering(answer: &'static str) -> (tempfile::TempDir, Hyprland, thread::JoinHandle<String>) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s");
    let listener = UnixListener::bind(&socket).unwrap();
    let asked = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 256];
        let length = stream.read(&mut request).unwrap();
        stream.write_all(answer.as_bytes()).unwrap();
        String::from_utf8_lossy(&request[..length]).into_owned()
    });
    (dir, Hyprland::at(socket), asked)
}

#[test]
fn the_window_rounding_is_what_hyprland_answers() {
    let (_dir, hyprland, asked) =
        answering(r#"{"option": "decoration:rounding", "int": 6, "set": true }"#);

    assert_eq!(
        hyprland.window_rounding().ok(),
        Some(WindowRounding::new(6))
    );
    assert_eq!(asked.join().unwrap(), "j/getoption decoration:rounding");
}

#[test]
fn an_answer_that_holds_no_rounding_is_an_error() {
    let (_dir, hyprland, _asked) = answering("no such option");

    assert!(hyprland.window_rounding().is_err());
}

#[test]
fn a_hyprland_that_is_gone_is_an_error() {
    let dir = tempfile::tempdir().unwrap();

    assert!(
        Hyprland::at(dir.path().join("gone"))
            .window_rounding()
            .is_err()
    );
}

#[test]
fn the_running_hyprland_is_the_one_the_environment_names() {
    let env = |name: &str| match name {
        "XDG_RUNTIME_DIR" => Some(OsString::from("/run/user/7")),
        "HYPRLAND_INSTANCE_SIGNATURE" => Some(OsString::from("abc_1")),
        _ => None,
    };

    assert_eq!(
        Hyprland::running(env),
        Some(Hyprland::at(PathBuf::from(
            "/run/user/7/hypr/abc_1/.socket.sock"
        )))
    );
    assert_eq!(
        Hyprland::running(|name| env(name).filter(|_| name != "HYPRLAND_INSTANCE_SIGNATURE")),
        None
    );
}
