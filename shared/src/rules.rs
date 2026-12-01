//! The rules for what hides and when, kept free of AppKit so they can be tested.
//!
//! macOS 27 hides menu bar icons by app, through an allow list: while a hide is on, only the listed
//! apps (and the system's own items) keep their icons. So each state turns into the set of apps to
//! hide, and the allow list is every running app minus that set.
//!
//! Items that belong to macOS itself are never hidden: they are told apart by the app that owns them
//! (any Apple bundle id), never by where they sit on the bar or what they are called, so other layouts,
//! languages, notched screens and extra displays make no difference.

use crate::settings::{Section, Settings, REHIDE_CHOICES, REHIDE_SECONDS_DEFAULT};
use std::collections::BTreeSet;

/// Which tucked away apps the Bar or List shows: a click shows the Show on click apps, an Option-click
/// the Never show ones too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelScope {
    OnClick,
    All,
}

impl PanelScope {
    pub fn for_click(is_option: bool) -> Self {
        if is_option {
            Self::All
        } else {
            Self::OnClick
        }
    }

    /// Returns true when an app in this section belongs in the panel.
    pub fn includes(self, section: Section) -> bool {
        match self {
            Self::OnClick => section == Section::Hidden,
            Self::All => section != Section::Shown,
        }
    }
}

/// Returns the apps whose icons stay away: every tucked away app, bar the one opened from the Bar or
/// List (`opened`), which is let back for a moment so its own menu can open. On a large screen with
/// "Show all icons on large screens" on, the Show on click apps stay on the bar too.
pub fn apps_to_hide(settings: &Settings, opened: Option<&str>, is_large: bool) -> BTreeSet<String> {
    let shows_on_click_apps = is_large && settings.shows_all_on_large_screens;
    settings
        .sections
        .iter()
        .filter(|(id, section)| !is_system_owned(id) && **section != Section::Shown && Some(id.as_str()) != opened && !(shows_on_click_apps && **section == Section::Hidden))
        .map(|(id, _)| id.clone())
        .collect()
}

/// Sorts items into the user's order: ids found in `order` first, in that order, then the rest by name.
pub fn sort_by_order<T>(items: &mut [T], order: &[String], id_of: impl Fn(&T) -> &str, name_of: impl Fn(&T) -> String) {
    items.sort_by_cached_key(|item| {
        let position = order.iter().position(|id| id == id_of(item)).unwrap_or(usize::MAX);
        (position, name_of(item).to_lowercase())
    });
}

/// Returns the new saved order after the item at `from` in `shown` is dragged to slot `to`. The shown
/// ids come first in their new order, then every other id the old order held, so hidden choices for
/// apps not running now keep their place among themselves.
pub fn moved(order: &[String], shown: &[String], from: usize, to: usize) -> Vec<String> {
    let mut reordered: Vec<String> = shown.to_vec();
    if from < reordered.len() {
        let item = reordered.remove(from);
        reordered.insert(to.min(reordered.len()), item);
    }
    let rest = order.iter().filter(|id| !reordered.contains(id)).cloned().collect::<Vec<_>>();
    reordered.extend(rest);
    reordered
}

/// The apps behind macOS's own menu bar items: Control Centre (Wi-Fi, Bluetooth, battery, Focus, sound,
/// the camera, microphone and screen recording indicators), the clock and menu extras, Spotlight, Siri,
/// the input menu, Notification Centre, Screen Mirroring and the menu bar host itself. They are allowed
/// in every hide even when not running yet, so an item one of them adds later is never hidden.
pub const SYSTEM_MENU_BAR_OWNERS: [&str; 10] = [
    "com.apple.controlcenter",
    "com.apple.systemuiserver",
    "com.apple.MenuBarAgent",
    "com.apple.Spotlight",
    "com.apple.Siri",
    "com.apple.TextInputMenuAgent",
    "com.apple.TextInputSwitcher",
    "com.apple.notificationcenterui",
    "com.apple.AirPlayUIAgent",
    "com.apple.weather.menu",
];

/// Returns true when an app is part of macOS: every Apple bundle id. Its menu bar items always stay on
/// the bar, so it is never listed, never hidden and always allowed. Only other makers' apps can hide.
pub fn is_system_owned(id: &str) -> bool {
    id.get(..10).is_some_and(|prefix| prefix.eq_ignore_ascii_case("com.apple."))
}

/// Returns the allow list for a hide: every known app (`known`: the installed apps and every app seen
/// running) except those to hide. Mini Bar's own id and every app of macOS itself are always kept, so
/// neither can be hidden by the user's choices. None means no hide should be on at all: no running app
/// needs hiding (a live hide also stops clicks on the clock).
///
/// A camera, microphone, screen recording or location in use never ends the hide: macOS keeps its own
/// privacy dot on the bar while a hide is on, so the user always sees it, and tucked icons stay tucked.
///
/// The list is built from known apps rather than the running ones so it stays the same when apps
/// start and quit: each new list means a new hide, and macOS re-lays out the menu bar for a moment
/// while it swaps hides, which made the icons jump.
pub fn allow_list(running: &BTreeSet<String>, known: &BTreeSet<String>, to_hide: &BTreeSet<String>, own_id: &str) -> Option<Vec<String>> {
    let hides = |id: &String| to_hide.contains(id) && id != own_id && !is_system_owned(id);
    if !running.iter().any(hides) {
        return None;
    }
    let mut allowed: BTreeSet<String> = known.union(running).filter(|id| !hides(id)).cloned().collect();
    allowed.insert(own_id.to_string());
    allowed.extend(SYSTEM_MENU_BAR_OWNERS.iter().map(|id| id.to_string()));
    Some(allowed.into_iter().collect())
}

/// Returns true when a bundle id is safe to send to the helper: only letters, digits, dots and hyphens.
pub fn is_plain_bundle_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|character| character.is_ascii_alphanumeric() || character == '.' || character == '-')
}

/// Returns true when the screen holding the menu bar is at least the "Large screen from" width.
pub fn is_large_screen(screen_width: f64, settings: &Settings) -> bool {
    screen_width >= f64::from(settings.small_screen_points)
}

/// Returns true when the screen holding the menu bar is narrower than the "Large screen from" width.
pub fn is_small_screen(screen_width: f64, settings: &Settings) -> bool {
    !is_large_screen(screen_width, settings)
}

/// Returns the next re-hide delay on the Behaviour page's list, up or down from `seconds`, or None at
/// the end. A saved value between two choices (an older 25 s) steps to its neighbour on the list.
pub fn next_rehide(seconds: u32, is_up: bool) -> Option<u32> {
    if is_up {
        REHIDE_CHOICES.iter().copied().find(|choice| *choice > seconds)
    } else {
        REHIDE_CHOICES.iter().rev().copied().find(|choice| *choice < seconds)
    }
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
    fn every_tucked_app_hides_bar_the_opened_one() {
        let settings = settings_with(&[("a", Section::Hidden), ("b", Section::AlwaysHidden), ("c", Section::Shown)]);
        assert_eq!(apps_to_hide(&settings, None, false), set(&["a", "b"]));
        assert_eq!(apps_to_hide(&settings, Some("b"), false), set(&["a"]));
        assert_eq!(apps_to_hide(&settings, Some("c"), false), set(&["a", "b"]));
    }

    #[test]
    fn option_click_adds_never_show_apps() {
        assert!(PanelScope::for_click(false).includes(Section::Hidden));
        assert!(!PanelScope::for_click(false).includes(Section::AlwaysHidden));
        assert!(PanelScope::for_click(true).includes(Section::AlwaysHidden));
        assert!(!PanelScope::All.includes(Section::Shown));
    }

    #[test]
    fn items_follow_the_saved_order_then_names() {
        let mut items = vec![("z", "Zed"), ("b", "beta"), ("a", "Alpha"), ("c", "Gamma")];
        let order = vec!["c".to_string(), "z".to_string()];
        sort_by_order(&mut items, &order, |item| item.0, |item| item.1.to_string());
        assert_eq!(items.iter().map(|item| item.0).collect::<Vec<_>>(), vec!["c", "z", "a", "b"]);
    }

    #[test]
    fn dragging_moves_one_item_and_keeps_the_rest() {
        let ids = |list: &[&str]| list.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let order = ids(&["x", "a", "b"]);
        assert_eq!(moved(&order, &ids(&["a", "b", "c"]), 0, 2), ids(&["b", "c", "a", "x"]));
        assert_eq!(moved(&order, &ids(&["a", "b", "c"]), 2, 0), ids(&["c", "a", "b", "x"]));
        assert_eq!(moved(&[], &ids(&["a", "b"]), 1, 1), ids(&["a", "b"]));
        assert_eq!(moved(&[], &ids(&["a"]), 5, 0), ids(&["a"]));
    }

    #[test]
    fn allow_list_keeps_every_other_running_app_and_mini_bar() {
        let allowed = allow_list(&set(&["a", "c", "d"]), &set(&[]), &set(&["a", "b"]), OWN).unwrap();
        assert_eq!(without_system(&allowed), vec!["c".to_string(), "com.developedbyashu.minibar".to_string(), "d".to_string()]);
    }

    #[test]
    fn nothing_running_to_hide_means_no_hide() {
        assert_eq!(allow_list(&set(&["c", "d"]), &set(&["a", "x"]), &set(&["a"]), OWN), None);
        assert_eq!(allow_list(&set(&["c"]), &set(&[]), &set(&[]), OWN), None);
    }

    #[test]
    fn apps_starting_and_quitting_keep_the_same_list() {
        let known = set(&["a", "b", "c", "x"]);
        let to_hide = set(&["a"]);
        let before = allow_list(&set(&["a", "b"]), &known, &to_hide, OWN);
        let after_start = allow_list(&set(&["a", "b", "c"]), &known, &to_hide, OWN);
        let after_quit = allow_list(&set(&["a"]), &known, &to_hide, OWN);
        assert_eq!(before, after_start);
        assert_eq!(before, after_quit);
        assert!(!before.unwrap().contains(&"a".to_string()));
    }

    #[test]
    fn mini_bar_never_hides_itself() {
        assert_eq!(allow_list(&set(&[OWN, "c"]), &set(&[]), &set(&[OWN]), OWN), None);
        let allowed = allow_list(&set(&[OWN, "a"]), &set(&[]), &set(&[OWN, "a"]), OWN).unwrap();
        assert_eq!(without_system(&allowed), vec![OWN.to_string()]);
    }

    /// The allow list minus the always allowed system owners, for comparing the rest.
    fn without_system(allowed: &[String]) -> Vec<String> {
        allowed.iter().filter(|id| !is_system_owned(id)).cloned().collect()
    }

    #[test]
    fn apple_ids_are_system_owned_by_owner_not_name() {
        for id in ["com.apple.controlcenter", "com.apple.systemuiserver", "com.apple.Spotlight", "com.apple.Siri", "com.apple.TextInputMenuAgent", "com.apple.MenuBarAgent", "com.apple.weather.menu", "COM.APPLE.Foo"] {
            assert!(is_system_owned(id), "{id} belongs to macOS");
        }
        for id in ["com.applesauce.app", "com.apple", "com.developedbyashu.minibar", "org.hammerspoon.Hammerspoon", "apple.com.thing", "", "com.appl"] {
            assert!(!is_system_owned(id), "{id} is a third-party app");
        }
        assert!(SYSTEM_MENU_BAR_OWNERS.iter().all(|id| is_system_owned(id)));
    }

    #[test]
    fn system_items_never_hide_even_when_chosen() {
        let settings = settings_with(&[("com.apple.controlcenter", Section::AlwaysHidden), ("com.apple.weather.menu", Section::Hidden), ("a", Section::Hidden)]);
        assert_eq!(apps_to_hide(&settings, None, false), set(&["a"]));
        let to_hide = set(&["com.apple.controlcenter", "com.apple.Spotlight", "a"]);
        let allowed = allow_list(&set(&["a", "com.apple.controlcenter", "com.apple.Spotlight"]), &set(&[]), &to_hide, OWN).unwrap();
        assert!(!allowed.contains(&"a".to_string()));
        for id in SYSTEM_MENU_BAR_OWNERS.iter().chain(&["com.apple.Spotlight"]) {
            assert!(allowed.contains(&id.to_string()), "{id} stays on the bar");
        }
    }

    #[test]
    fn only_system_apps_running_means_no_hide() {
        let to_hide = set(&["com.apple.controlcenter", "x"]);
        assert_eq!(allow_list(&set(&["com.apple.controlcenter"]), &set(&[]), &to_hide, OWN), None);
    }

    #[test]
    fn the_hide_holds_whatever_is_in_use() {
        // macOS keeps its privacy dot on the bar under a hide, so nothing in use ends it.
        let allowed = allow_list(&set(&["a", "b"]), &set(&[]), &set(&["a"]), OWN).unwrap();
        assert!(!allowed.contains(&"a".to_string()), "a tucked icon stays tucked");
        assert!(allowed.contains(&"com.apple.controlcenter".to_string()), "Control Centre's items stay");
    }

    #[test]
    fn large_screens_keep_show_on_click_apps_when_asked() {
        let mut settings = settings_with(&[("a", Section::Hidden), ("b", Section::AlwaysHidden)]);
        assert_eq!(apps_to_hide(&settings, None, true), set(&["a", "b"]), "off: a large screen hides as before");
        settings.shows_all_on_large_screens = true;
        assert_eq!(apps_to_hide(&settings, None, true), set(&["b"]), "on: only Never show stays hidden");
        assert_eq!(apps_to_hide(&settings, None, false), set(&["a", "b"]), "on, small screen: both hide");
    }

    #[test]
    fn large_screen_starts_at_the_set_width() {
        let settings = Settings::default();
        assert!(is_large_screen(2560.0, &settings));
        assert!(is_large_screen(f64::from(settings.small_screen_points), &settings));
        assert!(!is_large_screen(1512.0, &settings));
    }

    #[test]
    fn rehide_steps_through_the_list() {
        assert_eq!(next_rehide(0, true), Some(1));
        assert_eq!(next_rehide(3, true), Some(5));
        assert_eq!(next_rehide(1, false), Some(0));
        assert_eq!(next_rehide(60, true), None);
        assert_eq!(next_rehide(0, false), None);
        assert_eq!((next_rehide(25, true), next_rehide(25, false)), (Some(30), Some(20)), "an old value steps onto the list");
    }

    #[test]
    fn small_screen_is_below_the_large_width() {
        let settings = Settings::default();
        assert!(is_small_screen(1512.0, &settings));
        assert!(!is_small_screen(2560.0, &settings));
        assert!(!is_small_screen(f64::from(settings.small_screen_points), &settings));
    }

    #[test]
    fn rehide_delay_off_only_holds_on_large_screens() {
        let settings = Settings { rehide_seconds: 0, ..Settings::default() };
        assert_eq!(rehide_after(&settings, false), None);
        assert_eq!(rehide_after(&settings, true), Some(REHIDE_SECONDS_DEFAULT));
        let settings = Settings { rehide_seconds: 30, ..Settings::default() };
        assert_eq!(rehide_after(&settings, true), Some(30));
    }

    #[test]
    fn only_plain_bundle_ids_pass() {
        assert!(is_plain_bundle_id("com.apple.Safari"));
        assert!(is_plain_bundle_id("org.my-app.Thing2"));
        assert!(!is_plain_bundle_id(""));
        assert!(!is_plain_bundle_id("a,b"));
        assert!(!is_plain_bundle_id("a b"));
        assert!(!is_plain_bundle_id("a\nshow"));
        assert!(!is_plain_bundle_id("a_b"));
    }
}

