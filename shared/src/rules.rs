//! The rules for what hides and when, kept free of AppKit so they can be tested.
//!
//! macOS 27 hides menu bar icons by app, through an allow list: while a hide is on, only the listed
//! apps (and the system's own items) keep their icons. So each state turns into the set of apps to
//! hide, and the allow list is every running app minus that set.

use crate::settings::{Section, Settings, REHIDE_SECONDS_DEFAULT};
use std::collections::BTreeSet;

/// How much is out on the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reveal {
    /// Hidden and Always hidden apps are tucked away.
    Tucked,
    /// Hidden apps are out; Always hidden ones stay away.
    HiddenOut,
    /// Everything is out.
    AllOut,
}

/// Returns the apps whose icons stay away in a state.
pub fn apps_to_hide(settings: &Settings, reveal: Reveal) -> BTreeSet<String> {
    let wanted = |section: Section| match reveal {
        Reveal::Tucked => section != Section::Shown,
        Reveal::HiddenOut => section == Section::AlwaysHidden,
        Reveal::AllOut => false,
    };
    settings.sections.iter().filter(|(_, section)| wanted(**section)).map(|(id, _)| id.clone()).collect()
}

/// Returns the allow list for a hide: every running app except those to hide. Mini Bar's own id is
/// always kept, so its icon can never be hidden by its own choices. None means nothing needs hiding,
/// and then no hide should be on at all (a live hide also stops clicks on the clock).
pub fn allow_list(running: &BTreeSet<String>, to_hide: &BTreeSet<String>, own_id: &str) -> Option<Vec<String>> {
    if !running.iter().any(|id| to_hide.contains(id) && id != own_id) {
        return None;
    }
    let mut allowed: BTreeSet<String> = running.difference(to_hide).cloned().collect();
    allowed.insert(own_id.to_string());
    Some(allowed.into_iter().collect())
}

/// Returns true when the screen holding the menu bar counts as small under the Behaviour setting.
pub fn is_small_screen(screen_width: f64, settings: &Settings) -> bool {
    settings.hides_on_small_screens && screen_width < f64::from(settings.small_screen_points)
}

/// Returns how long icons stay out, or None to keep them out until the next click. A small screen
/// always tucks them away again, using the default delay when the user turned the delay off.
pub fn rehide_after(settings: &Settings, is_small: bool) -> Option<u32> {
    match (settings.rehide_seconds, is_small) {
        (0, true) => Some(REHIDE_SECONDS_DEFAULT),
        (0, false) => None,
        (seconds, _) => Some(seconds),
    }
}

/// Returns the state a click moves to: a plain click toggles the Hidden apps, an Option-click
/// toggles everything.
pub fn after_click(current: Reveal, is_option: bool) -> Reveal {
    match (current, is_option) {
        (Reveal::Tucked, false) => Reveal::HiddenOut,
        (Reveal::Tucked, true) | (Reveal::HiddenOut, true) => Reveal::AllOut,
        _ => Reveal::Tucked,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: &str = "com.developedbyashu.minibar";

    fn settings_with(entries: &[(&str, Section)]) -> Settings {
        let mut settings = Settings::default();
        entries.iter().for_each(|(id, section)| settings.set_section(id, *section));
        settings
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn each_state_hides_the_right_apps() {
        let settings = settings_with(&[("a", Section::Hidden), ("b", Section::AlwaysHidden)]);
        assert_eq!(apps_to_hide(&settings, Reveal::Tucked), set(&["a", "b"]));
        assert_eq!(apps_to_hide(&settings, Reveal::HiddenOut), set(&["b"]));
        assert!(apps_to_hide(&settings, Reveal::AllOut).is_empty());
    }

    #[test]
    fn allow_list_keeps_every_other_running_app_and_mini_bar() {
        let allowed = allow_list(&set(&["a", "c", "d"]), &set(&["a", "b"]), OWN).unwrap();
        assert_eq!(allowed, vec!["c".to_string(), "com.developedbyashu.minibar".to_string(), "d".to_string()]);
    }

    #[test]
    fn nothing_running_to_hide_means_no_hide() {
        assert_eq!(allow_list(&set(&["c", "d"]), &set(&["a"]), OWN), None);
        assert_eq!(allow_list(&set(&["c"]), &set(&[]), OWN), None);
    }

    #[test]
    fn mini_bar_never_hides_itself() {
        assert_eq!(allow_list(&set(&[OWN, "c"]), &set(&[OWN]), OWN), None);
        let allowed = allow_list(&set(&[OWN, "a"]), &set(&[OWN, "a"]), OWN).unwrap();
        assert_eq!(allowed, vec![OWN.to_string()]);
    }

    #[test]
    fn clicks_move_between_states() {
        assert_eq!(after_click(Reveal::Tucked, false), Reveal::HiddenOut);
        assert_eq!(after_click(Reveal::HiddenOut, false), Reveal::Tucked);
        assert_eq!(after_click(Reveal::Tucked, true), Reveal::AllOut);
        assert_eq!(after_click(Reveal::HiddenOut, true), Reveal::AllOut);
        assert_eq!(after_click(Reveal::AllOut, false), Reveal::Tucked);
        assert_eq!(after_click(Reveal::AllOut, true), Reveal::Tucked);
    }

    #[test]
    fn small_screen_needs_the_setting_on() {
        let mut settings = Settings::default();
        assert!(is_small_screen(1512.0, &settings));
        assert!(!is_small_screen(2560.0, &settings));
        assert!(!is_small_screen(f64::from(settings.small_screen_points), &settings));
        settings.hides_on_small_screens = false;
        assert!(!is_small_screen(1512.0, &settings));
    }

    #[test]
    fn rehide_delay_off_only_holds_on_large_screens() {
        let settings = Settings { rehide_seconds: 0, ..Settings::default() };
        assert_eq!(rehide_after(&settings, false), None);
        assert_eq!(rehide_after(&settings, true), Some(REHIDE_SECONDS_DEFAULT));
        let settings = Settings { rehide_seconds: 30, ..Settings::default() };
        assert_eq!(rehide_after(&settings, true), Some(30));
    }
}
