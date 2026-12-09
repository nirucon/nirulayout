//! The window under a real X server, against the fixture `niructl`
//! (`tests/niructl-fixture.sh`).
//!
//! Ignored by default because it needs `Xvfb`, `xdotool`, `xprop` and `xwd`; CI runs it with `cargo test --locked --test xvfb --
//! --ignored`. Each test starts its own Xvfb on a display from
//! `NLY_DISPLAY` (default 945) upwards, publishes two fake NIRUWM screens
//! and three client windows on the root window, and never touches a real
//! display or window manager.
//!
//! `NLY_NIRUCTL=/path/to/niructl` runs the same checks against a real
//! `niructl` instead (only the ones that need no fixture state).

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, PropMode, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

static NEXT: AtomicU32 = AtomicU32::new(0);

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_nirulayout"))
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/niructl-fixture.sh")
}

struct Session {
    root: PathBuf,
    display: String,
    xvfb: Child,
    /// Holds the fake client windows (they live as long as it does).
    x: Option<RustConnection>,
    clients: Vec<u32>,
    app: Option<Child>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(a) = self.app.as_mut() {
            let _ = a.kill();
            let _ = a.wait();
        }
        self.x = None;
        let _ = self.xvfb.kill();
        let _ = self.xvfb.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Session {
    fn new() -> Session {
        let base: u32 = std::env::var("NLY_DISPLAY")
            .ok()
            .and_then(|d| d.parse().ok())
            .unwrap_or(945);
        let n = base + NEXT.fetch_add(1, Ordering::SeqCst);
        let display = format!(":{n}");
        let root = std::env::temp_dir().join(format!("nly-xvfb-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("cache")).unwrap();
        let xvfb = Command::new("Xvfb")
            .args([&display, "-screen", "0", "3200x1080x24", "-nolisten", "tcp"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xvfb");
        let mut s = Session {
            root,
            display,
            xvfb,
            x: None,
            clients: Vec::new(),
            app: None,
        };
        let start = Instant::now();
        let conn = loop {
            if let Ok((c, _)) = x11rb::connect(Some(&s.display)) {
                break c;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "Xvfb did not start"
            );
            sleep(Duration::from_millis(50));
        };
        s.x = Some(conn);
        // Two screens; the second shows global desktop 11 (its workspace 3).
        s.root_prop8(
            "_NIRUWM_MONITORS",
            "LEFT\t0\t0\t1280\t0\t9\t0\ttile\t1024\nFX-1\t1280\t0\t1920\t9\t9\t2\ttile\t1080",
        );
        s.root_prop32("_NET_CURRENT_DESKTOP", AtomEnum::CARDINAL, &[11]);
        s
    }

    fn atom(&self, name: &str) -> u32 {
        let c = self.x.as_ref().unwrap();
        c.intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom
    }

    fn root_window(&self) -> u32 {
        self.x.as_ref().unwrap().setup().roots[0].root
    }

    fn root_prop8(&self, name: &str, value: &str) {
        let (a, utf8) = (self.atom(name), self.atom("UTF8_STRING"));
        let c = self.x.as_ref().unwrap();
        c.change_property8(
            PropMode::REPLACE,
            self.root_window(),
            a,
            utf8,
            value.as_bytes(),
        )
        .unwrap();
        c.flush().unwrap();
    }

    fn root_prop32(&self, name: &str, ty: AtomEnum, value: &[u32]) {
        let a = self.atom(name);
        let c = self.x.as_ref().unwrap();
        c.change_property32(PropMode::REPLACE, self.root_window(), a, ty, value)
            .unwrap();
        c.flush().unwrap();
    }

    /// `n` more client windows; the first `on` of them on desktop 11, the
    /// rest on desktop 0 (the other screen).
    fn clients(&mut self, n: usize, on: usize) {
        let desk = self.atom("_NET_WM_DESKTOP");
        let root = self.root_window();
        for i in 0..n {
            let c = self.x.as_ref().unwrap();
            let w = c.generate_id().unwrap();
            c.create_window(
                0,
                w,
                root,
                0,
                0,
                100,
                60,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::new(),
            )
            .unwrap();
            let d = if i < on { 11 } else { 0 };
            c.change_property32(PropMode::REPLACE, w, desk, AtomEnum::CARDINAL, &[d])
                .unwrap();
            self.clients.push(w);
        }
        let list = self.clients.clone();
        self.root_prop32("_NET_CLIENT_LIST", AtomEnum::WINDOW, &list);
    }

    fn run(&self, program: &str, args: &[&str]) -> String {
        Command::new(program)
            .args(args)
            .env("DISPLAY", &self.display)
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    }

    fn command(&self) -> Command {
        let mut c = Command::new(bin());
        c.env("DISPLAY", &self.display)
            .env("NLY_FX", &self.root)
            .env(
                "NIRULAYOUT_NIRUCTL",
                std::env::var_os("NLY_NIRUCTL").unwrap_or_else(|| fixture().into_os_string()),
            )
            .env("XDG_CACHE_HOME", self.root.join("cache"))
            .env("NIRU_UI_SCALE", "1")
            .env("NIRULAYOUT_TIMING", "1");
        c
    }

    fn start(&mut self) -> String {
        let child = self
            .command()
            .stderr(fs::File::create(self.root.join("stderr")).unwrap())
            .spawn()
            .expect("nirulayout");
        self.app = Some(child);
        let start = Instant::now();
        loop {
            let w = self.run("xdotool", &["search", "--class", "nirulayout"]);
            if let Some(w) = w.lines().next() {
                // Mapped and painted.
                if self.stderr().contains("first frame") {
                    return w.to_string();
                }
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "no window: {}",
                self.stderr()
            );
            sleep(Duration::from_millis(30));
        }
    }

    fn stderr(&self) -> String {
        fs::read_to_string(self.root.join("stderr")).unwrap_or_default()
    }

    fn log(&self) -> Vec<String> {
        fs::read_to_string(self.root.join("argv.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn wait_log(&self, what: &str) {
        let start = Instant::now();
        while !self.log().iter().any(|l| l == what) {
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "never ran `{what}`: {:?}",
                self.log()
            );
            sleep(Duration::from_millis(30));
        }
    }

    fn key(&self, w: &str, keys: &[&str]) {
        let mut a = vec!["key", "--window", w, "--delay", "30"];
        a.extend_from_slice(keys);
        self.run("xdotool", &a);
        sleep(Duration::from_millis(200));
    }

    /// The window's pixels. The xwd header and colour map are left out: some
    /// xwd builds fill colour map entries a TrueColor window does not use
    /// with whatever memory held, so two shots of the same picture differ.
    fn shot(&self, w: &str) -> Vec<u8> {
        let out = Command::new("xwd")
            .args(["-silent", "-id", w])
            .env("DISPLAY", &self.display)
            .output()
            .expect("xwd")
            .stdout;
        let field = |i: usize| -> usize {
            out.get(i * 4..i * 4 + 4)
                .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
                .unwrap_or(0)
        };
        // header_size is field 0, ncolors field 19; each colour is 12 bytes.
        let start = field(0) + field(19) * 12;
        out.get(start..).unwrap_or(&[]).to_vec()
    }

    /// The window once it stops changing: two shots 100 ms apart agree (at
    /// most 3 s). A slow machine may still be painting after a fixed sleep.
    fn settled(&self, w: &str) -> Vec<u8> {
        let start = Instant::now();
        let mut last = self.shot(w);
        loop {
            sleep(Duration::from_millis(100));
            let now = self.shot(w);
            if now == last || start.elapsed() > Duration::from_secs(3) {
                return now;
            }
            last = now;
        }
    }

    fn event(&self, line: &str) {
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.root.join("events"))
            .unwrap();
        writeln!(f, "{line}").unwrap();
    }

    fn wait_exit(&mut self) -> bool {
        let start = Instant::now();
        let app = self.app.as_mut().unwrap();
        while start.elapsed() < Duration::from_secs(3) {
            if let Ok(Some(st)) = app.try_wait() {
                return st.success();
            }
            sleep(Duration::from_millis(30));
        }
        panic!("nirulayout did not exit");
    }

    fn first_frame_ms(&self) -> f64 {
        self.stderr()
            .lines()
            .find_map(|l| {
                l.split("first frame after ")
                    .nth(1)?
                    .trim_end_matches(" ms")
                    .parse()
                    .ok()
            })
            .expect("timing line")
    }
}

#[test]
#[ignore]
fn opens_on_the_focused_screen_as_a_floating_dialog_fast() {
    let mut s = Session::new();
    s.clients(4, 3);
    let w = s.start();
    let ms = s.first_frame_ms();
    eprintln!("first frame (no cache) after {ms:.1} ms");
    assert!(ms < 250.0, "slow start: {ms} ms");
    let ty = s.run("xprop", &["-id", &w, "_NET_WM_WINDOW_TYPE"]);
    assert!(ty.contains("_NET_WM_WINDOW_TYPE_DIALOG"), "{ty}");
    let geo = s.run("xdotool", &["getwindowgeometry", &w]);
    let pos = geo
        .lines()
        .find_map(|l| l.trim().strip_prefix("Position: "))
        .and_then(|p| p.split(' ').next())
        .and_then(|p| p.split_once(','))
        .map(|(x, y)| (x.parse::<i32>().unwrap(), y.parse::<i32>().unwrap()))
        .expect("position");
    assert!(pos.0 >= 1280, "not on the focused screen: {geo}");
    // The layout list is cached for the next start, which is faster.
    s.key(&w, &["Escape"]);
    assert!(s.wait_exit());
    assert!(s.root.join("cache/nirulayout/layouts.json").exists());
    let _ = fs::remove_file(s.root.join("stderr"));
    s.start();
    let warm = s.first_frame_ms();
    eprintln!("first frame (cached list) after {warm:.1} ms");
    assert!(warm < 250.0);
}

#[test]
#[ignore]
fn keys_and_clicks_run_the_contract_commands() {
    let mut s = Session::new();
    s.clients(3, 3);
    let w = s.start();
    s.wait_log("subscribe --events layout,workspace,window");
    s.key(&w, &["Right", "Right", "space"]);
    s.wait_log("layout set bstack");
    s.key(&w, &["plus"]);
    s.wait_log("layout ratio set +0.05");
    s.key(&w, &["minus"]);
    s.wait_log("layout ratio set -0.05");
    s.key(&w, &["i"]);
    s.wait_log("layout master set +1");
    s.key(&w, &["d"]);
    s.wait_log("layout master set -1");
    // Column widths only once the workspace scrolls.
    s.key(&w, &["1"]);
    assert!(!s.log().iter().any(|l| l.starts_with("layout scroll")));
    s.key(&w, &["End", "h", "space"]);
    s.wait_log("layout set scroll");
    s.key(&w, &["1"]);
    s.wait_log("layout scroll width 1/3");
    s.key(&w, &["w"]);
    s.wait_log("layout scroll width 1/2");
    // A click on the first card uses it.
    s.run(
        "xdotool",
        &["mousemove", "--window", &w, "100", "100", "click", "1"],
    );
    s.wait_log("layout set tile");
    // Enter uses the layout and closes.
    s.key(&w, &["Down", "Return"]);
    assert!(s.wait_exit());
    assert!(s.log().iter().any(|l| l.starts_with("layout set ")));
}

#[test]
#[ignore]
fn follows_the_event_stream_and_survives_its_end() {
    let mut s = Session::new();
    s.clients(2, 2);
    let w = s.start();
    s.wait_log("subscribe --events layout,workspace,window");
    let before = s.settled(&w);
    s.event(r#"{"event":"layout","monitor":1,"workspace":3,"layout":"monocle","master_ratio":0.7,"master_count":1,"scroll":null}"#);
    sleep(Duration::from_millis(400));
    let after = s.settled(&w);
    assert!(before != after, "a layout event changed nothing");
    // An event for another screen changes nothing.
    s.event(r#"{"event":"layout","monitor":0,"workspace":1,"layout":"grid","master_ratio":0.3,"master_count":3,"scroll":null}"#);
    sleep(Duration::from_millis(400));
    assert!(
        after == s.shot(&w),
        "an event for another screen changed the window"
    );
    // More windows on the workspace: the diagrams follow the X server.
    s.clients(3, 3);
    sleep(Duration::from_millis(400));
    assert!(after != s.shot(&w), "a new window changed nothing");
    // The stream ends (the window manager restarts): it is started again.
    let subs = |s: &Session| {
        s.log()
            .iter()
            .filter(|l| l.starts_with("subscribe"))
            .count()
    };
    assert_eq!(subs(&s), 1);
    Command::new("pkill")
        .args([
            "-f",
            &format!("tail -n 0 -f {}", s.root.join("events").display()),
        ])
        .status()
        .unwrap();
    let start = Instant::now();
    while subs(&s) < 2 {
        assert!(start.elapsed() < Duration::from_secs(3), "no reconnect");
        sleep(Duration::from_millis(50));
    }
    // Closing ends the stream too: no child is left behind.
    s.key(&w, &["Escape"]);
    assert!(s.wait_exit());
    sleep(Duration::from_millis(300));
    let left = Command::new("pgrep")
        .args([
            "-f",
            &format!("tail -n 0 -f {}", s.root.join("events").display()),
        ])
        .output()
        .unwrap();
    assert!(left.stdout.is_empty(), "the stream outlived the window");
}

#[test]
#[ignore]
fn a_second_start_closes_the_first_and_help_opens() {
    let mut s = Session::new();
    let w = s.start();
    let before = s.settled(&w);
    s.key(&w, &["F1"]);
    if before == s.settled(&w) {
        // The GitHub runner's Xvfb delivers no F1 to the window (seen on
        // ubuntu-latest, not on Debian or Arch); `?` opens the same help.
        eprintln!("F1 changed nothing here; trying ?");
        s.key(&w, &["question"]);
    }
    assert!(before != s.settled(&w), "help did not open");
    // Esc closes help first, the window stays.
    s.key(&w, &["Escape"]);
    assert!(s.app.as_mut().unwrap().try_wait().unwrap().is_none());
    let st = s.command().status().unwrap();
    assert!(st.success());
    assert!(s.wait_exit());
}

#[test]
#[ignore]
fn an_old_window_manager_gets_an_explanation_not_a_crash() {
    if std::env::var_os("NLY_NIRUCTL").is_some() {
        return;
    }
    let mut s = Session::new();
    fs::write(s.root.join("old"), "").unwrap();
    fs::write(s.root.join("nostream"), "").unwrap();
    let w = s.start();
    // The stream is asked for a few times, then no more.
    sleep(Duration::from_secs(12));
    let subs = s
        .log()
        .iter()
        .filter(|l| l.starts_with("subscribe"))
        .count();
    assert!((2..=6).contains(&subs), "{subs} subscribe runs");
    sleep(Duration::from_secs(2));
    assert_eq!(
        s.log()
            .iter()
            .filter(|l| l.starts_with("subscribe"))
            .count(),
        subs
    );
    let out = s.command().arg("--list").output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("could not list the layouts"));
    s.key(&w, &["Escape"]);
    assert!(s.wait_exit());
}
