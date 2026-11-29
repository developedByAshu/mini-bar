//! Watches whether any app is using a camera or a microphone, so the hide can step aside while one is.
//!
//! macOS 27 shows Control Centre's in use indicator (the camera, microphone and screen recording
//! icon) only while no hide is on: MenuBarAgent drops it for any live hide, whatever the allow list
//! holds (measured by Ice on macOS 27.0, and seen with Mini Bar on 27.2). So while a camera or a
//! microphone runs, Mini Bar ends the hide and every icon is back, the indicator first among them.
//!
//! Both are read from the device and process states CoreMediaIO and CoreAudio publish: nothing is
//! opened, nothing is recorded and no permission is needed. Changes arrive as notices, so nothing is
//! polled and an idle Mac costs nothing.

use block2::RcBlock;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::c_void;

/// The address of one property: an AudioObjectPropertyAddress, laid out as CMIOObjectPropertyAddress too.
#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// kAudioObjectSystemObject and kCMIOObjectSystemObject.
const SYSTEM_OBJECT: u32 = 1;
/// kAudioObjectPropertyScopeGlobal and kCMIOObjectPropertyScopeGlobal.
const SCOPE_GLOBAL: u32 = four_cc(b"glob");
/// kAudioObjectPropertyElementMain and kCMIOObjectPropertyElementMain.
const ELEMENT_MAIN: u32 = 0;
/// kAudioHardwarePropertyProcessObjectList: every process doing audio.
const AUDIO_PROCESSES: u32 = four_cc(b"prs#");
/// kAudioProcessPropertyIsRunningInput: that process is recording from a microphone.
const PROCESS_RUNS_INPUT: u32 = four_cc(b"piri");
/// kCMIOHardwarePropertyDevices: every camera.
const CAMERAS: u32 = four_cc(b"dev#");
/// kCMIODevicePropertyDeviceIsRunningSomewhere: some app is using that camera.
const CAMERA_RUNS: u32 = four_cc(b"gone");

type Listener = block2::Block<dyn Fn(u32, *const c_void)>;
/// The listener block, kept alive here, and what it reports to.
type Registered = (RcBlock<dyn Fn(u32, *const c_void)>, fn());

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyDataSize(object: u32, address: *const PropertyAddress, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> i32;
    fn AudioObjectGetPropertyData(object: u32, address: *const PropertyAddress, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    fn AudioObjectAddPropertyListenerBlock(object: u32, address: *const PropertyAddress, queue: *const c_void, listener: &Listener) -> i32;
}

#[link(name = "CoreMediaIO", kind = "framework")]
extern "C" {
    fn CMIOObjectGetPropertyDataSize(object: u32, address: *const PropertyAddress, qualifier_size: u32, qualifier: *const c_void, size: *mut u32) -> i32;
    fn CMIOObjectGetPropertyData(object: u32, address: *const PropertyAddress, qualifier_size: u32, qualifier: *const c_void, size: u32, used: *mut u32, data: *mut c_void) -> i32;
    fn CMIOObjectAddPropertyListenerBlock(object: u32, address: *const PropertyAddress, queue: *const c_void, listener: &Listener) -> i32;
}

/// Which framework an object belongs to.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Audio,
    Camera,
}

thread_local! {
    /// The one listener, registered on every object watched, and what it calls on a change.
    static LISTENER: RefCell<Option<Registered>> = const { RefCell::new(None) };
    /// The objects a listener is on already, so none is added twice.
    static WATCHED: RefCell<BTreeSet<(Kind, u32)>> = const { RefCell::new(BTreeSet::new()) };
}

fn address(selector: u32) -> PropertyAddress {
    PropertyAddress { selector, scope: SCOPE_GLOBAL, element: ELEMENT_MAIN }
}

/// Reads a list of object ids, or an empty list when it cannot be read.
fn object_list(kind: Kind, selector: u32) -> Vec<u32> {
    let address = address(selector);
    let mut size = 0_u32;
    // SAFETY: the address is valid for the call; the size is written by the framework.
    let sized = unsafe {
        match kind {
            Kind::Audio => AudioObjectGetPropertyDataSize(SYSTEM_OBJECT, &address, 0, std::ptr::null(), &mut size),
            Kind::Camera => CMIOObjectGetPropertyDataSize(SYSTEM_OBJECT, &address, 0, std::ptr::null(), &mut size),
        }
    };
    if sized != 0 || size == 0 {
        return Vec::new();
    }
    let mut ids = vec![0_u32; size as usize / std::mem::size_of::<u32>()];
    let mut used = size;
    // SAFETY: `ids` holds `size` bytes; the framework writes at most that many and reports how many.
    let read = unsafe {
        match kind {
            Kind::Audio => AudioObjectGetPropertyData(SYSTEM_OBJECT, &address, 0, std::ptr::null(), &mut used, ids.as_mut_ptr().cast()),
            Kind::Camera => CMIOObjectGetPropertyData(SYSTEM_OBJECT, &address, 0, std::ptr::null(), size, &mut used, ids.as_mut_ptr().cast()),
        }
    };
    if read != 0 {
        return Vec::new();
    }
    ids.truncate(used as usize / std::mem::size_of::<u32>());
    ids
}

/// Reads a yes or no property of one object; false when it cannot be read.
fn flag(kind: Kind, object: u32, selector: u32) -> bool {
    let address = address(selector);
    let mut value = 0_u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let mut used = 0_u32;
    // SAFETY: `value` holds the four bytes the property has.
    let read = unsafe {
        match kind {
            Kind::Audio => AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, (&raw mut value).cast()),
            Kind::Camera => CMIOObjectGetPropertyData(object, &address, 0, std::ptr::null(), size, &mut used, (&raw mut value).cast()),
        }
    };
    read == 0 && value != 0
}

/// Returns true while any app uses a camera or records from a microphone.
pub fn is_capture_in_use() -> bool {
    object_list(Kind::Camera, CAMERAS).into_iter().any(|camera| flag(Kind::Camera, camera, CAMERA_RUNS))
        || object_list(Kind::Audio, AUDIO_PROCESSES).into_iter().any(|process| flag(Kind::Audio, process, PROCESS_RUNS_INPUT))
}

/// Puts the listener on one property of one object, once.
fn listen(kind: Kind, object: u32, selector: u32) {
    if !WATCHED.with(|watched| watched.borrow_mut().insert((kind, object))) {
        return;
    }
    LISTENER.with(|cell| {
        if let Some((listener, _)) = cell.borrow().as_ref() {
            let address = address(selector);
            let queue: *const c_void = (dispatch2::DispatchQueue::main() as *const dispatch2::DispatchQueue).cast();
            // SAFETY: the address is read during the call; the framework copies the block and calls it on
            // the main queue, which lives for the whole app.
            unsafe {
                match kind {
                    Kind::Audio => AudioObjectAddPropertyListenerBlock(object, &address, queue, listener),
                    Kind::Camera => CMIOObjectAddPropertyListenerBlock(object, &address, queue, listener),
                };
            }
        }
    });
}

/// Watches the camera and microphone users that exist now: the lists themselves (as cameras are plugged
/// in and apps start audio) and each camera and audio process in them.
/// Objects that are gone are forgotten, so the list never grows past what exists.
fn watch_current() {
    listen(Kind::Camera, SYSTEM_OBJECT, CAMERAS);
    listen(Kind::Audio, SYSTEM_OBJECT, AUDIO_PROCESSES);
    let cameras: Vec<u32> = object_list(Kind::Camera, CAMERAS).into_iter().filter(|id| *id != SYSTEM_OBJECT).collect();
    let processes: Vec<u32> = object_list(Kind::Audio, AUDIO_PROCESSES).into_iter().filter(|id| *id != SYSTEM_OBJECT).collect();
    WATCHED.with(|watched| {
        watched.borrow_mut().retain(|(kind, id)| {
            *id == SYSTEM_OBJECT
                || match kind {
                    Kind::Camera => cameras.contains(id),
                    Kind::Audio => processes.contains(id),
                }
        });
    });
    cameras.into_iter().for_each(|camera| listen(Kind::Camera, camera, CAMERA_RUNS));
    processes.into_iter().for_each(|process| listen(Kind::Audio, process, PROCESS_RUNS_INPUT));
}

/// Starts watching, and calls `on_change` on the main thread whenever a camera or microphone starts or
/// stops being used, or one appears. Call once, on the main thread.
pub fn watch(on_change: fn()) {
    let listener = RcBlock::new(|_count: u32, _addresses: *const c_void| {
        // A new camera or audio process gets its own listener before the change is reported.
        watch_current();
        if let Some(on_change) = LISTENER.with(|cell| cell.borrow().as_ref().map(|(_, on_change)| *on_change)) {
            on_change();
        }
    });
    LISTENER.with(|cell| *cell.borrow_mut() = Some((listener, on_change)));
    watch_current();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_character_codes_match_the_headers() {
        assert_eq!(SCOPE_GLOBAL, 0x676C_6F62);
        assert_eq!(AUDIO_PROCESSES, 0x7072_7323);
        assert_eq!(PROCESS_RUNS_INPUT, 0x7069_7269);
        assert_eq!(CAMERAS, 0x6465_7623);
        assert_eq!(CAMERA_RUNS, 0x676F_6E65);
    }

    #[test]
    fn reading_the_state_never_fails() {
        // No camera or microphone is opened: this only reads what the system publishes.
        let _ = is_capture_in_use();
    }
}
