//! A file opened from the file manager while Drift runs goes to the running Drift, as a tab
//! (#766). Windows starts a Drift for every file double-clicked; that one hands its file over
//! and ends before it makes a window. (macOS sends the running app an event instead: see
//! [`crate::queue_open`].)
//!
//! Each running Drift listens on a random localhost port and says where in a file of its own,
//! `open/drift-<pid>.json` in Drift's data folder, with a random token: only programs that can
//! read the user's files can hand it anything. It holds a lock beside that file for as long as
//! it runs, so one left by a Drift that crashed is known for what it is. The window used last
//! gets the file.
//!
//! The one line asked is `{"protocol": "drift-open-1", "token": "…", "open": "C:\\a.drift",
//! "until": …}` (when the asker will soon give up, in milliseconds since 1970), and the answer
//! `{"ok": true}` once Drift has taken the file to open. A Drift that doesn't take it in time
//! (closing, stuck, or with a question on the screen that isn't answered) has it taken off its
//! queue again, and the new one opens it in a window of its own. It asks another Drift only
//! after a quick refusal, so the wait is for one of them, however many run.
//!
//! Several files opened at once start as many Drifts together. They take turns
//! ([`take_turn`]), so with none running yet the first becomes the window the others find.

use std::fs::{File, TryLockError};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;
use serde_json::{Value, json};

use crate::agent::link::{random_token, write_private};
use crate::app::document::OPEN_QUEUE;

const PROTOCOL: &str = "drift-open-1";
/// How long the running Drift may take to come to the file (busy with a long edit, say).
const TAKE: Duration = Duration::from_secs(10);
/// How long it may take to come to the question at all.
const ASK: Duration = Duration::from_secs(8);
/// How long asking may have taken for another Drift to be asked after a refusal.
const NEXT: Duration = Duration::from_secs(3);
/// How long a Drift just started waits for others starting before it.
const TURN: Duration = Duration::from_secs(20);
/// The longest line read.
const LINE: u64 = 256 * 1024;

/// This process's end, while it listens.
static LISTENER: Mutex<Option<Listener>> = Mutex::new(None);
/// A file has been handed over: the window comes to the front for it.
static HANDED: AtomicBool = AtomicBool::new(false);
/// The window had the focus at the last frame.
static FOCUSED: AtomicBool = AtomicBool::new(false);

fn open_dir() -> Option<PathBuf> {
    Some(drift_platform::crash::data_dir()?.join("open"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn lock_file(path: &Path) -> std::io::Result<File> {
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

// ----- Starting ----------------------------------------------------------------------------

/// A turn at starting: other Drifts opened for a file wait until it is dropped.
pub struct Turn(#[expect(dead_code, reason = "held for its lock")] File);

/// Take a turn at starting, before [`send`]; let it go once [`listen`]ing. With `wait` (a
/// Drift opened for a file) after those before it, if they don't take too long.
pub fn take_turn(wait: bool) -> Option<Turn> {
    turn_in(&open_dir()?, if wait { TURN } else { Duration::ZERO })
}

fn turn_in(dir: &Path, wait: Duration) -> Option<Turn> {
    std::fs::create_dir_all(dir).ok()?;
    let file = lock_file(&dir.join("start.lock")).ok()?;
    let from = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Some(Turn(file)),
            Err(TryLockError::WouldBlock) if from.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(20));
            }
            // (Too long, or a folder where nothing can be locked.)
            Err(_) => return None,
        }
    }
}

/// Hand `path` to the running Drift used last. Whether one took it; if not, it is this one's
/// to open.
pub fn send(path: &Path) -> bool {
    open_dir().is_some_and(|dir| send_in(&dir, path, NEXT))
}

fn send_in(dir: &Path, path: &Path, next: Duration) -> bool {
    // (The other Drift may have been started in another folder.)
    let Ok(path) = std::path::absolute(path) else {
        return false;
    };
    let Some(path) = path.to_str().filter(|_| path.is_file()) else {
        return false;
    };
    let from = Instant::now();
    running(dir)
        .into_iter()
        .take_while(|_| from.elapsed() < next)
        .any(|(port, token)| ask(port, &token, path).unwrap_or(false))
}

/// The Drifts listening, by port and token, the one used last first. What one that has gone
/// left is cleared away.
fn running(dir: &Path) -> Vec<(u16, String)> {
    let mut found: Vec<(u64, u16, String)> = Vec::new();
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let file = file.path();
        if file.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let lock = file.with_extension("lock");
        if let Ok(held) = lock_file(&lock)
            && held.try_lock().is_ok()
        {
            let _ = std::fs::remove_file(&file);
            drop(held);
            let _ = std::fs::remove_file(&lock);
            continue;
        }
        let read = || -> Option<(u64, u16, String)> {
            let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).ok()?).ok()?;
            (v["protocol"] == PROTOCOL).then_some(())?;
            Some((
                v["active"].as_u64()?,
                u16::try_from(v["port"].as_u64()?).ok()?,
                v["token"].as_str()?.to_owned(),
            ))
        };
        found.extend(read());
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, p, t)| (p, t)).collect()
}

fn ask(port: u16, token: &str, path: &str) -> std::io::Result<bool> {
    let at = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&at, Duration::from_secs(1))?;
    // (Longer than the other end may take, so that it doesn't open it after this one has.)
    stream.set_read_timeout(Some(ASK + TAKE + Duration::from_secs(2)))?;
    let until = now_ms() + ASK.as_millis() as u64;
    let ask = json!({ "protocol": PROTOCOL, "token": token, "open": path, "until": until });
    // (In one write: a line end sent after it could wait for the line to be acknowledged.)
    stream.write_all(format!("{ask}\n").as_bytes())?;
    let mut line = String::new();
    BufReader::new(stream.take(LINE)).read_line(&mut line)?;
    let answer: Value = serde_json::from_str(&line).unwrap_or_default();
    Ok(answer["ok"] == true)
}

// ----- Running -----------------------------------------------------------------------------

/// A running Drift's end. Dropping it stops it.
struct Listener {
    file: PathBuf,
    /// Held (locked) for as long as it listens.
    lock: Option<File>,
    port: u16,
    token: String,
    stop: Arc<AtomicBool>,
}

/// Take files from Drifts started after this one, until [`stop`].
pub fn listen() {
    let started = open_dir()
        .ok_or_else(|| std::io::Error::other("no data folder"))
        .and_then(|dir| Listener::start(&dir, take));
    match started {
        Ok(l) => *LISTENER.lock().unwrap_or_else(PoisonError::into_inner) = Some(l),
        Err(e) => log::warn!("files opened while Drift runs will start another one: {e}"),
    }
}

/// Take no more files (the window has closed).
pub(crate) fn stop() {
    LISTENER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
}

/// Queue `path` for the window, and wait for it to be taken. Whether it was: if not in time,
/// it is off the queue again.
fn take(path: PathBuf) -> bool {
    HANDED.store(true, Ordering::Relaxed);
    crate::queue_open(path.clone());
    let taken = taken(&OPEN_QUEUE, &path, TAKE);
    if !taken {
        // (A window that was stuck doesn't come up later, over the one that opened it.)
        HANDED.store(false, Ordering::Relaxed);
    }
    taken
}

/// Whether `path` leaves `queue` in time; if not, it is taken off it.
fn taken(queue: &Mutex<Vec<PathBuf>>, path: &Path, within: Duration) -> bool {
    let from = Instant::now();
    loop {
        let mut waiting = queue.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(i) = waiting.iter().position(|p| p == path) else {
            return true;
        };
        if from.elapsed() >= within {
            waiting.remove(i);
            return false;
        }
        drop(waiting);
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Bring the window to the front: out of the taskbar, over the other windows, and in use. Windows
/// may refuse the focus to a program that isn't in use (Drift isn't: the file manager is), and
/// then leaves the window where it is, behind. Put above all others for a moment and let go, it
/// is in front of them all the same. (The focus is asked for first too: raising a maximized
/// window can make it look in use when it isn't, and then asking is skipped.)
fn come_forward(ctx: &egui::Context) {
    use egui::{ViewportCommand, WindowLevel};
    for command in [
        ViewportCommand::Minimized(false),
        ViewportCommand::Focus,
        ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop),
        ViewportCommand::WindowLevel(WindowLevel::Normal),
        ViewportCommand::Focus,
    ] {
        ctx.send_viewport_cmd(command);
    }
    ctx.request_repaint();
}

/// Each frame, covered or minimized too: come to the front for a file handed over (it opens
/// in the next frame that is drawn, and none is while the window is minimized), and note when
/// this window is the one in use.
pub(crate) fn tick(ctx: &egui::Context) {
    if HANDED.swap(false, Ordering::Relaxed) {
        come_forward(ctx);
    }
    let focused = ctx.input(|i| i.focused);
    if focused
        && !FOCUSED.swap(focused, Ordering::Relaxed)
        && let Some(l) = &*LISTENER.lock().unwrap_or_else(PoisonError::into_inner)
    {
        let _ = l.write_file();
    }
    FOCUSED.store(focused, Ordering::Relaxed);
}

impl Listener {
    /// Listen, and leave word of it in `dir`. `take` is given each file handed over, and
    /// says whether it was taken.
    fn start(dir: &Path, take: impl Fn(PathBuf) -> bool + Send + 'static) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        let name = format!("drift-{}", std::process::id());
        let lock = lock_file(&dir.join(format!("{name}.lock")))?;
        lock.try_lock().map_err(std::io::Error::other)?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let this = Self {
            file: dir.join(format!("{name}.json")),
            lock: Some(lock),
            port: listener.local_addr()?.port(),
            token: random_token(),
            stop: Arc::default(),
        };
        let (stop, token) = (this.stop.clone(), this.token.clone());
        std::thread::Builder::new()
            .name("drift-open".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    match stream {
                        Ok(s) => {
                            let _ = answer(s, &token, &take);
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })?;
        this.write_file()?;
        Ok(this)
    }

    /// Say where it listens, and that its window is the one in use now.
    fn write_file(&self) -> std::io::Result<()> {
        let info = json!({
            "protocol": PROTOCOL,
            "port": self.port,
            "token": self.token,
            "active": now_ms(),
        });
        write_private(&self.file, &info.to_string())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
        drop(self.lock.take());
        let _ = std::fs::remove_file(self.file.with_extension("lock"));
        self.stop.store(true, Ordering::Relaxed);
        // (Wakes the thread from its wait for a connection, to see that.)
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let _ = TcpStream::connect_timeout(&at, Duration::from_millis(200));
    }
}

fn answer(stream: TcpStream, token: &str, take: &impl Fn(PathBuf) -> bool) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut writer = stream.try_clone()?;
    let mut line = String::new();
    BufReader::new(stream.take(LINE)).read_line(&mut line)?;
    let asked: Value = serde_json::from_str(&line).unwrap_or_default();
    let ok = asked["protocol"] == PROTOCOL
        && asked["token"] == token
        && asked["open"]
            .as_str()
            .map(PathBuf::from)
            // (It may not see what the other does: a drive mapped for one started as
            // administrator, say. A network folder may keep it waiting for the answer.)
            .is_some_and(|p| {
                p.is_absolute()
                    && p.is_file()
                    && asked["until"].as_u64().is_some_and(|t| now_ms() <= t)
                    && take(p)
            });
    writer.write_all(format!("{}\n", json!({ "ok": ok })).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// An empty folder, and a drawing's file in it.
    fn folder(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("drift-open-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("plän 1.drift");
        std::fs::write(&file, "{}").unwrap();
        (dir.join("open"), file)
    }

    /// The files of listening Drifts in `dir`: two each.
    fn listening(dir: &Path) -> usize {
        std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|f| f.file_name().to_string_lossy().starts_with("drift-"))
            .count()
    }

    #[test]
    fn a_file_goes_to_the_running_drift_until_it_stops() {
        let (dir, file) = folder("goes");
        assert!(!send_in(&dir, &file, NEXT), "none runs");
        let (got, files) = mpsc::channel();
        let l = Listener::start(&dir, move |p| got.send(p).is_ok()).unwrap();
        assert!(send_in(&dir, &file, NEXT));
        assert_eq!(files.try_recv().unwrap(), file);
        assert!(!send_in(&dir, &file.with_file_name("gone.drift"), NEXT));
        assert!(files.try_recv().is_err(), "a file that isn't there");
        drop(l);
        assert_eq!(listening(&dir), 0);
        assert!(!send_in(&dir, &file, NEXT));
    }

    #[test]
    fn one_not_taken_is_the_new_drifts_to_open() {
        let (dir, file) = folder("refused");
        let _l = Listener::start(&dir, |_| false).unwrap();
        assert!(!send_in(&dir, &file, NEXT));
    }

    /// Two Drifts run, and the one used last holds the file for a while and doesn't take it:
    /// the other isn't waited for too. After a quick refusal it is asked.
    #[test]
    fn one_that_waits_is_the_only_one_waited_for() {
        let (dir, file) = folder("one-wait");
        let (other, _) = folder("one-wait-other");
        let slow = Duration::from_millis(300);
        let _last = Listener::start(&dir, move |_| {
            std::thread::sleep(slow);
            false
        })
        .unwrap();
        // (One process has one address file in a folder: the other's is copied in.)
        let (got, files) = mpsc::channel();
        let o = Listener::start(&other, move |p| got.send(p).is_ok()).unwrap();
        let held = lock_file(&dir.join("drift-0.lock")).unwrap();
        held.try_lock().unwrap();
        let info = json!({
            "protocol": PROTOCOL, "port": o.port, "token": o.token, "active": 0,
        });
        std::fs::write(dir.join("drift-0.json"), info.to_string()).unwrap();
        assert!(!send_in(&dir, &file, Duration::from_millis(100)));
        assert!(files.try_recv().is_err());
        assert!(send_in(&dir, &file, Duration::from_secs(60)));
        assert_eq!(files.try_recv().unwrap(), file);
    }

    #[test]
    fn only_the_token_opens_a_file() {
        let (dir, file) = folder("token");
        let (got, files) = mpsc::channel();
        let l = Listener::start(&dir, move |p| got.send(p).is_ok()).unwrap();
        assert!(!ask(l.port, "guess", file.to_str().unwrap()).unwrap());
        assert!(files.try_recv().is_err());
    }

    #[test]
    fn what_a_crashed_drift_left_is_passed_over_and_cleared() {
        let (dir, file) = folder("crashed");
        let (got, files) = mpsc::channel();
        let _l = Listener::start(&dir, move |p| got.send(p).is_ok()).unwrap();
        // Used later than the running one, but nothing holds its lock.
        let left = json!({
            "protocol": PROTOCOL, "port": 9, "token": "x", "active": u64::MAX,
        });
        std::fs::write(dir.join("drift-0.json"), left.to_string()).unwrap();
        assert!(send_in(&dir, &file, NEXT));
        assert_eq!(files.try_recv().unwrap(), file);
        assert_eq!(listening(&dir), 2);
    }

    /// Over the other windows before it asks for the focus, which may be refused, and not left
    /// there.
    #[test]
    fn the_window_comes_over_the_others_without_staying_there() {
        use egui::{ViewportCommand, WindowLevel};
        let ctx = egui::Context::default();
        // (As for a minimized window, which isn't drawn.)
        let out = ctx.run_logic(&egui::RawInput::default(), come_forward);
        assert_eq!(
            out.viewport_commands[&egui::ViewportId::ROOT],
            [
                ViewportCommand::Minimized(false),
                ViewportCommand::Focus,
                ViewportCommand::WindowLevel(WindowLevel::AlwaysOnTop),
                ViewportCommand::WindowLevel(WindowLevel::Normal),
                ViewportCommand::Focus,
            ]
        );
    }

    #[test]
    fn drifts_started_together_take_turns() {
        let (dir, _) = folder("turns");
        let first = turn_in(&dir, Duration::ZERO).unwrap();
        assert!(turn_in(&dir, Duration::from_millis(50)).is_none());
        let (got, turns) = mpsc::channel();
        let next = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                let turn = turn_in(&dir, Duration::from_secs(20));
                got.send(turn.is_some()).unwrap();
            })
        };
        let early = turns.recv_timeout(Duration::from_millis(200));
        assert!(early.is_err(), "it waits while the first has its turn");
        drop(first);
        assert!(turns.recv().unwrap());
        next.join().unwrap();
    }

    #[test]
    fn a_question_come_to_late_or_a_file_not_seen_is_refused() {
        let (dir, file) = folder("late");
        let (got, files) = mpsc::channel();
        let l = Listener::start(&dir, move |p| got.send(p).is_ok()).unwrap();
        let ask = |path: &Path, until: u64| -> bool {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, l.port)).unwrap();
            let ask =
                json!({ "protocol": PROTOCOL, "token": l.token, "open": path, "until": until });
            writeln!(s, "{ask}").unwrap();
            let mut line = String::new();
            BufReader::new(s).read_line(&mut line).unwrap();
            line.contains("true")
        };
        assert!(!ask(&file, now_ms() - 1));
        assert!(!ask(&file.with_file_name("gone.drift"), u64::MAX));
        assert!(files.try_recv().is_err());
        assert!(ask(&file, u64::MAX));
    }

    /// A file the window doesn't come to in time is off the queue: it won't open twice.
    #[test]
    fn a_file_left_waiting_is_taken_back() {
        let (_, file) = folder("waiting");
        let queue = Mutex::new(vec![file.clone()]);
        assert!(!taken(&queue, &file, Duration::ZERO));
        assert!(queue.lock().unwrap().is_empty());
        assert!(taken(&queue, &file, Duration::ZERO), "the window took it");
    }
}
