# Mini Bar

Tucks menu bar icons away behind one small icon. A free, light Mac app for macOS 27, from the maker of
[NetSpeedGauge](https://github.com/developedByAshu/net-speed-gauge) and [Juice Bar](https://github.com/developedByAshu/juice-bar).

## How it works

- Pick a choice for each app in **Settings > Items**: **Always show**, **Show on click** or **Never show**.
- **Click** the Mini Bar icon (a small fridge) to bring the Show on click icons out. Click again to tuck them away.
- **Option-click** brings the Never show icons out too.
- **Right-click** opens Settings (⌘,) and Quit (⌘Q), the only way into Settings.
- Icons tuck themselves away again after 10 seconds (0 to 60, or never), and at once on a small screen.

## Install

1. Download `MiniBar-mac-arm64.zip` from the latest release and unzip it.
2. Move **Mini Bar** to **Applications**. It must run from there: macOS 27 keeps an app's icon through a
   hide only for apps in Applications.
3. Open it. To list exactly the apps that have menu bar icons, allow **Accessibility** when Settings asks.

## Settings

| # | Page | What is there |
|---|---|---|
| 1 | General | Open at login, how long icons stay out, show on hover |
| 2 | Items | Every menu bar app and its section |
| 3 | Appearance | The icon (Mini Bar, Dots, Eye, Stack, Dot) and the menu text size |
| 4 | Behaviour | Auto-hide on small screens and the width that counts as small, Reset all |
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

## Build

```sh
./mac/bundle.sh          # tests, then target/mac/MiniBar.app with the helper inside
```

Check mode, for testing without the mouse: `open MiniBar.app --env MINIBAR_CHECK=click,option,click,quit`
runs the steps two seconds apart; `settings:N` paints settings page N to `MINIBAR_CHECK_DIR`.

## Licence

GPL-3.0. The assessment mode approach is adapted from Icey, Barometer and Thaw, all GPL-3.0.
