//! Talking to NIRUWM through `niructl`: the layout list, the event stream
//! and the commands. Every call runs off the window's thread; results come
//! back through a queue and the shell's waker, so the window never waits on
//! a child process and never polls.
use serde::Deserialize;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The `niructl` to run: `NIRULAYOUT_NIRUCTL` (tests use a stand-in), else
/// the one on PATH.
pub fn niructl() -> String {
    std::env::var("NIRULAYOUT_NIRUCTL")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "niructl".into())
}

/// One entry of `niructl layouts --json`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, serde::Serialize)]
pub struct LayoutInfo {
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub description: String,
}

impl LayoutInfo {
    /// The label, or the name when NIRUWM gave none.
    pub fn title(&self) -> &str {
        if self.label.trim().is_empty() {
            &self.name
        } else {
            &self.label
        }
    }
}

pub fn parse_layouts(text: &str) -> Result<Vec<LayoutInfo>, String> {
    let list: Vec<LayoutInfo> =
        serde_json::from_str(text.trim()).map_err(|e| format!("unexpected answer: {e}"))?;
    let list: Vec<LayoutInfo> = list
        .into_iter()
        .filter(|l| !l.name.trim().is_empty())
        .collect();
    if list.is_empty() {
        return Err("the window manager listed no layouts".into());
    }
    Ok(list)
}

/// Run `niructl ARGS` and return its standard output, or why it failed.
pub fn run(args: &[&str]) -> Result<String, String> {
    let out = Command::new(niructl())
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => {
                "niructl was not found (is NIRUWM installed?)".to_string()
            }
            _ => format!("could not start niructl: {e}"),
        })?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("niructl failed");
    Err(line.trim_start_matches("niructl: ").to_string())
}

/// `niructl layouts --json`, parsed.
pub fn layouts() -> Result<Vec<LayoutInfo>, String> {
    let text = run(&["layouts", "--json"])?;
    parse_layouts(&text).map_err(|e| {
        if text.trim_start().starts_with('[') {
            e
        } else {
            "this NIRUWM is too old: it has no `niructl layouts --json`".into()
        }
    })
}

fn cache_file() -> std::path::PathBuf {
    nirukit::app::cache_dir().join("layouts.json")
}

/// The list the last start saw, so the first frame needs no child process.
pub fn cached_layouts() -> Option<Vec<LayoutInfo>> {
    parse_layouts(&std::fs::read_to_string(cache_file()).ok()?).ok()
}

pub fn store_layouts(list: &[LayoutInfo]) {
    if let Ok(text) = serde_json::to_string(list) {
        let _ = nirukit::app::write_atomic(&cache_file(), text.as_bytes());
    }
}

/// One monitor of the `hello` snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct MonitorState {
    pub index: usize,
    pub name: String,
    pub workspace: i64,
    pub layout: String,
    pub ratio: Option<f32>,
    pub masters: Option<usize>,
    pub column: Option<String>,
}

/// What the window learns from NIRUWM.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Hello(Vec<MonitorState>),
    Workspace {
        monitor: usize,
        workspace: i64,
        layout: String,
    },
    Layout {
        monitor: usize,
        workspace: i64,
        layout: String,
        ratio: Option<f32>,
        masters: Option<usize>,
        column: Option<String>,
    },
    /// A window opened, closed or moved: the count may have changed.
    Window,
    /// `niructl layouts --json` answered.
    Layouts(Result<Vec<LayoutInfo>, String>),
    /// A command failed: what it was, and why.
    Failed(String, String),
    /// The event stream ended (the window manager restarts); it is started
    /// again with a backoff.
    Lost,
}

fn monitor_of(v: &Value) -> Option<usize> {
    v.get("monitor")?.as_u64().map(|m| m as usize)
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn ratio(v: &Value) -> Option<f32> {
    v.get("master_ratio")?.as_f64().map(|r| r as f32)
}

fn masters(v: &Value) -> Option<usize> {
    v.get("master_count")?.as_u64().map(|m| m as usize)
}

fn column(v: &Value) -> Option<String> {
    v.get("scroll")?
        .get("column_width")?
        .as_str()
        .map(str::to_string)
}

/// One line of `niructl subscribe`, or None for events this window does
/// not use (and lines it cannot read).
pub fn parse_event(line: &str) -> Option<Event> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    match v.get("event")?.as_str()? {
        "hello" => {
            let mons = v.get("state")?.get("monitors")?.as_array()?;
            Some(Event::Hello(
                mons.iter()
                    .enumerate()
                    .map(|(i, m)| MonitorState {
                        index: m
                            .get("index")
                            .and_then(Value::as_u64)
                            .map(|x| x as usize)
                            .unwrap_or(i),
                        name: text(m, "name"),
                        workspace: m.get("workspace").and_then(Value::as_i64).unwrap_or(-1),
                        layout: text(m, "layout"),
                        ratio: ratio(m),
                        masters: masters(m),
                        column: column(m),
                    })
                    .collect(),
            ))
        }
        "workspace" => Some(Event::Workspace {
            monitor: monitor_of(&v)?,
            workspace: v.get("workspace").and_then(Value::as_i64).unwrap_or(-1),
            layout: text(&v, "layout"),
        }),
        "layout" => Some(Event::Layout {
            monitor: monitor_of(&v)?,
            workspace: v.get("workspace").and_then(Value::as_i64).unwrap_or(-1),
            layout: text(&v, "layout"),
            ratio: ratio(&v),
            masters: masters(&v),
            column: column(&v),
        }),
        "window" => match v.get("change").and_then(Value::as_str) {
            Some("title") | Some("urgent") | Some("focus") => None,
            _ => Some(Event::Window),
        },
        _ => None,
    }
}

/// Stream runs in a row without one event before the window stops asking.
pub const MAX_EMPTY_RUNS: u32 = 6;

/// The queue between the worker threads and the window.
#[derive(Clone)]
pub struct Feed {
    queue: Arc<Mutex<VecDeque<Event>>>,
    wake: nirukit::shell::Waker,
    stream_pid: Arc<AtomicI32>,
    stop: Arc<AtomicBool>,
}

impl Feed {
    pub fn new(wake: nirukit::shell::Waker) -> Self {
        Feed {
            queue: Arc::new(Mutex::new(VecDeque::new())),
            wake,
            stream_pid: Arc::new(AtomicI32::new(0)),
            stop: Arc::new(AtomicBool::new(false)),
        }
    }

    fn push(&self, e: Event) {
        if let Ok(mut q) = self.queue.lock() {
            q.push_back(e);
        }
        self.wake.wake();
    }

    pub fn drain(&self) -> Vec<Event> {
        self.queue
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    /// Ask for the layout list in the background.
    pub fn fetch_layouts(&self) {
        let me = self.clone();
        std::thread::spawn(move || me.push(Event::Layouts(layouts())));
    }

    /// Run a `niructl` command in the background; `what` names it in an
    /// error ("use the layout").
    pub fn command(&self, what: &str, args: Vec<String>) {
        let me = self.clone();
        let what = what.to_string();
        std::thread::spawn(move || {
            let a: Vec<&str> = args.iter().map(String::as_str).collect();
            if let Err(e) = run(&a) {
                me.push(Event::Failed(what, e));
            }
        });
    }

    /// Follow `niructl subscribe` until [`Feed::stop`]: started again after
    /// it ends, with a backoff of 0.25 s doubling to 5 s (reset once a
    /// stream delivered events), so a `restart-wm` is followed; given up
    /// after [`MAX_EMPTY_RUNS`] runs in a row that delivered nothing.
    pub fn follow(&self) {
        let me = self.clone();
        std::thread::spawn(move || {
            let mut backoff = Duration::from_millis(250);
            let mut empty = 0;
            while !me.stop.load(Ordering::Relaxed) {
                let got = me.stream_once();
                if me.stop.load(Ordering::Relaxed) {
                    break;
                }
                me.push(Event::Lost);
                if got {
                    backoff = Duration::from_millis(250);
                    empty = 0;
                } else {
                    empty += 1;
                }
                // A NIRUWM without the stream (or no niructl) never answers:
                // stop asking after about ten seconds; the X server still
                // tells the window about windows, workspaces and layouts.
                if empty >= MAX_EMPTY_RUNS {
                    break;
                }
                std::thread::sleep(backoff);
                backoff = (backoff * 2).min(Duration::from_secs(5));
            }
        });
    }

    /// One run of the stream; true when it delivered anything.
    fn stream_once(&self) -> bool {
        let mut cmd = Command::new(niructl());
        cmd.args(["subscribe", "--events", "layout,workspace,window"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // The stream ends with this process, however it ends.
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let Ok(mut child) = cmd.spawn() else {
            return false;
        };
        self.stream_pid.store(child.id() as i32, Ordering::Relaxed);
        let mut got = false;
        if let Some(out) = child.stdout.take() {
            for line in BufReader::new(out).lines() {
                let Ok(line) = line else { break };
                if let Some(e) = parse_event(&line) {
                    got = true;
                    self.push(e);
                }
            }
        }
        self.stream_pid.store(0, Ordering::Relaxed);
        let _ = child.kill();
        let _ = child.wait();
        got
    }

    /// End the stream (the window closes).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let pid = self.stream_pid.load(Ordering::Relaxed);
        if pid > 0 {
            unsafe { libc::kill(pid, libc::SIGTERM) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_parse_and_tolerate_missing_fields() {
        let l = parse_layouts(
            r#"[{"name":"tile","label":"Tile","key":"Super+T","icon":"x","description":"Master left"},
                {"name":"scroll"},{"name":""}]"#,
        )
        .unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].title(), "Tile");
        assert_eq!(l[1].title(), "scroll");
        assert!(parse_layouts("[]").is_err());
        assert!(parse_layouts("tile - master left").is_err());
    }

    #[test]
    fn events_parse() {
        let hello = r#"{"event":"hello","version":1,"state":{"monitors":[{"index":0,"name":"DP-1","workspace":3,"layout":"tile","master_ratio":0.55,"master_count":1}],"focused":"0x2a00007","mode":{}}}"#;
        match parse_event(hello) {
            Some(Event::Hello(m)) => {
                assert_eq!(m.len(), 1);
                assert_eq!(m[0].layout, "tile");
                assert_eq!(m[0].ratio, Some(0.55));
                assert_eq!(m[0].masters, Some(1));
                assert_eq!(m[0].workspace, 3);
            }
            other => panic!("{other:?}"),
        }
        let layout = r#"{"event":"layout","monitor":1,"workspace":3,"layout":"scroll","master_ratio":0.6,"master_count":2,"scroll":{"column_width":"1/3"}}"#;
        assert_eq!(
            parse_event(layout),
            Some(Event::Layout {
                monitor: 1,
                workspace: 3,
                layout: "scroll".into(),
                ratio: Some(0.6),
                masters: Some(2),
                column: Some("1/3".into()),
            })
        );
        let tile = r#"{"event":"layout","monitor":0,"workspace":1,"layout":"tile","master_ratio":0.5,"master_count":1,"scroll":null}"#;
        assert!(matches!(
            parse_event(tile),
            Some(Event::Layout { column: None, .. })
        ));
        assert_eq!(
            parse_event(r#"{"event":"workspace","monitor":0,"workspace":2,"layout":"monocle"}"#),
            Some(Event::Workspace {
                monitor: 0,
                workspace: 2,
                layout: "monocle".into()
            })
        );
        assert_eq!(
            parse_event(
                r#"{"event":"window","change":"new","id":"0x1","monitor":0,"workspace":2}"#
            ),
            Some(Event::Window)
        );
        assert_eq!(
            parse_event(r#"{"event":"window","change":"title","id":"0x1"}"#),
            None
        );
        assert_eq!(
            parse_event(r#"{"event":"mark","mark":"a","id":null}"#),
            None
        );
        assert_eq!(parse_event("not json"), None);
        // The older stream names monitors, not indexes: ignored, not wrong.
        assert_eq!(
            parse_event(r#"{"event":"workspace","monitor":"DP-1","workspace":2}"#),
            None
        );
    }
}
