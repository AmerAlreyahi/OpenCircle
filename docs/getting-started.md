# Getting started

## Install

Download the installer from the [Releases](https://github.com/AmerAlreyahi/OpenCircle/releases)
page (see the [README](../README.md#install)).

- **Windows, Microsoft Store:** [Open Circle](https://apps.microsoft.com/detail/9P2SD5QMXQ35); the Store installs it and keeps it up to date, and OpenCircle tells you when the Store has a newer version (**Get it** opens its Store page). Press **Open** in the Store
  when it is done.
- **Windows, Setup:** run `OpenCircle-Setup-<version>-x64.exe` and click **Install
  OpenCircle** (Windows asks for permission once). **Customize install** picks
  another folder. At the end choose whether OpenCircle starts with Windows, then
  **Launch OpenCircle**. The setup window speaks Windows' display language
  (one of the app's languages below, else English). Running a newer setup updates OpenCircle in place and
  keeps your settings and downloaded models; running the same one again repairs it.
  Uninstall it in **Settings > Apps**: it asks whether your settings, downloaded
  models and saved keys go too.
- **Windows, managed PCs:** the same setup runs silently, as administrator:
  `OpenCircle-Setup-<version>-x64.exe /quiet /dir="C:\Apps\OpenCircle"` (`/dir`
  is for a fresh install; an update stays where OpenCircle is; `/norestart` is
  accepted). Silent uninstall: `OpenCircle-Setup-<version>-x64.exe /uninstall /quiet`,
  which keeps every user's data. The exit code is 0, or Windows Installer's error
  code (for example 1925: not run as administrator). In a script, wait for it:
  `Start-Process .\OpenCircle-Setup-<version>-x64.exe -Wait -PassThru -ArgumentList "/quiet"`.
- **Windows, no install:** `OpenCircle-<version>-x64-portable.exe` runs as it is.
- **Linux (preview):** install the `.deb` or `.rpm`, or run the `.AppImage`.

OpenCircle lives in the system tray. Left-click its icon to open Settings; right-click for the menu (Circle to Search, Translate screen, Snip, Record video, Record audio, Studio, Help, Settings, Quit). Starting it again while it runs hands the
request to the running copy. It starts with Windows by default; turn that off
in **Settings > General**.

## First run

A short setup asks your language first (it becomes the translate target, and
the step names the local model your first translation downloads; pick one of
the app's languages and the rest of the setup, and the app, switch at once), then shows
your shortcut, an optional AI provider, a theme (12 to pick from) and whether
OpenCircle starts with Windows. On Linux under Wayland it also asks the desktop
for screenshot permission once. A **Try it** step lets you press your own
shortcuts for Circle to Search, Snip and Translate and ticks each one (the
shortcuts only tick here; nothing opens). Skip any of it; everything can change
later in **Settings** (tray menu); `Ctrl+K` there searches every setting. If a second launch finds it already running,
it opens Settings.

Auto-update is asked about once, on first run, where the switch starts on; you
can turn it off there or later in Settings. See
[Updates](#updates).

## App language

OpenCircle's windows, menus, tray, pills and setup are in English, Arabic,
Spanish, French, German, Portuguese (Brazil), Korean or Bangla.
**Settings > General > App language** chooses: *Your language* follows the
language you picked at the first start (or your system's language if you picked
none; English when the app does not have it), or pick English, العربية, Español,
Français, Deutsch, Português, 한국어 or বাংলা yourself. In Arabic the whole layout is mirrored,
right to left. Any other language picked at the first start sets the translate
target only.

**Settings > Appearance > Widgets and motion > Widget size** (S, M, L or XL) sets how big the floating
bars, toolbars and cards are: the recording bar, the Snip toolbar, the Steps strip
and messages. M is the usual size.

## Circle something

1. Press `Ctrl+Shift+Space`, or choose **Circle to search** in the tray menu.
   The screen freezes under a light dim.
2. Draw a circle, or drag a box, around what you want. The stroke snaps to a
   rounded box with corner brackets. Nothing is sent yet. Drawing again starts
   over.
3. Choose in the bottom bar: **Search in browser**, **Copy text**,
   **Translate**, or ask OpenCircle AI. `Esc` closes everything.

Settings > Circle to Search can change this: keep the shape you drew instead of
a box. Nothing is sent until you pick an action.

<p align="center">
  <img src="images/circle-to-search.png" alt="A picture circled on the frozen screen: it snaps to a rounded box, with the bottom bar below." width="800">
</p>

The box can be adjusted before you choose: drag inside it to move it (not over
text; hold `Alt` to move it over text), drag its edges or corners to resize it,
and use the arrow keys to nudge it (`Shift` = 10 px; `Ctrl`+arrows resize from
the bottom-right). It opens on the screen your mouse is on, so it works with several monitors; the edge glow follows the mouse, or the screen a finger or pen touches. Scroll the mouse wheel to zoom the frozen screen and drag with the middle button to pan. A box or circle you draw close around a window, or on Windows also a picture or a button, settles on it exactly; with the pointer over the box, the wheel steps to the next bigger or smaller item instead of zooming (not on Wayland, which tells no app where the windows are).

## The bottom bar

One bar does everything. It starts with a drag handle, then the question field,
then the rest:

| Control | What it does | Key |
|---|---|---|
| Ask OpenCircle AI field | Asks AI about the selection (or the screen); the answer opens in a chat card (see [Ask AI](#ask-ai)) | Click it first |
| Search in browser | Opens the selection in your default browser: a picture goes to Google Lens, selected text to a Google search | `L` |
| Copy text | Copies the selection's text straight to the clipboard (there is no text panel) | `Ctrl+C` |
| Translate | Translates the selection in place (no selection: the whole screen) | |
| Music | Finds a song from a short clip (Settings > Labs; see [Song search](song-search.md)) | |
| Snip | Starts Snip over the frozen screen: pick an area or a window, then annotate | `E` |

`Ctrl+C` copies the selection as an image only (picked words are copied as text) and
`Ctrl+S` saves it as a PNG or JPEG in your save folder (Settings > General).
A small pill at the bottom right says "Copied" or "Saved to ..." for a moment.

The bar snaps to the bottom centre, the top, or a bottom corner on any screen.
Drag its handle to move it (the AI chat moves to any screen too); it stays where
you put it. A finger or a pen works like the mouse.

Search in browser and Copy text are dimmed until something is selected. A
selection of one plain colour is never sent: OpenCircle says so instead.

## Select text

Drag over words in a boxed selection, the way you would on a desktop. The words
highlight. Then:

- **Copy** copies the picked words.
- **Translate** translates them.
- **Search in browser** searches them in your default browser.

On Windows, text is read at once by Windows' own text recognition, for the
languages installed in Windows. Otherwise (Linux, Arabic, or if you choose
**Settings > Text reading > Engine > Accurate**), the first time you
select text OpenCircle shows a small card asking before downloading its text reader. It is about 30 MB
(the card shows the exact size), checked against pinned checksums and stored on
your PC:

- Windows: `%LOCALAPPDATA%\OpenCircle\ocr`
- Linux: `~/.local/share/OpenCircle/ocr`

After that, reading text works offline. On Windows, Arabic and pages that mix
two languages are read line by line, each line by the reader that suits it:
Copy text spins while the screen is still being read (its tooltip counts the
lines), unread lines show the busy cursor, and a reader you need but don't have
is offered for the script it found.

<p align="center">
  <img src="images/select-text.png" alt="Select text: words are highlighted on a page, with the bottom bar under the selection." width="800">
</p>


## Ask AI

Type a question in the bar's AI field and press `Enter`. With **Include screen**
on (the default) the selected area goes with it; off sends only your question.

- With no key, the question opens in your browser: with the circled picture
  through Google Lens (Include screen on), or in Google AI Mode (off).
- With a provider set up (Settings > AI and Search), the answer streams into a chat card
  with markdown. The bar stays beside the open chat, so Translate and Copy text
  still work. Ask a follow-up and the chat pins: it is its own window, the
  overlay closes by itself, and the chat stays open above other apps; a new
  capture asks into the same chat. The pin button in the header unpins and
  closes it. The first time, a small pill says "Pinned · the chat stays open over your apps". **Settings > AI and Search > AI chat stays open** changes this.
- **Model** in Settings > AI and Search lists each provider's current models, with the
  provider's own Free or Paid tag where it publishes one; **Load models** asks
  the provider for its full list (with your key, only on that click).
- If the provider answers with an error, a calm card says what happened in a
  short line, shows the provider's own message, and offers one fix (Choose
  another model, Check the key, Retry).
- Each provider has its own key, kept in the system keyring and shown as dots.
- Chats are saved on this PC as text (never screenshots). The drawer's History
  lists them; delete one or clear all. **Settings > AI and Search > Keep chat history**
  turns saving off and deletes the saved chats. See [AI setup](ai-setup.md).

## Translate

- `Alt+Shift+T` translates the whole screen once, in place. `Esc` closes it.
- Hold `Alt` to see the original; release to see the translation again.

Pick the languages in **Settings > Translate**. The target is the language you
chose in the first-run setup. The translate pill's Snip button takes the
translated page into Snip.
OpenCircle translates into Bangla (with Online or AI; there is no offline model), but it cannot read Bangla
text off the screen yet.
Translation runs on your PC by default (Settings > Translate > Engine: Local); choose AI there to send page text to your AI provider. See [Translate](translate.md).

## Snip and annotate

Press `Alt+A`. The screen freezes: hover a window and click, or drag an
area (`Enter` takes the full screen). A toolbar opens beside it to mark it up;
`Ctrl+C` or **Copy** puts it on the clipboard (original size, picture only),
ready to paste into an AI chat.

- More has Copy text, Ask AI and Translate for the area, Add to steps (several snips as one numbered image), Pin,
  Colour picker and Screen ruler. Long capture (scroll the page yourself) is its
  own button on the toolbar, just before More.
- Hide (Blur) defaults to *Soft*, a smooth content-free blur built only from the
  area's surroundings so the text under it can't be recovered (*Frost* and
  *Pixelate* are alternative secure styles; *Blur (look only)*, *Frosted* and
  *Progressive* are looks, not for secrets); Redact is a solid box, for when you
  want no trace at all.
  The active tool's options show in a slim row under the toolbar.
- Song search and pins are in
  **Settings > Labs**, off by default.

<p align="center">
  <img src="images/snip-toolbar.png" alt="Snip: a picked area with the grouped toolbar beside it." width="800">
</p>

Details: [Snip and annotate](snip-and-annotate.md).

**Just want the whole screen?** Press `Alt+Shift+S`: the screen under the mouse
is saved to your save folder, with nothing to pick (on Wayland: all screens, as
one picture).

## Customize

**Settings > Circle to Search**:

- **Selection**: snap to a box, or keep the shape you drew.
- **Text reading**: choose the text-reading engine and options.

**Settings > Appearance** has 15 themes (5 light, 10 dark) (pick a card: it sets the theme and its light or dark mode; until you pick one, OpenCircle follows Windows) and the Active Look screen borders shown while OpenCircle is open (Sapphire Glow is the default; the same colours outline a snip area), or Custom: your own colours, glow, dim, corners and a screen edge per mode.

**Glass** (same page): the bars, menus and cards show a soft blur of what is behind them, in your theme's colour. **How solid**
goes from 0 % (see-through) to 100 % (solid colour); **Widget style** shows the buttons in groups or the whole bar as one piece.
The record bar, messages and other small windows over your apps are glass on Windows 10 (version 1809 or later) and Windows 11,
and solid on Linux, on battery saver, or with transparency turned off in Windows.

**Settings > General > Tips**: turn one-time hints on or off (**Show tips**).

**Help** (`F1` in any OpenCircle window, the tray menu, or the foot of the sidebar) answers "what do you want to do?": each task has its steps, a short clip, **Try it now** and what to do when something goes wrong. Its search finds settings too, and works without internet.

The **bell** in the title bar lists a waiting update, downloads and the files you saved since OpenCircle started. The list is kept in memory only.

Feature pages in Settings open with a live preview clip at the top; click **Bigger** for a larger view. **Settings > Translate** lists your installed language pairs with **Update** and **Add a language pair**.

<p align="center">
  <img src="images/settings-appearance.png" alt="Settings > Appearance: the theme cards and the Active Look screen borders, Sapphire Glow marked Default." width="700">
</p>

**Settings > Labs** switches the unfinished features on (Song search,
Pins). They are off by default.

Changes save by themselves. Nothing needs a restart.

## Updates

With **Settings > General > Keep OpenCircle up to date** on, OpenCircle asks
GitHub for the latest release about twice a day. The request carries no
account or ID. A new release is downloaded in the background with its
checksums and a signature from the project, and is used only when the
signature checks out.

Nothing installs while you work. When a new version is ready, a small pill
above the tray says so (**Later** / **Restart now**), the tray icon gets a dot,
and the tray menu's first row is **Restart to update**. The update installs
when you press Restart now, when you quit OpenCircle or sign out, or after
your screen has been locked for a minute. If you installed OpenCircle with the
Setup, it installs only when you press Restart now: Windows asks once for
permission. After Restart now, OpenCircle comes back in a few seconds and
shows what's new.

On Linux packages (`.deb`, `.rpm`), OpenCircle does not replace itself. The
pill offers **Get it**, which opens the release page.

**Settings > General > Updates** shows what waits and when OpenCircle last
looked; **Check now** looks at once, on request.

## Settings and config file

Settings (tray icon, left-click) is the main OpenCircle window. Its pages: General, Appearance (Theme, Screen border, Widgets and motion), Circle to Search (with Text reading), AI and Search, Translate, Capture (Snip, Video, Audio and Studio), Shortcuts, Privacy & data (with History), About, and Help at the foot. `Ctrl+K` or `Ctrl+F` searches. It works with the keyboard too: `Tab` / `Shift+Tab` move through the
sidebar and the page, `Enter` / `Space` press, the arrow keys change a choice, `Esc` closes a menu or
a question. It writes a plain TOML file you may
also edit by hand:

- Windows: `%APPDATA%\opencircle\config.toml`
- Linux: `~/.config/opencircle/config.toml`

An invalid value falls back to its default with a warning in the log and never
crashes the app. API keys are never in this file.

## Troubleshooting

- **Nothing happens on the shortcut.** Another app may own that key; pick a
  different one in Settings. Snip's `Alt+A` may be held by another app (some
  screenshot tools use it): give Snip another key. On Windows, `Print Screen`
  belongs to the system unless you free it: see [Shortcuts](shortcuts.md). On Wayland see [Linux notes](linux-notes.md).
- **No tray icon on Linux.** Install AppIndicator support (Debian/Ubuntu:
  `libayatana-appindicator3-1`, Fedora: `libayatana-appindicator-gtk3`). The
  shortcuts and `opencircle capture` still work.
- **Something broke.** OpenCircle keeps a small log on your PC (see
  [Privacy](privacy.md)). The **Report a problem** flag in the main window's
  title bar opens a small window with **Copy diagnostics**, which puts a report
  (no keys, no folders) on your clipboard, and **Report a problem**, which opens a
  pre-filled GitHub issue in your browser. Nothing is sent by OpenCircle.
