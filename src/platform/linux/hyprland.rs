use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use serde::Deserialize;

/// The app asks once before its first frame, so a Hyprland that hangs must not hold that up for long.
const ANSWERS_WITHIN: Duration = Duration::from_millis(200);

/// The Hyprland this process runs under, asked over its socket as `hyprctl` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hyprland {
    socket: PathBuf,
}

impl Hyprland {
    pub fn running(env: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let runtime = PathBuf::from(env("XDG_RUNTIME_DIR")?);
        let instance = env("HYPRLAND_INSTANCE_SIGNATURE")?;
        Some(Self::at(
            runtime.join("hypr").join(instance).join(".socket.sock"),
        ))
    }

    pub fn at(socket: PathBuf) -> Self {
        Self { socket }
    }

    /// How round the corners of its windows are, which an Omarchy theme or the reader sets.
    pub fn window_rounding(&self) -> anyhow::Result<WindowRounding> {
        let answer = self
            .ask("j/getoption decoration:rounding")
            .with_context(|| format!("could not ask Hyprland at {}", self.socket.display()))?;
        let option: IntOption = serde_json::from_str(&answer)
            .with_context(|| format!("Hyprland gave no window rounding: {answer}"))?;
        Ok(WindowRounding::new(option.int))
    }

    fn ask(&self, request: &str) -> std::io::Result<String> {
        let mut stream = UnixStream::connect(&self.socket)?;
        stream.set_read_timeout(Some(ANSWERS_WITHIN))?;
        stream.set_write_timeout(Some(ANSWERS_WITHIN))?;
        stream.write_all(request.as_bytes())?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    }
}

#[derive(Deserialize)]
struct IntOption {
    int: u16,
}

/// The corner radius of the desktop's windows, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowRounding(u16);

impl WindowRounding {
    pub const fn new(pixels: u16) -> Self {
        Self(pixels)
    }

    pub fn pixels(self) -> f32 {
        f32::from(self.0)
    }
}
