<h1 align="center">Mini Bar (Menu Bar Organizer)</h1>

<p align="center">
  <img src="docs/assets/banner.png" alt="Mini Bar tucks menu bar icons away behind one small icon on a Mac" width="860">
</p>

<p align="center">
  Tuck menu bar icons away behind one small icon. A free, light menu bar organizer for Mac.<br>
  <sub>From the maker of <a href="https://github.com/developedByAshu/net-speed-gauge">NetSpeedGauge</a> and <a href="https://github.com/developedByAshu/juice-bar">Juice Bar</a>.</sub>
</p>

<p align="center">
  <a href="https://github.com/developedByAshu/mini-bar/releases/latest"><img src="https://img.shields.io/badge/Download-2563EB?style=for-the-badge" alt="Download"></a>
</p>

<p align="center">
  <img src="https://img.shields.io/github/v/release/developedByAshu/mini-bar?label=version" alt="Latest version">
  <img src="https://img.shields.io/badge/Mac-Apple_silicon-2563EB" alt="Mac with Apple silicon">
  <img src="https://img.shields.io/badge/macOS-27-2563EB" alt="macOS 27">
  <img src="https://img.shields.io/badge/licence-GPL--3.0-16A34A" alt="GPL-3.0 licence">
</p>

<table align="center">
  <tr>
    <td align="center" width="170"><h3>3 Choices</h3>For each app: Always show, Show on click or Never show</td>
    <td align="center" width="170"><h3>0.0%</h3>CPU at idle</td>
    <td align="center" width="170"><h3>22 MB</h3>RAM</td>
    <td align="center" width="170"><h3>1</h3>Connection, to GitHub for updates</td>
  </tr>
</table>

## Why I built it

A full menu bar hides the icons you need behind the notch. Mini Bar keeps the ones you pick in view and tucks the rest behind one small icon, a click away.

## Screenshots

<table>
  <tr>
    <td width="50%" align="center"><img src="docs/assets/settings-appearance.png" alt="Appearance settings: theme, menu bar icon, Bar or List"><br><sub>Pick the icon, and a Bar or a List</sub></td>
    <td width="50%" align="center"><img src="docs/assets/settings-behaviour.png" alt="Behaviour settings: open on hover and how long an opened app stays out"><br><sub>Open on hover, and how long an opened app stays out</sub></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/assets/settings-general.png" width="50%" alt="General settings: open at login and update checks"><br><sub>Open at login, and how often to check for updates</sub></td>
  </tr>
</table>

## What it does

<table>
  <tr>
    <td valign="top" width="33%">
      <b>Tuck away</b>
      <ul>
        <li>Each app is <b>Always show</b>, <b>Show on click</b> or <b>Never show</b></li>
        <li>Drag apps in Settings to set their order</li>
        <li>Can show every icon on a large screen and tuck them away on a laptop</li>
        <li>macOS's own icons (clock, Control Centre, Wi-Fi, battery, Spotlight, Siri) are never tucked away</li>
        <li>While a camera or microphone is in use, every icon comes back, so the in use indicator always shows</li>
      </ul>
    </td>
    <td valign="top" width="33%">
      <b>Reveal</b>
      <ul>
        <li>Click the Mini Bar icon for a slim <b>Bar</b> of icons, or a <b>List</b> with names</li>
        <li>Option-click to add the Never show apps</li>
        <li>Click an app there to open its menu. It tucks away again after 10 seconds, or the time you pick</li>
      </ul>
    </td>
    <td valign="top" width="33%">
      <b>Settings</b>
      <ul>
        <li>Right-click the icon for Settings and Quit</li>
        <li>Light, dark or same as your system</li>
        <li>Bar, List and menu sizes</li>
        <li>Open at login</li>
        <li>Update check: daily by default, or Never</li>
      </ul>
    </td>
  </tr>
</table>

## Install

Takes about a minute.

**Mac** (Apple silicon)

1. Download [`MiniBar-mac-arm64.zip`](https://github.com/developedByAshu/mini-bar/releases/latest) and open it.
2. Drag **Mini Bar** to **Applications**, then open it.
3. Blocked the first time? Open **System Settings**, **Privacy & Security**, then **Open Anyway**.
4. Allow **Accessibility** and **Screen Recording** when asked.

Updates install themselves: the app asks you first and checks our signature.

<details>
<summary><b>Why those permissions, start at login</b></summary>
<br>

- **Accessibility** finds the apps that have menu bar icons. **Screen Recording** lets the Bar show each app's own icon instead of its Dock icon.
- Mini Bar must run from **Applications** to keep its own icon on the bar.
- **Start at login:** turn on **Open at login** in Settings.

</details>

<details>
<summary><b>More: Check your download, works on, privacy</b></summary>
<br>

<details>
<summary><b>Check your download (optional)</b></summary>
<br>

The app checks every update itself. This checks your first download by hand. You need OpenSSL 3 (`brew install openssl` on Mac, included in Git for Windows). Run it in the folder with your download, with `TAG` set to its release:

```sh
TAG=v0.3.2
curl -sSLO https://github.com/developedByAshu/mini-bar/releases/download/$TAG/SHA256SUMS.txt
curl -sSL https://raw.githubusercontent.com/developedByAshu/mini-bar/main/signatures/$TAG.sig | xxd -r -p > SHA256SUMS.sig
printf -- '-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEAu9CJdb1tJuzDO+ANYtPdD2j5jYhW5+hEeJb6i8ltAqQ=\n-----END PUBLIC KEY-----\n' > release-key.pem
OPENSSL=$(brew --prefix openssl 2>/dev/null)/bin/openssl; [ -x "$OPENSSL" ] || OPENSSL=openssl
$OPENSSL pkeyutl -verify -pubin -inkey release-key.pem -rawin -in SHA256SUMS.txt -sigfile SHA256SUMS.sig
tr -d '\r' < SHA256SUMS.txt | shasum -a 256 -c --ignore-missing
```

Both must pass: `Signature Verified Successfully`, then `OK` beside your file. If either fails, do not open the file and please [open an issue](https://github.com/developedByAshu/mini-bar/issues).

</details>

<details>
<summary><b>Works on</b></summary>
<br>

Tested on macOS 27 with Apple silicon. There is no version for Intel Macs. If something breaks, [open an issue](https://github.com/developedByAshu/mini-bar/issues).

<details>
<summary><b>Icons stuck hidden?</b></summary>
<br>Run this in Terminal. It ends Mini Bar, and every icon comes back.

```
killall MiniBar MiniBarHelper
```
</details>

</details>

<details>
<summary><b>Privacy</b></summary>
<br>

- The only connection is the update check to GitHub: daily by default, set in Settings, or **Never**. It always asks before installing.
- That check sends only the app's name. GitHub sees your IP address, as any website does.
- Your choices are stored only on your Mac. No account, tracking, ads or server of mine.
- With Screen Recording on, it captures only the icons it tucks away.
- It checks only whether a camera or microphone is in use, to bring every icon back so macOS's indicator shows. It never opens either and needs no permission for it.
- The code is all here, so you can check it yourself or ask an AI to.

</details>

</details>

## Common questions

<details>
<summary><b>How do I hide menu bar icons on macOS 27?</b></summary>
<br>Right-click the Mini Bar icon, choose <b>Settings</b>, then <b>Items</b>, and set an app to <b>Show on click</b> or <b>Never show</b>.
</details>

<details>
<summary><b>How do I get to a hidden app's menu?</b></summary>
<br>Click the Mini Bar icon, then click the app in the Bar or List. Its menu opens.
</details>

<details>
<summary><b>Why does it need Screen Recording?</b></summary>
<br>Only to show each app's real menu bar icon in the Bar and List. Without it, Mini Bar shows the apps' Dock icons instead.
</details>

<details>
<summary><b>Build it yourself</b></summary>
<br>

On a Mac with Apple silicon you need Rust and the Xcode command line tools. This runs the tests and builds <code>target/mac/MiniBar.app</code>:

```
./mac/bundle.sh
```

</details>

## Licence

[GPL-3.0](LICENSE). The hiding approach is adapted from Icey, Barometer and Thaw, all GPL-3.0.

<!-- README reviewed 30 Nov 2026 -->
