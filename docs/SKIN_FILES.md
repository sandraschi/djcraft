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
| `card_decoration` | Optional: `Clean`, `DropShadow`, `NeonGlow`, `OrnateDoubleBorder`, `LcarsBracket` |
| `backdrop` | Optional: a backdrop of the `BG` list, e.g. `Solid`, `SparkleClub` |

## Skins with images

A skin can paint controls from an image. So far this covers the rotary knobs; every other
control keeps its painted shapes. The plan for the rest is in
[BITMAP_SKINS_PLAN.md](BITMAP_SKINS_PLAN.md).

Such a skin is a folder instead of a single file:

```
%LOCALAPPDATA%\djcraft\skins\my-skin\
    skin.json     as above, with "djcraft_skin": 2 and an "art" entry
    atlas.png     one PNG that holds all the graphics
```

```json
"art": {
  "knob": { "body": [0, 0, 128, 128], "pointer": [128, 0, 128, 128] }
}
```

- A region is `[x, y, width, height]` in pixels of `atlas.png`.
- `body` is the knob cap. It stays still.
- `pointer` is the mark that shows the value, drawn pointing straight up on a clear
  background. DJCraft turns it around the centre of the region.
- Both are fitted to the knob cap (34 points across at 100%), so use square regions of the
  same size. 128 pixels stays sharp up to about 375% (zoom times screen scale).
- The coloured value arc around the knob is still painted by DJCraft, in the colour of the
  deck.

To get a working example, press **Add the sample skin with images** in Settings (or start
with `djcraft --sample-skin`). It writes the folder `sample-steel-knobs` with a knob image
that DJCraft draws itself. Replace `atlas.png` with your own art and press **Reload**.

Extra checks for these skins: `art` needs format 2 and a folder; `atlas.png` must be a PNG
of at most 4096 x 4096 pixels and 16 MB; every region must lie inside the image.

## Checks on load

A file is not loaded, and Settings says why, when:

- it is not valid JSON in this shape, or `djcraft_skin` is not `1`;
- a colour is not `#RRGGBB`, or `pads` does not hold eight colours;
- the name is empty;
- `text_primary` has a contrast ratio below 4.5 against `card_fill` or `chassis`, or
  `text_secondary` below 3.0. A skin nobody can read in a dark booth is refused;
- the file is larger than 64 KB.

All nine built-in skins pass these checks when saved as files.
