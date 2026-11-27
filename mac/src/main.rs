//! Starts Mini Bar.

#[cfg(target_os = "macos")]
fn main() {
    minibar_mac::app::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {}
