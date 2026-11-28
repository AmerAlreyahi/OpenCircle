<p align="center">
  <img src="../images/snip-toolbar.png" alt="Snip: an area of a page is picked, with an arrow drawn on it and the grouped toolbar below." width="800">
</p>

# Snip

Take a screenshot, mark it up, and paste it into an AI chat or any app in seconds.

## How to

1. Press `Alt+A`. The screen freezes and a glow round its edge shows it is captured.
2. Hover a window and click it, or drag to draw your own area. Roll the mouse wheel up to step out from the window to the whole screen under the pointer (click takes it; wheel down steps back in). `Enter` takes the full screen.
3. The toolbar opens beside the picked area. Nothing is copied until you press `Ctrl+C` or **Copy** (Settings > Snip > **Copy when picked** copies at the pick).
4. Mark it up if you like: click a tool, then drag on the picture.
5. Press **Copy** to copy it again with your marks, or **Save** to write it to a file. `Esc` closes the toolbar.

## Shortcuts

| Shortcut | What it does |
|---|---|
| `Alt+A` | Start Snip (change it in Settings > Shortcuts) |
| `Alt+Shift+R` / `Alt+Shift+M` | Record video / Record audio |
| `Enter` / `Shift+Enter` | Full screen of the pointer's screen / all screens as one picture |
| Arrow keys | Nudge the area (`Shift` = 10 px, `Ctrl`+arrows resize) |
| `V` `A` `P` `T` `B` | Select, Arrow, Pen, Text, Blur |
| `Ctrl+C` / `Ctrl+S` | Copy / Save |
| `Ctrl+Z` / `Ctrl+Shift+Z` | Undo / Redo |
| `Ctrl+Enter` | Add to steps |
| `Esc` | Clear the area, then close |

All tool keys are in [Snip and annotate](../snip-and-annotate.md).

## More than a screenshot

<p align="center">
  <img src="../images/snip-more.png" alt="The More menu: Add to steps, Share, Colour picker, Screen ruler." width="800">
</p>

- **Long capture** for a page taller than the screen. Pick the area, then press the **Long capture** button (just before More) and scroll the page yourself; OpenCircle stitches it into one tall image and shows the page so far beside the area. **Copy** or **Save** finishes it.

<p align="center">
  <img src="../images/long-capture.png" alt="Long capture in progress: the area is on the left, the page so far is shown as a narrow picture at the right with its height." width="800">
</p>

- **Steps** (**More > Add to steps**) puts a capture on a slim strip at the screen edge so you can go to another window and snip the next step. **Copy all** puts every step on the clipboard as one numbered image.

<p align="center">
  <img src="../images/steps-strip.png" alt="The Steps strip with three numbered thumbnails and a Copy all button." width="420">
</p>

- **Colour picker** (click copies `#RRGGBB`) and **Screen ruler** (measure in real pixels) are in More and can have their own shortcut.
- **Pin** (a button on the toolbar, before Long capture; `Ctrl+P`) keeps the picture on top of your windows. Hover it and the row under the toolbar offers **Pin | Live pin**; your choice is remembered and a click on the button does it. **Live pin** shows only while Settings > Labs > Pins is on (on Windows, clicks pass through it by default; hold `Ctrl` over the pin to use it). **Share** (More) opens Windows' share sheet.
- **Right-click menu:** right-click the picked area for Copy, Save, Pin to screen, Open in Studio, Copy text, Translate and Ask AI.
- **Blur** is a fine pixel mosaic that hides text for good. **Redact** is a solid box.
- **Snip a translated page:** with a translation on screen, the Snip button in the translate pill (or `Alt+A`) takes the page as translated.
- OpenCircle's own floating widgets (Steps strip, pin, AI chat, pills) can be picked like any window by hovering and clicking.

## Record video and audio

- Press `Alt+Shift+R` (or **Record video** in the tray) to pick an area, window or full screen, then press **Record** on the bar. Press `Alt+Shift+M` (or **Record audio**) to record audio right away.
- The draggable top bar has the timer, **Pause / Resume**, **Stop**, **Discard**, mic toggle and device picker, PC sound toggle, and **Hide** blur zones (hide an area or an app's main window before recording or while paused). On Linux whole-screen recording, controls move to the tray.
- After **Stop**, hover the corner thumbnail (or audio waveform chip) for **Copy**, **Save** and **Open with**, or drag it straight into another app. Windows saves MP4 / `.m4a`; Linux saves MP4 (with x264) or WebM / `.ogg`.

## Tips

- Copy and Save keep the capture's original size. **Settings > Snip** can scale the long edge down instead, set a timer, or draw the mouse pointer in.
- Drag the size chip on the toolbar into any app to drop the picture there.
- If `Alt+A` is taken by another app (some screenshot tools use it), give Snip another key in Settings > Shortcuts.

## Limits

- On Wayland there is no window list: drag an area, or click to take the screen under the pointer. Long capture there shows the page so far in a small pop-up beside the area. See [Linux notes](../linux-notes.md).
- Share is Windows only.
- Long capture scrolls down only, and an area across screens is captured on the screen that holds most of it.
- Steps hold up to 12 captures and live in memory only.

---

[Previous: Save and copy](save-and-copy.md) · [Next: Install OpenCircle](install.md) · [All features](README.md) · [Back to README](../../README.md)
