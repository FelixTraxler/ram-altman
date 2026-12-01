use std::{
    collections::HashMap,
    env, fs,
    io::{self, IsTerminal, Write},
    path::PathBuf,
    thread,
    time::Duration,
};

const HELP: &str = "res-monitor — see which apps use RAM on Linux

Usage: res-monitor [--watch] [--top N] [--config FILE]

  --watch        Refresh every two seconds (Ctrl-C to quit)
  --top N        Show the N largest app groups and their combined RAM (default view: 8 groups)
  --config FILE  Read personal labels, one executable=Display Name per line
  -h, --help     Show this help";

#[derive(Default)]
struct Group {
    rss: u64,
    count: usize,
}

fn kib_field(contents: &str, key: &str) -> Option<u64> {
    contents.lines().find_map(|line| {
        let value = line.strip_prefix(key)?;
        value.split_whitespace().next()?.parse().ok()
    })
}

fn size(kib: u64) -> String {
    if kib >= 1024 * 1024 {
        format!("{:.1} GiB", kib as f64 / 1048576.0)
    } else if kib >= 1024 {
        format!("{:.0} MiB", kib as f64 / 1024.0)
    } else {
        format!("{kib} KiB")
    }
}

fn label<'a>(name: &'a str, labels: &'a HashMap<String, String>) -> &'a str {
    if let Some(custom) = labels.get(name) {
        return custom;
    }
    match name {
        "chrome" | "google-chrome" => "Google Chrome",
        "chromium" | "chromium-browser" => "Chromium",
        "firefox" | "firefox-bin" => "Firefox",
        "code" => "Visual Studio Code",
        "gnome-shell" => "GNOME desktop",
        "plasmashell" => "KDE Plasma desktop",
        other => other,
    }
}

fn read_labels(path: PathBuf) -> Result<HashMap<String, String>, String> {
    let source = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut labels = HashMap::new();
    for (i, line) in source.lines().map(str::trim).enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .map(|(k, v)| (k.trim(), v.trim()))
            .filter(|(k, v)| !k.is_empty() && !v.is_empty())
            .ok_or_else(|| {
                format!(
                    "{}:{}: expected executable=Display Name",
                    path.display(),
                    i + 1
                )
            })?;
        labels.insert(key.into(), value.into());
    }
    Ok(labels)
}

fn snapshot(top: Option<usize>, labels: &HashMap<String, String>) -> io::Result<String> {
    let mem = fs::read_to_string("/proc/meminfo")?;
    let field = |key| {
        kib_field(&mem, key)
            .ok_or_else(|| io::Error::other(format!("missing {key} in /proc/meminfo")))
    };
    let total = field("MemTotal:")?;
    let available = field("MemAvailable:")?;
    if total == 0 || available > total {
        return Err(io::Error::other("invalid memory totals in /proc/meminfo"));
    }
    let used = total - available;
    let percent = 100.0 * used as f64 / total as f64;
    let filled = (percent / 5.0).round() as usize;
    let mut out = format!(
        "RAM   {} / {} used   ({percent:.0}%)\n      [{}{}]   {} available\n",
        size(used),
        size(total),
        "#".repeat(filled),
        ".".repeat(20 - filled),
        size(available)
    );

    let mut groups = HashMap::<String, Group>::new();
    for entry in fs::read_dir("/proc")?.flatten() {
        if entry.file_name().to_string_lossy().parse::<u32>().is_err() {
            continue;
        }
        let dir = entry.path();
        let Ok(status) = fs::read_to_string(dir.join("status")) else {
            continue;
        };
        let Some(rss) = kib_field(&status, "VmRSS:").filter(|n| *n > 0) else {
            continue;
        };
        let exe = fs::read_link(dir.join("exe")).ok();
        let name = exe
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .or_else(|| {
                status
                    .lines()
                    .find_map(|l| l.strip_prefix("Name:").map(str::trim))
            })
            .unwrap_or("Unknown");
        let name = name.strip_suffix(" (deleted)").unwrap_or(name);
        let group = groups.entry(label(name, labels).into()).or_default();
        group.rss += rss;
        group.count += 1;
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_unstable_by(|(a, x), (b, y)| y.rss.cmp(&x.rss).then(a.cmp(b)));
    out.push_str("\n        RAM   PROCS   APP\n");
    if groups.is_empty() {
        out.push_str("No processes with readable RAM usage.\n");
    }
    groups.truncate(top.unwrap_or(8));
    for (name, group) in &groups {
        let safe_name: String = name.chars().filter(|c| !c.is_control()).collect();
        out.push_str(&format!(
            "{:>11}   {:>5}   {safe_name}\n",
            size(group.rss),
            group.count
        ));
    }
    if top.is_some() {
        let subtotal = groups.iter().map(|(_, group)| group.rss).sum();
        out.push_str(&format!(
            "\nTotal RAM for displayed apps: {}\n",
            size(subtotal)
        ));
    }
    out.push_str(
        "\nApp totals use resident memory (RSS) and can count shared pages more than once.\n",
    );
    Ok(out)
}

fn run() -> Result<(), String> {
    let mut top = None;
    let mut watch = false;
    let mut labels = HashMap::new();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{HELP}");
                return Ok(());
            }
            "--watch" => watch = true,
            "--top" => {
                top = Some(
                    args.next()
                        .and_then(|n| n.parse().ok())
                        .filter(|n| *n > 0)
                        .ok_or("--top needs a positive integer")?,
                );
            }
            "--config" => {
                labels = read_labels(args.next().ok_or("--config needs a file path")?.into())?
            }
            _ => return Err(format!("unknown option {arg} (see --help)")),
        }
    }
    let terminal = io::stdout().is_terminal();
    loop {
        let report =
            snapshot(top, &labels).map_err(|e| format!("reading Linux memory data: {e}"))?;
        let mut stdout = io::stdout().lock();
        let prefix = if watch && terminal {
            "\x1b[H\x1b[2J"
        } else {
            ""
        };
        if let Err(e) = write!(stdout, "{prefix}{report}").and_then(|_| stdout.flush()) {
            if e.kind() == io::ErrorKind::BrokenPipe {
                return Ok(());
            }
            return Err(e.to_string());
        }
        drop(stdout);
        if !watch {
            return Ok(());
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("res-monitor: {message}");
            std::process::ExitCode::FAILURE
        }
    }
}
