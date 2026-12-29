# Snip and annotate

Take a screenshot, mark it up, and paste it into an AI chat in seconds. Snip is
one flow, whichever way you start it.

<p align="center">
  <img src="images/snip-toolbar.png" alt="Snip: an area is picked and marked with an arrow; the grouped toolbar sits below it." width="800">
</p>

## Take a snip

Press `Alt+A` (the default; change it in Settings > Shortcuts), choose **Snip**
in the tray menu, press the Snip button on
the bar (over a screen you already froze), or run `opencircle run snip`. The
screen freezes and a glow around its edge shows it is captured. Then:

- **Hover** a window: its whole frame is outlined, with its name and size. Click
  to take it. Scroll the wheel down to outline a part of it instead (a toolbar,
  a panel, a button; Windows), and back up to step out to the window.
  `Ctrl+C` over the outlined area copies it and closes Snip, without a click.
- **Drag** to draw your own area; its exact size is shown. Edges snap to windows
  and their parts; hold `Shift` to place them freely.
- **Press `Enter`** for the full screen (the screen under the pointer;
  `Shift+Enter` takes all screens as one picture). An area may cross screens.

The capture widget, at the main bar's spot (bottom centre by default; drag it by
its grip), chooses what the pick is for: **Picture | Video | Audio**, with
**Capture** (**Record** for Video and Audio) and a close **x**; `Esc` goes back to the main bar. Press `P`, `V` or
`A`, or `Tab` to go to the next one. Every pick starts on **Picture**. **Video** and **Audio** start a recording: see
[Record video and audio](#record-video-and-audio).

OpenCircle's own floating widgets (the Steps strip, a pin, the AI chat, a pill)
count as windows here: hover one and click to take it. They never appear in any
other capture. On Wayland there is no window list: a click takes the screen
under the pointer, like `Enter`.

**Snip with OpenCircle's own bar and chat in the picture.** When Snip starts over
the open overlay, the picture shows the screen as you see it: the bar and the
open AI chat are in it. Hover outlines them as windows, click picks them, and
Copy and Save work as usual (the AI chat is excluded from OS captures, so only
this route can take it).

**Snip a translated page.** With a translation on screen, Snip (the Snip button
in the translate pill, after the language chips, or `Alt+A`, or the tray) takes
the screen as you see it, translation included. Drag an area, or click or press
`Enter` for the screen; then mark it up, copy, save or add it to Steps as usual.

Everything also works with a finger or a pen on a touch screen. A loupe beside the pointer shows the pixels under it at 8x. `Esc` steps back one level: a drag is cancelled first, then the pick closes.

Once an area is picked, the edge glow goes away and the area gets a soft outline
with small handles. Drag the handles to resize, drag inside to move it, use the
arrow keys to nudge (`Shift` = 10 px, `Ctrl`+arrows resize).

The same flow starts from the bar's Snip button: if you had already selected an
area, that area is the pick.

## After the pick

A pick always opens the Snip toolbar beside the area. By default a pick
copies nothing: press `Ctrl+C` or **Copy** when you want it on the clipboard.
Turn **Copy when picked** on in **Settings > Capture > Snip** to copy the area at the
moment you pick it.

Copy and Save keep the capture's **original size**. Settings > Capture > Snip can scale
the long edge down to 1024, 1568 or 2048 px instead. Copy is the picture only;
text is copied by selecting it. Drag the size chip on the toolbar to drag the
picture straight into any app, on any screen.

**Timer** (Settings > Capture > Snip: Off / 3 s / 5 s / 10 s): the overlay hides and
counts down, so you can open a menu or a tooltip first.

**Mouse pointer** (Settings > Capture > Snip, off by default) draws the pointer into the
capture.

## The toolbar

One bar, in groups: a grip to move it, the size chip, **Select**, **Shapes**,
**Draw**, **Text**, **Hide** (blur and redact), **Colour**, **Undo**, **Pin**,
**Long capture**, **More**, **Copy** and **Save**. Click a tool to turn it on;
its options (outline, fill, size, and so on) show in a slim row under the
toolbar. Right-click the picked area for a short menu (**Copy**, **Save**,
**Pin to screen**, **Open in OpenCircle Studio**, **Copy text**, **Translate**,
**Ask AI**). `Esc` closes the toolbar.

**More** holds three actions on the picked area, then Open in Studio, Add to
steps, Share (Windows), Colour picker and Screen ruler:

- **Copy text** puts the text of the area on the clipboard.
- **Ask AI** opens the AI chat with the picture, drawings included (with no AI
  key the picture opens in Google in your browser, as Ask AI does from the bar).
- **Translate** translates the text in place inside the area; the row then says
  **Show original**. Copy, Save and drag-out give the translated picture.

Each of the three shows your own shortcut for the same action (Settings >
Shortcuts; by default `Ctrl+Shift+X`, `Ctrl+Shift+E`, `Alt+Shift+T`), and that
key acts on the area while Snip is open. The area is read once, when More opens.
Copy text and Translate read the capture under your drawing and never the parts
you hid with Blur or Redact (or that a Spotlight dims). During a long capture,
Copy text and Ask AI finish the capture first; Translate is off.

<p align="center">
  <img src="images/snip-more.png" alt="The More menu on the Snip toolbar." width="800">
</p>

Every tool has a key:

| Tool | Key |
|---|---|
| Select | `V` |
| Rectangle / Ellipse | `R` / `O` |
| Arrow (drag the middle to curve it) | `A` |
| Pen (rough shapes snap to clean ones) | `P` |
| Highlighter | `H` |
| Eraser (takes drawings off, never the picture) | `X` |
| Text | `T` |
| Callout | `C` |
| Numbered step | `N` |
| Hide (blur) | `B` |
| Redact | `K` |
| Spotlight (dims everything else) | `S` |
| Magnifier | `M` |

`Ctrl+Z` undoes, `Ctrl+Y` or `Ctrl+Shift+Z` redoes, `Ctrl+V` pastes a picture on the clipboard as an image, else its text (into
the text being typed, else as a new text). Annotations stay editable until you copy
or save. With a drawing tool a plain drag always draws; to move an annotation,
use **Select** or hold `Ctrl` and drag. A selected annotation shows only its own
small handles. OpenCircle remembers your last tool, colour, sizes and options.

**Hide (Blur) or Redact.** Hide covers what you don't want read, in Snip and in
the Studio alike. Its options row has:

- **Style.** *Soft* (the default) is a smooth, content-free blur built only from
  the surroundings just outside the hidden area (never from any hidden area);
  *Frost* is a calm background frost and *Pixelate* is a fine pixel mosaic. None
  of those three ever looks at the hidden text, so the text cannot be worked back
  out of them: every Hide in a picture shares one texture, so lines and
  overlapping strokes match. *Blur (look only)*, *Frosted* and *Progressive* (a
  blur that fades from one handle to the other; drag the two handles to change
  where it starts and ends) are **looks, not for secrets**: they blur what is
  there, and with a known font a blurred code can be recovered. They are never
  the default. Copy text and Translate skip every Hide, but **Ask AI receives
  the picture as you see it**: with a look style that is the blurred picture, so
  a look never keeps a secret from the AI you ask.
- **Shape.** *Brush* (a stroke with soft round ends, sized to the text line under
  it unless you pick a size; line help keeps it on its line, and sliding back
  along a held line un-hides what you left), *Rectangle* or *Ellipse* (hold
  `Shift` for a square or a circle; drag a corner handle to resize). Edges fade
  outward only, so what is inside the shape is always fully covered. **Hide this
  shape** (Snip: under the Hide options; the Studio: the Actions menu or the
  right-click menu) covers a selected rectangle, ellipse, pen stroke or arrow,
  or only its outline.
- **Strength.** Light, Medium or Strong (a quarter, a half, or one text height),
  the same at any zoom; the Studio also has a Custom slider. While Hide is the
  tool, `1`, `2`, `3` pick the strength and `Shift+B` picks the next style for the next Hide (an existing Hide is restyled by clicking a style card).

**Redact** is a solid box (or an ellipse, if you redact an ellipse), for when you
want no trace at all.

**Eraser.** Drag over a pen or highlighter stroke to take off only the part
under the brush; any other drawing it touches goes whole. Turn on **Whole
drawing** in its options to take a whole stroke at once. One `Ctrl+Z` brings
back everything one drag erased.

## OpenCircle Studio

OpenCircle Studio is a normal window for longer work on a picture: the same editor
as the Snip toolbar, with a rounded canvas, a
floating Steps card, and Studio Preferences in the Settings look. Open it from
the tray (**Studio**), the
Start menu or app grid, **Open in OpenCircle Studio** on the Snip toolbar (`Ctrl+E`,
or double-click the picked area; your drawings stay editable), "Open with" on an
image file, or a terminal: `opencircle studio [file]`. Only one Studio is open at a
time: opening it again brings it to the front and opens the new picture in it.

- **Open pictures:** `Ctrl+O` (pick several at once), drop files on the window, or
  `Ctrl+V` with a picture on the clipboard. File > Open recent and the start screen
  list your latest files.
- **Tools and options:** every tool is on the rail at the window's edge. The bar above
  the canvas always shows the colour, size, opacity and outline / fill (dimmed where a
  tool can't use them), then the tool's own options, then **Position** and
  **Actions**.
- **Select and copy:** click, `Shift`+click, drag a box or `Ctrl+A` to select drawings.
  `Ctrl+C` / `Ctrl+X` / `Ctrl+V` / `Ctrl+D` / `Delete` act on the selected drawings;
  with nothing selected `Ctrl+C` copies the whole picture. The **Copy** button and
  `Ctrl+Shift+C` always copy the whole picture. Right-click for the same actions.
- **Actions on the picture:** Copy text, Translate, Ask AI, Edit text (change the
  words in the picture) and Cut out (remove the background).
- **Steps:** the sidebar holds several pictures as numbered steps (**Add step** > Pictures, Paste or This picture,
  drop, paste; click a step to edit it, drag to reorder). **Export** writes the steps
  or one picture as images, or a walkthrough as GIF, MP4 or WebM with a transition
  (Cut, Crossfade, Slide, Push, Zoom or Wipe) of 0.3, 0.5 or 1 s; the sheet shows the
  file's expected size. The sidebar starts closed while there are no steps and opens with the first one; `Ctrl+B` hides or shows it.
- **Zoom:** the mouse wheel zooms the picture at the pointer, a middle-button drag or
  `Space`+drag pans, `Ctrl+=` / `Ctrl+-` zoom it, `Ctrl+0` fits, `Ctrl+1` shows 100 %.
  The Studio's own text and controls scale in Preferences > Appearance and the View menu.
- **Preferences:** `Ctrl+,` (File > Preferences, or Settings > Capture > Studio > Open Studio
  preferences): theme, where the Steps sidebar sits, saving and export defaults,
  copy and paste, editing, and every shortcut. Settings > Capture > Studio can keep unsaved
  work if OpenCircle closes unexpectedly (off by default).
- **Saving:** closing the window or opening another picture with unsaved drawings asks
  first: Don't save, Cancel or Save. `Esc` never closes the Studio.

**Cut out** first fills a plain background at once, with nothing downloaded. For
other backgrounds it can use a background-removal model (about 179 MB, from
`github.com/AmerAlreyahi/OpenCircle-models`, checked against a pinned checksum); it
asks before downloading, and runs on your PC. Your picture is never sent anywhere.

On Wayland a file can't be dropped on the window yet (use `Ctrl+O` or `Ctrl+V`).

## Long capture

For a page taller than the screen: pick the area, then the **Long capture** button (before More).
Scroll the page yourself (wheel, scrollbar or keys); OpenCircle stitches what
passes through the area into one tall image and shows the whole page so far
beside it. Start anywhere in the page: scroll down, up, or both in any order, and
the picture grows at both ends. Going over the same part again adds nothing twice, and bars that stay put (a site's
header, a chat's message box) are kept once. **Copy** or **Save** finishes it.

<p align="center">
  <img src="images/long-capture.png" alt="Long capture: the page so far appears beside the area, with its height." width="800">
</p>

It stops at 100,000 px by default (Settings > Capture > Snip > Long capture: 5,000 to
100,000), a little earlier on very wide screens. A picture taller than 65,535 px is
saved as PNG, because JPEG can't hold it. Nothing is scrolled for you, and only the area is grabbed.

On Wayland the page so far, with Copy, Save, Done and Cancel, shows in a small
pop-up beside the area, and the tray icon shows a record dot while it runs: see
[Linux notes](linux-notes.md#long-capture-on-wayland).

## Steps

**More > Add to steps** (`Ctrl+Enter`) puts the capture, with its annotations, on
a small floating strip and closes the overlay, so you can go to another window or
screen. Each next snip becomes the next numbered step. Click a step to copy it,
drag to reorder, double-click to edit it, `x` to delete. **Copy all**
(`Ctrl+Shift+C`) puts every step on the clipboard as one numbered image, handy
for explaining a process to an AI. Up to 12 steps; they are kept in memory only.

<p align="center">
  <img src="images/steps-strip.png" alt="The Steps strip: three numbered thumbnails and Copy all." width="420">
</p>


## Colour picker and screen ruler

- **Colour picker:** a loupe follows the pointer. Click copies the colour as
  `#RRGGBB`; `Shift`+click copies `rgb(r, g, b)`. The last eight colours stay in
  the toolbar for this run.
- **Screen ruler:** measure a line (any angle; `Shift` for 0/45/90), a run of
  like colour across or up and down, or a box. Sizes are in real pixels.
  `Ctrl+C` copies the reading.

Both are in More, and can have their own shortcut (unset by default: see
[Shortcuts](shortcuts.md)).

## Pin

**Pin** is one button on the toolbar (just before Long capture); `Ctrl+P` does the same. A click keeps the image on screen in a small always-on-top window. Hover the button and the row under the toolbar shows **Pin | Live pin** (your choice is remembered; Live pin only while Labs > Pins is on).
Drag it, scroll to zoom, hover for Copy, Save and Close; `Esc` or a double-click
closes it. **Live pin** (a Labs feature, Settings > Labs > Pins; Windows, over a live screen) keeps a
window's picked area updating live in a pin. On Windows, clicks pass through a
live pin by default so it stays out of your way; hold `Ctrl` over the pin to
move, zoom or click its controls (or use the pin's button / tray row to keep it
clickable).

## Record video and audio

Start with `Alt+Shift+R` (video) or `Alt+Shift+M` (audio), the **Record video**
and **Record audio** rows of the tray menu, or the **Video** and **Audio** choices
of the capture widget. Change the keys in Settings > Shortcuts.

**Video.** The pick screen opens: choose an area, a window or the full screen
(`Enter`). The pick does not start the recording: the bar opens **ready**, with
nothing recorded and the time standing still. Set up what you need (**Hide**, the
microphone, PC sound, size and frame rate), then press **Record** (or the record
key again): a 3, 2, 1 countdown runs and the bar records. `Esc` or the cross
cancels and keeps nothing. The countdown is **Off / 3 / 5 / 10 s** in
**Settings > Capture > Video**.

**Audio.** `Alt+Shift+M` starts at once, with nothing to pick. **Audio** in the
capture widget, then a click on **Record**, runs the same 3, 2, 1 first.

**While it records**, the bar at the top centre (drag it by its body) has:

- the red dot and the time, **Pause** / **Resume**, **Stop** and **Discard**;
- the **microphone**: click its icon to turn it on or off, click its name to pick
  a device; a level meter moves with your voice;
- **PC sound**, the sound your PC plays. It is off until you turn it on, and
  OpenCircle remembers your choice;
- in a **video** only: **Hide**, which covers an area, or one app's main window
  (it is followed when it moves). Covered pixels are painted out in every frame
  before the encoder sees them, so the file never holds them. **Show everything
  again** clears them. An app's dialogs and other windows are not followed. And
  the size and frame rate, with **Recording options** (frame rate 15, 30 or 60,
  show the mouse cursor, and the 3-2-1 countdown: Off, 3, 5 or 10 seconds);
- in **audio**: level bars instead. Audio has no Hide, size or frame rate.

Press the same record key again to stop and save.

**`Esc` steps back one level.** While you drag an area it cancels the drag. In a
chosen Video or Audio mode it goes back to the pick with the widget. During the
3, 2, 1 it goes back to the pick. On a plain pick screen it closes. While it
records or is paused, `Esc` does nothing. On Linux, when the whole screen is
recorded, the bar would be in the picture, so Pause, Resume, Stop, Discard and
the microphone are in the tray menu instead, and the tray icon shows a red dot
and the time.

**The border.** An area recording shows a thin line just outside the area, so you
can see what is recorded; it is dashed while paused. It is never in the file and
clicks pass through it. GNOME on Wayland does not allow it, so it is not shown
there.

**Quality.** **Settings > Capture > Video** sets **Resolution** (Original, 1080p or
720p; a smaller size shrinks the whole recording, nothing is cut off), **Frame
rate** (15, 30 or 60) and **Quality** (Small, Standard or High).

**After Stop** a small result widget appears. For a video it shows the first
frame with its length, **Play**, **Copy**, **Show in folder** (**Save** when it
is not saved yet), **Open with** (your system's own chooser) and **Delete**. Drag
the picture into another app to drop the file there. For audio it is a chip with
a waveform, **Play**, **Copy**, **Show in folder** (or **Save**) and **Delete**.
It goes away by itself after a while, but not while the pointer is on it or it
is playing. Once you drag it, it stays until you close it.

**Trim.** **Play** on a video, or the expand button on the audio chip, opens the
trim player. Set **Start** and **End**, then **Save trimmed** (replaces the file)
or **Save as copy** (a new file in your save folder). Both cut without re-encoding, so
they take seconds even on a long recording; the cut starts on the nearest key
picture before **Start**. `Esc` never closes it: with a changed range it asks "Discard
the trim?"; use Cancel or the close button.

**More ways to save.** The arrow beside **Save**, in the result widget and the trim
player, offers **Save as MP4**, **Save without sound**, **Save as GIF** (clips up to
60 seconds; 10 frames a second, at most 800 pixels wide), **Save sound only** and
**Exact cut (slower)**, which re-encodes so the cut starts exactly on **Start**. Each
writes a new file into your save folder and says where.

**Where it is saved.** With **Settings > Capture > Saving > Save recordings when they
stop** on (the default), Stop saves a video to `Videos/OpenCircle` and audio to
`Music/OpenCircle` by default (your system's Videos and Music folders, or `~/Videos/OpenCircle` and `~/Music/OpenCircle` on Linux when there are none; you can change both under Saving). The widget then
shows a "Saved to ..." link that opens the folder. With the setting off, it says
**Not saved** and **Save** writes the file. A recording you close without saving
goes to Recent captures when **Recent captures** is on (Settings > Privacy &
data), and is deleted, with a short **Undo** pill, when it is off. **Delete**
removes it at once.

**Formats.** Windows: MP4 (H.264 video, AAC sound), or `.m4a` for audio only.
Linux: MP4 when the x264 encoder is installed, else WebM (VP8 video, Opus
sound); audio only is `.ogg` (Opus). If a GStreamer plugin is missing, a card
says so.

A video needs about 2 GB of free disk to begin. If something goes wrong while it
records, what was recorded so far is kept.

## Save

**Save** (`Ctrl+S`) writes a PNG or JPEG where you choose, starting in the folder
from **Settings > Capture > Saving**. Nothing is written to disk until you save.

**Save full screen** (`Alt+Shift+S`) saves the screen under the mouse to that
folder at once, with nothing to pick: see [Shortcuts](shortcuts.md#defaults).

**Recent** (Settings > Privacy & data, off by default) keeps your last captures
on this PC only; turning it off deletes them.

## HDR screens (Windows)

On a screen in HDR, snips, long captures, recordings and live pins keep the
colours you see. The files are ordinary PNG, JPEG and MP4, so white and grey
highlights brighter than your screen's normal white become plain white.
