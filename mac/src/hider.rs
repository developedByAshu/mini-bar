//! The app's side of hiding: starts the helper (see `helper_main.rs`) and sends it orders.

use minibar_shared::rules::is_plain_bundle_id;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

/// Where the helper sits inside Mini Bar.app.
const HELPER_PATH: &str = "../Helpers/MiniBarHelper.app/Contents/MacOS/MiniBarHelper";
/// How long quitting waits for the helper to end the hide and exit before it is killed.
const HELPER_EXIT_WAIT: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Hider {
    child: Option<(Child, ChildStdin)>,
    /// The last order sent, so the same one is not sent twice.
    last: Option<String>,
}

fn helper_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join(HELPER_PATH);
    path.exists().then_some(path)
}

impl Hider {
    /// Returns true when the helper ships inside this copy of the app.
    pub fn is_installed() -> bool {
        helper_path().is_some()
    }

    fn start(&mut self) -> Option<&mut ChildStdin> {
        let alive = self.child.as_mut().is_some_and(|(child, _)| matches!(child.try_wait(), Ok(None)));
        if !alive {
            let mut child = Command::new(helper_path()?).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().ok()?;
            let stdin = child.stdin.take()?;
            self.child = Some((child, stdin));
            self.last = None;
        }
        self.child.as_mut().map(|(_, stdin)| stdin)
    }

    fn send(&mut self, order: String) {
        if self.last.as_deref() == Some(order.as_str()) {
            return;
        }
        let sent = self.start().is_some_and(|stdin| writeln!(stdin, "{order}").and_then(|()| stdin.flush()).is_ok());
        if sent {
            self.last = Some(order);
        } else {
            // The helper died: reap it, so it does not stay behind as a zombie, and start a fresh one next time.
            if let Some((mut child, stdin)) = self.child.take() {
                drop(stdin);
                let _ = child.kill();
                let _ = child.wait();
            }
            self.last = None;
        }
    }

    /// Hides every app's icons except the allowed ones, or shows everything when `allowed` is None.
    pub fn apply(&mut self, allowed: Option<Vec<String>>) {
        match allowed {
            // Only plain ids go down the pipe, so a stray comma, space or new line cannot change the order.
            Some(ids) => self.send(format!("hide {}", ids.into_iter().filter(|id| is_plain_bundle_id(id)).collect::<Vec<_>>().join(","))),
            // Nothing to hide: only tell a running helper, never start one for it.
            None if self.child.is_some() => self.send("show".to_string()),
            None => {}
        }
    }
}

impl Drop for Hider {
    /// Closing the pipe makes the helper end the hide and exit. A helper that has not exited within
    /// `HELPER_EXIT_WAIT` is killed, so a stuck one cannot hold Mini Bar open; its hide ends with it.
    fn drop(&mut self) {
        if let Some((mut child, stdin)) = self.child.take() {
            drop(stdin);
            let started = Instant::now();
            while matches!(child.try_wait(), Ok(None)) {
                if started.elapsed() >= HELPER_EXIT_WAIT {
                    let _ = child.kill();
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.wait();
        }
    }
}
