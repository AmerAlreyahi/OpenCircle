<p align="center">
  <img src="../images/snip-toolbar.png" alt="Snip: an area of a page is picked, with an arrow drawn on it and the grouped toolbar below." width="800">
</p>

# Snip

Take a screenshot, mark it up, and paste it into an AI chat or any app in seconds.

## How to

1. Press `Alt+A`. The screen freezes and a glow round its edge shows it is captured.
2. Hover a window and click it, or drag to draw your own area. Roll the mouse wheel up to step out from the window to the whole screen under the pointer (click takes it; wheel down steps back in). `Enter` takes the full screen. In a hurry: `Ctrl+C` copies what is outlined and closes Snip, no click needed.
3. The toolbar opens beside the picked area. Nothing is copied until you press `Ctrl+C` or **Copy** (Settings > Capture > Snip > **Copy when picked** copies at the pick).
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
| `Esc` | Step back one level: cancel a drag, then close |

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

- Press `Alt+Shift+R` (or **Record video** in the tray) to pick an area, window or full screen; the bar opens ready, and Record starts a 3-2-1 countdown (Off / 3 / 5 / 10 s in Settings > Capture). Press `Alt+Shift+M` (or **Record audio**) to record audio right away. In the capture widget (**Picture | Video | Audio**), `V` and `A` choose the mode.
- The draggable bar at the top centre has the timer, **Pause / Resume**, **Stop**, **Discard**, the microphone (on / off, device list), PC sound (off until you turn it on). A video also has **Hide**, which covers an area or an app's window in the recording, and the size and frame rate; audio has level bars instead. On Linux, when the whole screen is recorded, the controls move to the tray.
- After **Stop**, a small widget shows the first frame (or an audio waveform) with **Play**, **Copy**, **Show in folder** (or **Save**), **Open with** (video) and **Delete**. Drag a video out of it into another app.
- **Play** on a video (or the audio chip's expand button) opens the trim player: Start / End, **Save trimmed**, **Save as copy**.
- Videos are saved to `Videos/OpenCircle`, audio to `Music/OpenCircle` by default; change both in Settings > Capture > Saving. Windows records MP4 / `.m4a`; Linux records MP4 (with x264) or WebM, and `.ogg` for audio. More in [Snip and annotate](../snip-and-annotate.md#record-video-and-audio).

## Tips

- Copy and Save keep the capture's original size. **Settings > Capture > Snip** can scale the long edge down instead, set a timer, or draw the mouse pointer in.
- Drag the size chip on the toolbar into any app to drop the picture there.
- If `Alt+A` is taken by another app (some screenshot tools use it), give Snip another key in Settings > Shortcuts.

## Limits

- On Wayland there is no window list: drag an area, or click to take the screen under the pointer. Long capture there shows the page so far in a small pop-up beside the area. See [Linux notes](../linux-notes.md).
- Share is Windows only.
- Long capture on Wayland grows down only when the area fills the screen (its pop-up covers the top). An area across screens is captured on the screen that holds most of it.
- Steps hold up to 12 captures and live in memory only.

---

[Previous: Save and copy](save-and-copy.md) · [Next: Install OpenCircle](install.md) · [All features](README.md) · [Back to README](../../README.md)
