//! Check for updates: asks GitHub for Mini Bar's latest release, and when it is newer, downloads its
//! SHA256SUMS and checks the release key's signature on them, then downloads the zip, checks it against
//! those sums, unpacks it, checks it is Mini Bar signed by the same certificate as this copy, then quits
//! and asks whether to install it. Install quits and lets a small script swap the app in place and open
//! it again; Later keeps the download and asks again at the next check.
//!
//! The network work runs on a background thread through /usr/bin/curl, so there is no HTTP library;
//! results come back to the main thread. Nothing about the user is sent: only the plain request.

use crate::delegate::{main_thread, start_timer};
use crate::{app, settings_ui};
use minibar_shared::update::{checksum_for, is_allowed_url, is_check_due, is_newer, is_release_signed, parse_release, signature_url, Release};
use minibar_shared::APP_VERSION;
use objc2::sel;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication};
use objc2_foundation::{NSBundle, NSDate, NSDateFormatter, NSString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/developedByAshu/mini-bar/releases/latest";
const ZIP_NAME: &str = "MiniBar-mac-arm64.zip";
const SUMS_NAME: &str = "SHA256SUMS.txt";
const APP_ID: &str = "com.developedbyashu.minibar";
const USER_AGENT: &str = "User-Agent: MiniBar-updater";
const CURL: &str = "/usr/bin/curl";
/// How often a running Mini Bar asks itself whether a scheduled check is due.
const TICK_SECONDS: f64 = 60.0 * 60.0;

/// Where an update stands, shown on the General page.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Idle,
    Checking,
    UpToDate,
    Downloading(String),
    Installing(String),
    /// Downloaded and checked, waiting for the person to say Install.
    Waiting(String),
    NoRelease,
    Failed(String),
}

static STATUS: Mutex<Status> = Mutex::new(Status::Idle);
/// An update put off with Later: its version and the checked new copy, offered again at the next check.
static WAITING: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);

fn status() -> Status {
    STATUS.lock().map(|status| status.clone()).unwrap_or(Status::Idle)
}

fn set_status(status: Status) {
    if let Ok(mut current) = STATUS.lock() {
        *current = status;
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0)
}

/// Returns a time as "28 Nov 15:20" in the Mac's own time zone.
fn local_time(seconds: u64) -> String {
    let date = NSDate::dateWithTimeIntervalSince1970(seconds as f64);
    let formatter = NSDateFormatter::new();
    formatter.setDateFormat(Some(&NSString::from_str("d MMM HH:mm")));
    formatter.stringFromDate(&date).to_string()
}

/// Returns the line shown under "Check for updates".
pub fn status_text() -> String {
    match status() {
        Status::Checking => "Checking...".to_string(),
        Status::Downloading(version) => format!("Downloading {version}..."),
        Status::Installing(version) => format!("Installing {version}, Mini Bar opens again in a moment"),
        Status::Waiting(version) => format!("Version {version} is ready, it asks again at the next check"),
        Status::UpToDate => format!("Up to date ({APP_VERSION})"),
        Status::NoRelease => format!("No release published yet ({APP_VERSION})"),
        Status::Failed(reason) => reason,
        Status::Idle => match app::settings().map(|settings| settings.last_update_check) {
            Some(last) if last > 0 => format!("Version {APP_VERSION}, last checked {}", local_time(last)),
            _ => format!("Version {APP_VERSION}, not checked yet"),
        },
    }
}

/// Returns true while a check, download or install is running.
pub fn is_busy() -> bool {
    matches!(status(), Status::Checking | Status::Downloading(_) | Status::Installing(_))
}

/// Runs the launch check when the schedule wants one, and starts the hourly look at the schedule.
pub fn on_launch() {
    // A finished update leaves its download behind; it is not needed once the new copy runs.
    let _ = std::fs::remove_dir_all(work_folder());
    start_timer(TICK_SECONDS, sel!(updateTick:), true);
    check_if_due(true);
}

/// The hourly look: runs a check when the schedule says one is due.
pub fn on_tick() {
    check_if_due(false);
}

fn check_if_due(is_launch: bool) {
    let Some(settings) = app::settings() else {
        return;
    };
    // Check mode runs never reach the network, so tests stay offline.
    if app::is_check_mode() && app::test_switch("MINIBAR_UPDATE_FEED").is_none() {
        return;
    }
    if is_check_due(settings.update_check, settings.last_update_check, now(), is_launch) {
        check_now();
    }
}

/// Looks for a new release now, and installs it when there is one.
pub fn check_now() {
    if is_busy() {
        return;
    }
    set_status(Status::Checking);
    settings_ui::refresh();
    std::thread::spawn(|| {
        let outcome = find_and_prepare();
        dispatch2::DispatchQueue::main().exec_async(move || finish(outcome));
    });
}

/// What the background work ended with.
enum Outcome {
    UpToDate,
    NoRelease,
    Failed(String),
    /// A checked, unpacked new copy ready to swap in.
    Ready { version: String, new_app: PathBuf },
}

fn work_folder() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join("Library/Caches/MiniBar/update")
}

/// The curl options every request starts with: no curlrc, https only (redirects too), quiet on success.
const CURL_BASE: [&str; 6] = ["-q", "--proto", "=https", "--proto-redir", "=https", "-fsSL"];

/// Runs curl and returns its output, or None when the request failed or the URL is not an allowed host.
fn fetch(url: &str) -> Option<Vec<u8>> {
    if !is_allowed_url(url) {
        return None;
    }
    let output = Command::new(CURL).args(CURL_BASE).args(["--max-time", "30", "-H", USER_AGENT, "-H", "Accept: application/vnd.github+json", "--", url]).output().ok()?;
    output.status.success().then_some(output.stdout)
}

fn download(url: &str, to: &Path) -> bool {
    is_allowed_url(url) && Command::new(CURL).args(CURL_BASE).args(["--max-time", "300", "-H", USER_AGENT, "-o"]).arg(to).args(["--", url]).status().is_ok_and(|status| status.success())
}

/// Returns a file's SHA-256 in lower case hex.
fn sha256_of(path: &Path) -> Option<String> {
    let output = Command::new("/usr/bin/shasum").args(["-a", "256"]).arg(path).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    text.split_whitespace().next().map(str::to_lowercase)
}

/// Reads a bundle's id from its Info.plist.
fn bundle_id_of(app_path: &Path) -> Option<String> {
    let plist = app_path.join("Contents/Info.plist");
    let output = Command::new("/usr/libexec/PlistBuddy").args(["-c", "Print :CFBundleIdentifier"]).arg(plist).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn find_and_prepare() -> Outcome {
    // Debug builds can point the check at another feed; it must still be an allowed GitHub host.
    let feed = app::test_switch("MINIBAR_UPDATE_FEED").unwrap_or_else(|| LATEST_RELEASE_URL.to_string());
    let Some(reply) = fetch(&feed) else {
        // GitHub answers 404 when no release is published, which curl reports as a failure too; a
        // second look tells the two apart.
        let is_reachable = is_allowed_url(&feed) && Command::new(CURL).args(["-q", "--proto", "=https", "--proto-redir", "=https", "-sS", "-o", "/dev/null", "--max-time", "15", "-H", USER_AGENT, "--", &feed]).status().is_ok_and(|status| status.success());
        return if is_reachable { Outcome::NoRelease } else { Outcome::Failed("Could not reach GitHub. It will try again later.".to_string()) };
    };
    let text = String::from_utf8_lossy(&reply);
    let Some(Release { tag, zip_url, sums_url }) = parse_release(&text, ZIP_NAME, SUMS_NAME) else {
        return Outcome::NoRelease;
    };
    if !is_newer(&tag, APP_VERSION) {
        return Outcome::UpToDate;
    }
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    // A copy put off with Later is offered again without a second download, if it still checks out.
    let waiting = WAITING.lock().ok().and_then(|waiting| waiting.clone());
    if let Some((waiting_version, new_app)) = waiting.filter(|(waiting_version, new_app)| *waiting_version == version && new_app.is_dir()) {
        if is_signed_like_this_copy(&new_app) {
            return Outcome::Ready { version: waiting_version, new_app };
        }
    }
    set_status(Status::Downloading(version.clone()));
    dispatch2::DispatchQueue::main().exec_async(settings_ui::refresh);
    match prepare(&version, &tag, &zip_url, &sums_url) {
        Ok(new_app) => Outcome::Ready { version, new_app },
        Err(reason) => Outcome::Failed(reason.to_string()),
    }
}

/// Returns an app's designated requirement as codesign prints it, or None when it is not signed.
fn designated_requirement(app_path: &Path) -> Option<String> {
    let output = Command::new("/usr/bin/codesign").args(["-d", "-r-"]).arg(app_path).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let requirement = text.lines().find_map(|line| line.strip_prefix("designated => "))?.trim().to_string();
    (output.status.success() && !requirement.is_empty()).then_some(requirement)
}

/// Returns true when the new copy's signature is whole and it is signed the same way as this copy: the
/// same designated requirement, and the new copy meets this copy's requirement.
fn is_signed_like_this_copy(new_app: &Path) -> bool {
    let is_valid = Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(new_app).status().is_ok_and(|status| status.success());
    let this_copy = PathBuf::from(NSBundle::mainBundle().bundlePath().to_string());
    let (Some(ours), Some(theirs)) = (designated_requirement(&this_copy), designated_requirement(new_app)) else {
        return false;
    };
    let meets_ours = Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(format!("-R={ours}")).arg(new_app).status().is_ok_and(|status| status.success());
    is_valid && ours == theirs && meets_ours
}

/// Downloads, checks and unpacks a release. Returns the new Mini Bar.app, ready to swap in.
fn prepare(version: &str, tag: &str, zip_url: &str, sums_url: &str) -> Result<PathBuf, &'static str> {
    let folder = work_folder().join(version);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).map_err(|_| "Could not make a folder for the download.")?;
    let zip = folder.join(ZIP_NAME);
    let sums = fetch(sums_url).ok_or("Could not download the checksum.")?;
    // A release without a good signature is skipped; the next check tries again.
    let signature = signature_url(tag).and_then(|url| fetch(&url)).ok_or("The update has no signature yet. It will try again later.")?;
    if !is_release_signed(&sums, &String::from_utf8_lossy(&signature)) {
        return Err("The update's signature did not check out, so it was not installed.");
    }
    let expected = checksum_for(&String::from_utf8_lossy(&sums), ZIP_NAME).ok_or("The release has no checksum for the app.")?;
    if !download(zip_url, &zip) {
        return Err("Could not download the update.");
    }
    if sha256_of(&zip).as_deref() != Some(expected.as_str()) {
        return Err("The download did not match its checksum, so it was not installed.");
    }
    let unpacked = folder.join("unpacked");
    let is_unzipped = Command::new("/usr/bin/ditto").args(["-x", "-k"]).arg(&zip).arg(&unpacked).status().is_ok_and(|status| status.success());
    let new_app = unpacked.join("MiniBar.app");
    if !is_unzipped || !new_app.is_dir() {
        return Err("The update could not be unpacked.");
    }
    if bundle_id_of(&new_app).as_deref() != Some(APP_ID) {
        return Err("The download is not Mini Bar, so it was not installed.");
    }
    if !is_signed_like_this_copy(&new_app) {
        return Err("The update is not signed like this copy of Mini Bar, so it was not installed.");
    }
    Ok(new_app)
}

/// Back on the main thread: records the check, and swaps in a ready update.
fn finish(outcome: Outcome) {
    if let Some(mut settings) = app::settings() {
        settings.last_update_check = now();
        app::apply_settings(settings.clone());
        settings_ui::on_settings_changed(settings);
    }
    match outcome {
        Outcome::UpToDate => set_status(Status::UpToDate),
        Outcome::NoRelease => set_status(Status::NoRelease),
        Outcome::Failed(reason) => set_status(Status::Failed(reason)),
        Outcome::Ready { version, new_app } => {
            if let Ok(mut waiting) = WAITING.lock() {
                *waiting = Some((version.clone(), new_app.clone()));
            }
            if !asks_to_install(&version) {
                set_status(Status::Waiting(version));
                settings_ui::refresh();
                return;
            }
            set_status(Status::Installing(version));
            settings_ui::refresh();
            if !swap_and_relaunch(&new_app) {
                set_status(Status::Failed("Could not start the install. Mini Bar was left as it was.".to_string()));
            }
        }
    }
    settings_ui::refresh();
}

/// Asks "Mini Bar <version> is ready. Install now?" and returns true for Install, false for Later.
fn asks_to_install(version: &str) -> bool {
    let marker = main_thread();
    NSApplication::sharedApplication(marker).activate();
    let alert = NSAlert::new(marker);
    alert.setMessageText(&NSString::from_str(&format!("Mini Bar {version} is ready. Install now?")));
    alert.setInformativeText(&NSString::from_str("Mini Bar quits, updates and opens again. Later asks again at the next check."));
    alert.addButtonWithTitle(&NSString::from_str("Install"));
    alert.addButtonWithTitle(&NSString::from_str("Later"));
    alert.runModal() == NSAlertFirstButtonReturn
}

/// Starts a script that waits for Mini Bar to quit, puts the new copy where this one is, and opens it;
/// then quits. If the move fails, the old copy is put back.
fn swap_and_relaunch(new_app: &Path) -> bool {
    let target = NSBundle::mainBundle().bundlePath().to_string();
    if !target.ends_with(".app") {
        return false;
    }
    let script = r#"pid="$1"; new="$2"; target="$3"
while kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
rm -rf "$target.old"
if mv "$target" "$target.old"; then
    if mv "$new" "$target"; then rm -rf "$target.old"; else mv "$target.old" "$target"; fi
fi
open "$target""#;
    let started = Command::new("/bin/sh").args(["-c", script, "minibar-update"]).arg(std::process::id().to_string()).arg(new_app).arg(&target).spawn().is_ok();
    if started {
        NSApplication::sharedApplication(main_thread()).terminate(None);
    }
    started
}
