use crate::{read_labels, snapshot};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn stty(args: &[&str]) -> io::Result<String> {
    let output = Command::new("stty")
        .args(args)
        .stdin(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "stty: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

struct Terminal(String);

impl Terminal {
    fn enter() -> io::Result<Self> {
        let saved = Self(stty(&["-g"])?);
        // Keep output processing for newlines. Deliver control keys to our event loop.
        stty(&[
            "-icanon", "-echo", "-isig", "-iexten", "-ixon", "min", "0", "time", "2",
        ])?;
        io::stdout().write_all(b"\x1b[?1049h\x1b[?25l\x1b[?7l")?;
        Ok(saved)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let mut stdout = io::stdout().lock();
        let _ = stdout.write_all(b"\x1b[0m\x1b[?7h\x1b[?25h\x1b[?1049l");
        let _ = stdout.flush();
        let _ = stty(&[&self.0]);
    }
}

fn height() -> usize {
    stty(&["size"])
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .filter(|&n| n > 0)
        .unwrap_or(24)
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

pub fn run() -> io::Result<()> {
    let _terminal = Terminal::enter()?;
    let mut input = io::stdin().lock();
    let mut tmux = false;
    let mut limit = 8usize;
    let mut labels = HashMap::new();
    let mut path: Option<Vec<u8>> = None;
    let mut message = String::new();
    let mut dirty = true;
    let mut last_draw = Instant::now();
    loop {
        if dirty || last_draw.elapsed() >= Duration::from_secs(2) {
            let rows = height();
            let extra = usize::from(path.is_some() || !message.is_empty());
            let visible = limit.min(rows.saturating_sub(12 + extra).max(1));
            let (apps, sessions) = if tmux {
                ("Apps", "[Tmux sessions]")
            } else {
                ("[Apps]", "Tmux sessions")
            };
            let mut frame = format!(
                "\x1b[H\x1b[2J\x1b[1;36mRAM monitor\x1b[0m    Live · 2s\n1 {apps}    2 {sessions}    Top {visible}\n+/- Rows   L Load labels   Q Quit\n"
            );
            if let Some(bytes) = &path {
                frame.push_str(&format!(
                    "Label file (Enter to load, Esc to cancel): {}▏\n",
                    clean(&String::from_utf8_lossy(bytes))
                ));
            } else if !message.is_empty() {
                frame.push_str(&format!("{}\n", clean(&message)));
            }
            frame.push('\n');
            match snapshot(Some(visible), &labels, tmux) {
                Ok(report) => frame.push_str(&report),
                Err(e) => frame.push_str(&clean(&e.to_string())),
            }
            // Avoid scrolling the controls off-screen on short terminals.
            let frame = frame.lines().take(rows).collect::<Vec<_>>().join("\n");
            let mut stdout = io::stdout().lock();
            stdout.write_all(frame.as_bytes())?;
            stdout.flush()?;
            dirty = false;
            last_draw = Instant::now();
        }

        let mut key = [0];
        if input.read(&mut key)? == 0 {
            continue;
        }
        if key[0] == 3 {
            break;
        }
        if let Some(bytes) = &mut path {
            match key[0] {
                27 => path = None,
                b'\n' | b'\r' => {
                    let filename = String::from_utf8_lossy(bytes).into_owned();
                    match read_labels(filename.clone().into()) {
                        Ok(new_labels) => {
                            labels = new_labels;
                            message = format!("Loaded labels from {filename}");
                        }
                        Err(e) => message = e,
                    }
                    path = None;
                }
                8 | 127 => {
                    if let Some(start) = bytes.iter().rposition(|b| b & 0xc0 != 0x80) {
                        bytes.truncate(start);
                    }
                }
                b if b >= 32 => bytes.push(b),
                _ => continue,
            }
        } else {
            match key[0].to_ascii_lowercase() {
                b'q' => break,
                b'1' => tmux = false,
                b'2' => tmux = true,
                b'\t' => tmux = !tmux,
                b'+' | b'=' => limit = limit.saturating_add(1),
                b'-' => limit = limit.saturating_sub(1).max(1),
                b'l' => path = Some(Vec::new()),
                _ => continue,
            }
            message.clear();
        }
        dirty = true;
    }
    Ok(())
}
