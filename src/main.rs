//! NIRULAYOUT: every NIRUWM layout as a live mini diagram of the focused
//! workspace. Pick one with the arrows and Enter or a click; set the master
//! area and the scroll layout's column width. Everything goes through
//! `niructl` (`layouts --json`, `layout set`, `subscribe`).

mod app;
mod diagram;
mod icon;
mod ipc;
mod keymap;
mod xstate;

use std::process::ExitCode;
use std::time::Instant;
use x11rb::connection::Connection as _;

const CLAIM: &str = "_NIRULAYOUT_RUNNING";

const USAGE: &str = "Usage: nirulayout [--list [--json]] [--version] [--help]

  (no arguments)  open the layout picker on the focused screen; a second
                  start closes it again
  --list          print the layouts: name, label, key and description,
                  tab-separated, one per line
  --list --json   the same as JSON (what `niructl layouts --json` says)

In the window: arrows or h/j/k/l select, Enter uses the layout and closes,
Space or a click uses it and stays open, -/+ narrow or widen the master
area, d/i take a window from or add one to it, 1-4 set the Scroll
layout's column width, ? shows every key, Esc closes.

NIRULAYOUT_NIRUCTL names another niructl (tests use a stand-in);
NIRULAYOUT_TIMING=1 prints the time to the first frame.";

fn main() -> ExitCode {
    let started = Instant::now();
    nirukit::app::init("nirulayout");
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("--version") || has("-V") {
        println!("NIRULAYOUT {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if has("--help") || has("-h") {
        println!("NIRULAYOUT {}\n{USAGE}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if let Some(bad) = args
        .iter()
        .find(|a| !matches!(a.as_str(), "--list" | "--json"))
        .or_else(|| (has("--json") && !has("--list")).then(|| &args[0]))
    {
        eprintln!("nirulayout: unknown argument: {bad} (try --help)");
        return ExitCode::from(2);
    }
    if has("--list") {
        return list(has("--json"));
    }
    window(started)
}

fn list(json: bool) -> ExitCode {
    match ipc::layouts() {
        Ok(l) => {
            ipc::store_layouts(&l);
            if json {
                println!("{}", serde_json::to_string_pretty(&l).unwrap_or_default());
            } else {
                for x in &l {
                    println!("{}\t{}\t{}\t{}", x.name, x.title(), x.key, x.description);
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("nirulayout: could not list the layouts: {e}");
            ExitCode::FAILURE
        }
    }
}

fn window(started: Instant) -> ExitCode {
    let (c, screen_no) = match x11rb::connect(None) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("nirulayout: cannot open the display: {e}");
            return ExitCode::FAILURE;
        }
    };
    if std::env::var_os("NIRULAYOUT_MULTI").is_none()
        && nirukit::x::raise_running(
            &c,
            screen_no,
            CLAIM,
            nirukit::shell::request_prop(),
            "toggle",
        )
    {
        return ExitCode::SUCCESS;
    }
    let feed = ipc::Feed::new(nirukit::shell::waker());
    // The list the last start saw paints the first frame at once; the
    // window manager's answer follows. Without one, ask and wait.
    let cached = ipc::cached_layouts();
    let fresh = cached.is_some();
    let layouts = match cached {
        Some(l) => Ok(l),
        None => ipc::layouts().inspect(|l| ipc::store_layouts(l)),
    };
    let root = c.setup().roots[screen_no].root;
    let atoms = xstate::Atoms::new(&c);
    let (screens, current) = atoms
        .as_ref()
        .map(|a| xstate::read(&c, root, a))
        .unwrap_or_default();
    let mi = xstate::focused(&screens, current);
    let (rw, rh) = xstate::root_size(&c, screen_no);
    let (sx, sy, sw, sh) = match screens.get(mi) {
        Some(s) => (
            s.x,
            s.y,
            s.width.max(1),
            if s.height > 0 { s.height } else { rh },
        ),
        None => (0, 0, rw, rh),
    };
    let desktop = screens.get(mi).map(|s| s.desktop()).or(current);
    let windows = match (&atoms, desktop) {
        (Some(a), Some(d)) => xstate::count_windows(&c, root, a, d, 0),
        _ => 1,
    };
    let start = app::Start {
        monitor: mi,
        monitor_name: screens.get(mi).map(|s| s.name.clone()).unwrap_or_default(),
        desktop,
        workspace: screens
            .get(mi)
            .map_or(current.unwrap_or(0) + 1, |s| s.active + 1),
        layout: screens
            .get(mi)
            .map(|s| s.layout.clone())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| "tile".into()),
        windows,
        aspect: sw as f32 / sh.max(1) as f32,
        layouts,
    };
    let n = start.layouts.as_ref().map_or(0, Vec::len);
    let size = app::window_size(n, start.aspect);
    let pos = (sx + (sw - size.0 as i32) / 2, sy + (sh - size.1 as i32) / 2);
    if nirukit::app::env_on("TIMING") {
        eprintln!(
            "nirulayout: state read after {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
    feed.follow();
    if fresh {
        feed.fetch_layouts();
    }
    let mut a = app::LayoutApp::new(start, feed.clone());
    let opts = nirukit::shell::Opts {
        title: "NIRULAYOUT",
        class: "nirulayout",
        size,
        pos,
        min: (360, 240),
        kind: nirukit::x::Kind::Normal,
        icon: icon::icons,
        watch: Vec::new(),
        claim: Some(CLAIM),
        conn: Some((c, screen_no)),
    };
    let r = nirukit::shell::run(&mut a, opts, started);
    feed.stop();
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("nirulayout: {e}");
            ExitCode::FAILURE
        }
    }
}
