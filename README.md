# Mini Bar

Tucks menu bar icons away behind one small icon. A free, light Mac app for macOS 27, from the maker of
[NetSpeedGauge](https://github.com/developedByAshu/net-speed-gauge) and [Juice Bar](https://github.com/developedByAshu/juice-bar).

## How it works

- Pick a choice for each app in **Settings > Items**: **Always show**, **Show on click** or **Never show**.
- **Click** the Mini Bar icon (a small fridge) to open the **Bar**, a slim strip of the Show on click apps
  just under the menu bar, or the **List**, the same apps with their names (Settings > Behaviour).
- **Option-click** adds the Never show apps.
- With **Screen Recording** allowed (Settings > Items asks), the Bar and List show each app's own white
  menu bar icon, captured from the bar while it is out (at launch, when you tuck an app away, and each
  time you open one). Without it, they show the apps' Dock icons. Each person who installs Mini Bar
  allows it themselves; macOS may ask to reopen Mini Bar after allowing.
- Click an app there to open its menu: Mini Bar lets just that app back on the bar and presses its icon.
  It hides again 10 seconds later (1, 2, 3, 5 up to 60 seconds, or never), once its menu is closed and the pointer
  is off the bar. On a small screen it always hides again, after 10 seconds when set to never.
- **Drag** the rows on the Items page to set the order; the Bar and the List both follow it.
- Tucked away icons are never all put back at once: on a small screen macOS 27 folds icons away again
  when too many are out.
- **Show all icons on large screens** (Behaviour, off by default) keeps the Show on click apps on the bar
  on a wide screen and tucks them into Mini Bar on a narrower one, such as a laptop away from its monitor.
  The width is set by "Large screen from" (1600 pt by default; click the number to type one, such as 2560).
  Never show apps stay hidden everywhere. With every app on the bar, a click on the fridge says
  "All apps are on the menu bar"; a right click still gives Settings and Quit.
- **Right-click** opens Settings (⌘,) and Quit (⌘Q), the only way into Settings.
- Mini Bar checks GitHub for a new release (daily by default; Launch, Weekly, Monthly or Never in
  Settings > General). It installs only a release whose checksums carry the developer's signature and
  whose app is signed with the same certificate as yours, and it asks first: **Install** or **Later**.

## Install

1. Download `MiniBar-mac-arm64.zip` from the latest release and unzip it.
2. Move **Mini Bar** to **Applications**. It must run from there: macOS 27 keeps an app's icon through a
   hide only for apps in Applications.
3. Open it. To list exactly the apps that have menu bar icons, allow **Accessibility** when Settings asks.

Later versions arrive through the update check, which asks before installing; you never replace the app
by hand.

## Privacy

Mini Bar checks GitHub for updates (daily by default, asks before installing, can be set to Never).
Only the app name is sent, as the User-Agent; GitHub sees your IP address, as any site you visit does.
Nothing else leaves your Mac: your choices are stored only on this computer, and with Screen Recording on
it captures only the icons it tucks away.

## Settings

| # | Page | What is there |
|---|---|---|
| 1 | General | Open at login, update checks and Check now |
| 2 | Items | Every menu bar app and its section, in your order |
| 3 | Appearance | Window theme (same as system, light, dark), the icon (Mini Bar, Dots, Eye, Stack, Dot), Bar, List and right-click menu sizes |
| 4 | Behaviour | Bar or List, open on hover, how long an opened app stays out, keep windows on top, show all icons on large screens, large screen width, Reset settings only, Reset all |
| 5 | About | Version, privacy, developer |

## How hiding works on macOS 27

macOS 27 draws every menu bar icon inside its own MenuBarAgent, so the divider trick older hiders used
(a very wide spacer item) no longer hides anything. Mini Bar uses MenuBarAgent's assessment mode instead,
the private feature Ice's maintained forks (Thaw, Barometer, Icey) found: while it is on, only the apps on
an allow list keep their icons.

- A small helper inside the app (`MiniBarHelper`) holds the hide, because the app that holds one loses its
  own icon. Mini Bar talks to it over a pipe; if Mini Bar quits or crashes, the pipe closes and every
  icon comes back.
- The allow list is every running app except the ones you tucked away, so it is sent again whenever an
  app starts or quits.
- Known limits: it is a private feature, so a macOS update can change it; while a hide is on, clicking
  the clock does nothing (measured by Icey); apps installed outside Applications may not keep their icon.
- If Mini Bar ever hangs with icons hidden, `killall MiniBar MiniBarHelper` in Terminal ends both, and
  every icon comes back.

## Build

```sh
./mac/bundle.sh          # tests, then target/mac/MiniBar.app with the helper inside
```

`bundle.sh` signs with the hardened runtime and the code signing certificate named by `MAC_SIGN_IDENTITY`
(default "developedByAshu Code Signing") when the keychain has it, else ad hoc with a warning. Each
release's `SHA256SUMS.txt` is signed with the release key and its signature committed as
`signatures/<tag>.sig`; the updater skips a release until that file is there.

`cargo run -p minibar-mac --example make_icon` redraws the app icon (`shared/assets/minibar.png`).
`cargo run -p minibar-mac --example glyph_check -- <folder> <bundle id>...` checks icon capture on this Mac
from the terminal (its own Screen Recording grant) and writes each glyph and a dark preview.

Check mode, for testing without the mouse, works in debug builds only:
`open MiniBar.app --env MINIBAR_CHECK=open:<bundle id>,quit` runs the steps two seconds apart;
`settings:N` paints settings page N to `MINIBAR_CHECK_DIR` (default `~/Library/Caches/MiniBar/check`), and
`MINIBAR_UPDATE_FEED` points the update check at another release feed on GitHub. An open menu holds the app until
it closes, so steps after `click` wait for it.

## Licence

GPL-3.0. The assessment mode approach is adapted from Icey, Barometer and Thaw, all GPL-3.0.
