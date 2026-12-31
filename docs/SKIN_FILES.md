# Skin files

Back to [README.md](../README.md)

A skin file sets the colours of DJCraft. It changes colours, card decoration and backdrop;
it does not move or reshape anything, and it cannot run anything. Skins with images are
planned separately, see [BITMAP_SKINS_PLAN.md](BITMAP_SKINS_PLAN.md).

## Using one

1. Put the `.json` file into `%LOCALAPPDATA%\djcraft\skins\`.
2. In DJCraft open Settings (`Ctrl+,`), find **Skin files** and press **Reload**.
3. Click the skin. It also appears at the end of the skin list in the top bar.

`djcraft --skin <file name without .json>` starts with that skin for one run.

If the file is removed later, DJCraft shows the default colours and the picker says
"Skin file missing".

## Making one

In Settings, **Save the current skin as a file** writes `my-skin.json` with the colours in
use. Edit it in any text editor, then press **Reload**.

```json
{
  "djcraft_skin": 1,
  "name": "My Midnight Booth",
  "author": "",
  "light": false,
  "colors": {
    "canvas": "#05070A",
    "chassis": "#0E1218",
    "card_fill": "#141A22",
    "card_border": "#2A3442",
    "text_primary": "#F2F6FA",
    "text_secondary": "#9FB0C3",
    "deck_a": "#22D3EE",
    "deck_b": "#F472B6",
    "deck_c": "#A3E635",
    "deck_d": "#FB923C",
    "knob_body": "#1B222C",
    "knob_track": "#0A0D12",
    "fader_slot": "#0A0D12",
    "fader_cap": "#E5EAF0",
    "pads": ["#EF4444", "#F97316", "#EAB308", "#22C55E",
             "#06B6D4", "#3B82F6", "#8B5CF6", "#EC4899"]
  },
  "card_decoration": "NeonGlow",
  "backdrop": "SparkleClub"
}
```

The colour values above are an illustration of the shape; a file saved from DJCraft holds
the exact values of the skin it was saved from.

| Field | Meaning |
| :--- | :--- |
| `djcraft_skin` | Format version, `1` |
| `name` | Shown in the picker, up to 60 characters |
| `author` | Optional, shown when hovering the skin in Settings |
| `light` | `true` for a light skin (dark text on bright surfaces) |
| `colors` | Fourteen colours as `#RRGGBB` and `pads` with exactly eight |
| `card_decoration` | Optional: `Clean`, `DropShadow`, `NeonGlow`, `OrnateDoubleBorder`, `CurvedSideBar` |
| `backdrop` | Optional: a backdrop of the `BG` list, e.g. `Solid`, `SparkleClub` |

## Skins with images

A skin can paint controls from an image: rotary knobs, channel and pitch faders, the
crossfader, performance pads, jog platters, card backgrounds and the buttons of the console.
Meters, waveforms and text are always painted by DJCraft, and so are the buttons outside
the console (menus, Settings, crates, setup). A control the skin names no image for keeps its
painted shapes, so a skin can start with one control. The plan for the rest is in
[BITMAP_SKINS_PLAN.md](BITMAP_SKINS_PLAN.md).

Such a skin is a folder instead of a single file:

```
%LOCALAPPDATA%\djcraft\skins\my-skin\
    skin.json     as above, with "djcraft_skin": 2 and an "art" entry
    atlas.png     one PNG that holds all the graphics
```

To get a working example, press **Add the sample skin with images** in Settings (or start
with `djcraft --sample-skin`). It writes the folder `sample-steel-console` with images that
DJCraft draws itself. Replace `atlas.png` with your own art and press **Reload**.

Three art sets are built in. They are in the skin list from the start and need no file:

- `warm-vintage`, **Warm Vintage**: walnut plates, a brass inlay, cream knobs and fader
  caps, bakelite keys and a record with a cream label, all drawn by code.
- `warm-vintage-3d`, **Warm Vintage (3D)**: the same skin with its knob, keys, pads, fader
  caps, card plate and record modelled and rendered in Blender. It uses the same regions
  and colours, so the two can be compared piece by piece. The script that renders it is
  `tools/skin-art/warm_vintage_3d.py` (`blender -b -P tools/skin-art/warm_vintage_3d.py -- <folder>`).
- `warm-vintage-painted`, **Warm Vintage (painted)**: the rendered pieces repainted in
  gouache by an image model. The script `tools/skin-art/warm_vintage_painted.py` hands each
  piece of the rendered atlas to FLUX.2 klein 4B (Apache-2.0) in a ComfyUI that runs on
  your machine, cuts the answer back to the outline of the rendered piece and brings it to
  the same brightness, so regions, colours and text contrast stay those of the other two
  sets. Nothing is sent to a service.

`djcraft --skin <name>` picks one for a single run. To change one, choose it and press
**Save the current skin as a file**: that writes the folder `my-skin` with `skin.json` and
`atlas.png` (1024 x 640). A folder in the skins folder that has the name of a built-in set
is used instead of it.

```json
"art": {
  "scale": 2,
  "knob":       { "body": [0, 0, 128, 128], "pointer": [128, 0, 128, 128] },
  "fader":      { "track": [432, 64, 24, 64], "track_slice": [0, 12, 0, 12],
                  "cap": [320, 64, 56, 32] },
  "crossfader": { "track": [320, 100, 64, 24], "track_slice": [12, 0, 12, 0],
                  "cap": [384, 64, 36, 56] },
  "pad":        { "off": [256, 0, 64, 56], "on": [320, 0, 64, 56],
                  "hover": [384, 0, 64, 56], "pressed": [448, 0, 64, 56],
                  "slice": [16, 16, 16, 16] },
  "platter":    { "disc": [0, 128, 256, 256], "overlay": [256, 128, 256, 256] },
  "card":       { "fill": [256, 64, 64, 64], "slice": [24, 24, 24, 24] },
  "button":     { "off": [0, 384, 64, 40], "on": [64, 384, 64, 40],
                  "hover": [128, 384, 64, 40], "pressed": [192, 384, 64, 40],
                  "slice": [12, 12, 12, 12] }
}
```

Two kinds of numbers:

- A **region** is `[x, y, width, height]` in pixels of `atlas.png`.
- A **slice** is `[left, top, right, bottom]`: border widths in pixels inside a region.
  When the region is stretched, the borders keep their size and only the middle grows, so
  corners and edges stay crisp at any size. Leave it out to stretch the whole region.

Level meters have no image. Their well is `fader_slot`, their rim `card_border` and their
unlit segments a mix of the two; green, amber and red stay as they are. A light skin gets
a dark well in the hue of its fader slots.

`scale` says how many image pixels make one point at 100% zoom (1 to 4, default 2). Caps
and tracks are drawn at their own size: a 56 x 32 pixel cap at scale 2 is 28 x 16 points.
Draw at scale 2 or more so the art stays sharp when zoomed and on dense screens.

| Entry | What to draw |
| :--- | :--- |
| `knob.body` | The cap. Stays still. Fitted to the knob (34 points across), so use a square |
| `knob.pointer` | The value mark, pointing straight up on a clear background, same size as the body. DJCraft turns it. The coloured value arc is still painted |
| `fader.track` | The groove of an upright fader. Stretched along the travel; its width comes from the image |
| `fader.cap` | The cap of an upright fader, at its own size. The coloured level bar is still painted |
| `crossfader.track`, `crossfader.cap` | The same, lying down |
| `pad.off`, `pad.on` | A pad, dark and lit, **in greys**: DJCraft multiplies the image by the colour of the pad, so white becomes the full pad colour. Label text is black on a lit pad and the primary text colour on a dark one, so keep `on` bright and `off` dark |
| `pad.hover`, `pad.pressed` | Optional. Without them a hovered pad shows `off` and a pressed pad shows `on` |
| `platter.disc` | The turning part, with its mark pointing right. Fitted to the platter, so use a square. The ring that shows play and scratch, the hub and the tempo are still painted; the hub takes the colour of `fader_slot`, the resting ring that of `card_border` |
| `platter.overlay` | Optional. Lies still on top of the disc: light on the grooves, for example |
| `card.fill` | The background of cards. Stands in for fill, border, shadow and card decoration. Card opacity from Settings still applies. With `"tile": true` next to `fill` the middle and the edges are repeated at their own size instead of stretched, every second copy mirrored so that no seam shows whatever the image is: use it for wood, leather, brushed metal or any plate with a texture |
| `button.off` | A console button that is not lit (CUE, LOAD, an FX unit that is off), drawn in the colours you want. Stretched to the size of each button, so give it a `slice`. Its text is the primary text colour: keep the image close to `card_fill` |
| `button.on` | A lit button (PLAY, PFL on, a set hot cue, REC), **in greys**: DJCraft multiplies it by the colour of that button, as with pads. A pressed lit button is the same image, darker |
| `button.hover`, `button.pressed` | Optional, for buttons that are not lit. Without them they show `off` |

Leave two clear pixels between a shape and the edge of its region; otherwise the
neighbouring region can bleed in when the image is scaled.

The text checks look at the colours in `skin.json`, not at the image. If your card image
is much lighter or darker than `card_fill`, text on it can be hard to read: keep the two
close.

Extra checks for these skins: `art` needs format 2 and a folder; `atlas.png` must be a PNG
of at most 4096 x 4096 pixels and 16 MB; every region must lie inside the image; a slice
must leave a middle.

## Checks on load

A file is not loaded, and Settings says why, when:

- it is not valid JSON in this shape, or `djcraft_skin` is not `1`;
- a colour is not `#RRGGBB`, or `pads` does not hold eight colours;
- the name is empty;
- `text_primary` has a contrast ratio below 4.5 against `card_fill` or `chassis`, or
  `text_secondary` below 3.0. A skin nobody can read in a dark booth is refused;
- the file is larger than 64 KB.

All nine built-in skins pass these checks when saved as files.
