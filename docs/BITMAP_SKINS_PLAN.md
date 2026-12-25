# Bitmap skins for DJCraft: plan

Status: 2026-12-24. Phases 1 and 2 are built (loader, texture, nine-slice, art for knob,
faders, crossfader, pads, platter and cards, sample skin with stand-in art drawn by code);
see `docs/SKIN_FILES.md`. Buttons followed: the console buttons (deck transport, hot cue
row, mixer, effects, sampler and video strip) go through `skin_button.rs` and take `button`
art; buttons of menus, Settings, crates and setup stay plain. Frame time was measured on
2026-12-25 (section 7, phase 2). Phase 3 is built: Sandra chose all three art routes as
separate, switchable skins and "warm vintage" as the look of the first. The vector set is
built (`skin_vintage.rs`, skin `warm-vintage`, drawn by code). The 3D-rendered set is built
too (skin `warm-vintage-3d`, same regions and colours, rendered by
`tools/skin-art/warm_vintage_3d.py` in Blender 5.3, atlas kept in
`crates/djcraft-app/assets/skins/`). The painted set is built too (`warm-vintage-painted`, `tools/skin-art/warm_vintage_painted.py`: FLUX.2 klein 4B in ComfyUI repaints each rendered piece, outlines are kept). Card plates can be tiled (`tile`, mirrored repeats) and meters, platter hub and resting ring follow the skin colours. The three sets are built in and listed without a file on disk. Phases 4 and 5 are not built. Asked by Sandra: "plan a possible rebuild of
the virtual dj bitmap based skinning (read the vdj docs). we would make a pretty set of our
own. the bitmaps would overlay the egui? how could that work?"

Basis: VirtualDJ's public Skin SDK 8 wiki pages (index, positioning, element properties,
button, slider, panel, textzone, visual, define, stack, group, draws) and its EULA, read on
2026-12-24. Pages not read: deck, split panel, split window, fonts, browser, songpos.

## 1. Answer first

- The bitmaps do not lie over egui. Each control paints a region of one skin image where it
  paints circles and rectangles today. egui keeps doing layout, mouse and keyboard handling
  and text. Nothing sits on top of anything, so nothing can swallow a click.
- We do not read VirtualDJ skin files. We take the idea (one image, a list of regions per
  control state) and define our own small format for DJCraft's own controls, with our own
  artwork.
- First step is small: knobs, faders, crossfader, pads and buttons painted from an image
  inside the layout DJCraft already has. A freely placed, pixel-fixed console (what a
  VirtualDJ skin really is) is a second, much larger step and should only start once the
  first one looks good.

## 2. How VirtualDJ does it (from its docs)

- A skin is a zip with one PNG and one XML file. The PNG holds the background at the top
  and the graphics for every state of every control below it.
- The XML places each element by pixel position and size in a fixed-size window, and gives
  each state (`up`, `down`, `over`, `selected`, ...) as coordinates into the PNG.
- Elements: button, slider (also used as knob and XY pad), text zone, visual (meters,
  rotation, position), shapes, a browser family, and containers (group, panel, deck, stack).
- Behaviour is bound by script strings (`action`, `query`, `visibility`) in VirtualDJ's own
  script language. A panel shows or hides by such a script.
- Reuse: `define` templates with placeholders, used by `class`.
- Resizing: two "breaklines" mark where the window may stretch (the browser area). The rest
  is fixed pixels.
- Newer skins can draw states as vector shapes (circle, square, gradient) instead of image
  regions.

## 3. What we take and what we leave

| VirtualDJ | DJCraft |
| :--- | :--- |
| One image plus a text file, zipped | Same idea: `atlas.png` + `skin.json` in a folder or zip |
| States as regions of the image | Same |
| Pixel-placed elements in a fixed window | Phase 1: no, controls stay where DJCraft's layout puts them. Phase 3: optional |
| Script strings for behaviour | No. Controls are named (`play`, `cue`, `eq_high`, ...) and DJCraft's own commands stay behind them. A skin file cannot run anything |
| Their XML, their element names | No. Own JSON format, no compatibility |
| Their artwork and community skins | No. Those belong to their authors |
| Breaklines | Nine-slice stretching for panels and buttons |

Why no file compatibility: a VirtualDJ skin is tied to that product's script language and
its set of elements, so reading one means rebuilding a large part of that product. The EULA
read on 2026-12-24 covers the software and says nothing about skins or the format; we are
not lawyers and take no position on it. Not reading their files and not using their
artwork keeps us clear of the question.

## 4. How it works in egui

Today (`crates/djcraft-app/src/widgets.rs`): `rotary_knob`, `vertical_fader`,
`club_crossfader`, `performance_pads_grid`, `paint_platter` each reserve a rectangle with
`ui.allocate_...`, read the interaction from the returned response, and paint with
`ui.painter()` using colours from `SkinPalette`.

With a bitmap skin the first two steps stay as they are. Only the painting changes:

```
let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
// ... value changes from response, as today ...
match skin.art(Control::Knob, state) {
    Some(region) => painter.image(skin.texture, rect, region.uv, Color32::WHITE),
    None => /* today's vector painting */,
}
```

- The atlas is loaded once with `ctx.load_texture` (already used for the video preview).
  egui draws any part of a texture into any rectangle; that is one textured quad per
  control, cheaper than today's arcs.
- Hit testing stays egui's rectangle. A round knob with a square hit area is what we have
  now.
- A control the skin has no art for falls back to vector painting, so a skin can start with
  three controls and grow.
- Text, waveforms, meters' moving parts, the Camelot wheel and all lists stay painted by
  code. A skin gives them colours (the palette of a skin file, see `docs/SKIN_FILES.md`)
  and, for panels, a background.

Moving parts:

- Knob: either a film strip (N frames in a row, frame = value) or a body image plus a
  pointer image that is rotated. egui can rotate a textured mesh, so the pointer variant
  needs one image and stays sharp. Recommended: body + rotated pointer, film strip as an
  option for artists who render knobs in 3D.
- Fader and crossfader: track image (nine-slice, so any length works) and a cap image moved
  along it.
- Button and pad: one region per state: `off`, `on`, `hover`, `pressed`, and for pads a
  tint by the pad colour so one grey pad image serves all eight colours.
- Platter: disc image rotated by playback position, plus a fixed overlay for highlights.
- Meter: `off` strip and `on` strip; the `on` strip is drawn clipped to the level.

Sharpness and zoom: DJCraft zooms with Ctrl + mouse wheel and runs on high-DPI screens. A
fixed-pixel image blurs when scaled up. So the art is authored at 2x the size at 100% zoom,
drawn with linear filtering, and panels and tracks are nine-slice so they stretch without
smearing. An optional `atlas@3x.png` can serve 4K touch screens later.

## 5. Proposed format

A folder (or zip) in `%LOCALAPPDATA%\djcraft\skins\<name>\`:

```
skin.json     colours as in a skin file today, plus "art"
atlas.png     all graphics, at 2x
preview.png   optional, for the picker
LICENSE.txt   who made the art and under which terms
```

```json
{
  "djcraft_skin": 2,
  "name": "Brushed Steel",
  "author": "...",
  "light": false,
  "colors": { "...": "as in format 1" },
  "art": {
    "scale": 2,
    "knob":       { "body": [0, 0, 128, 128], "pointer": [128, 0, 128, 128],
                    "sweep_degrees": 270 },
    "fader":      { "track": [0, 128, 48, 400], "track_slice": [0, 24, 0, 24],
                    "cap": [48, 128, 96, 56] },
    "crossfader": { "track": [...], "track_slice": [...], "cap": [...] },
    "pad":        { "off": [...], "on": [...], "hover": [...], "pressed": [...],
                    "slice": [16, 16, 16, 16], "tint": true },
    "button":     { "off": [...], "on": [...], "hover": [...], "pressed": [...],
                    "slice": [12, 12, 12, 12] },
    "platter":    { "disc": [...], "overlay": [...] },
    "card":       { "fill": [...], "slice": [24, 24, 24, 24] }
  }
}
```

Regions are `[x, y, width, height]` in atlas pixels. Every entry under `art` is optional.
Format 1 files (colours only) stay valid; format 2 adds `art`.

Limits checked on load, as for skin files today: sizes inside the atlas, atlas at most
4096 x 4096 (64 MB of video memory), files under a size cap, text contrast as today. A
skin that fails a check is not loaded and the settings say why.

## 6. Our own set

One skin made well beats nine made in a hurry. Proposal: one dark hardware-look skin
("brushed steel" or similar) and one light one, so the light-mode contrast rule is covered.

How the art gets made is Sandra's choice:

1. Drawn as vector (SVG) per control and rendered to the atlas by an `xtask` step. Sources
   stay editable and any scale can be rendered. Needs an SVG renderer as a build-time
   dependency only.
2. Rendered from 3D (knobs and caps look best this way), exported as film strips.
3. Painted by hand or generated, then cleaned up. Fastest, hardest to keep consistent.

Whatever the route, the repository holds sources and a licence note for every image.

## 7. Phases

Each phase ends with something that can be looked at.

1. **Engine and one control.** Loader for format 2, texture handling, nine-slice and
   rotated drawing helpers, knob painted from art. Check: unit tests for the loader and
   region maths; screenshots at 100% and 200% zoom, dark and light; the knob still answers
   to drag, wheel, double-click and arrow keys exactly as before.
2. **The hardware controls.** Fader, crossfader, pads, transport buttons, platter, card
   backgrounds. Check: every control falls back to vector when its art is removed from the
   file; frame time measured before and after on the busiest workspace.
   Measured 2026-12-25 with `--frame-times 240`, release build, live workspace, demo deck
   playing, processor time per frame without the wait for the display (the time the graphics
   card needs is not in it). Mean of two runs: Carbon Deck 2.9 ms, Baroque Gold 3.0,
   Warm Vintage 2.8, 3D 2.8, painted 2.9; p95 between 3.6 and 4.4. Four-deck layout: Carbon
   Deck 3.1, painted 3.1. Images cost nothing that can be measured.
3. **First art set.** The two skins of section 6, shipped as files next to the built-in
   ones. Check: screenshots of every workspace in both.
4. **Gallery** (the earlier idea): an index file in a public repository, a picker that
   downloads a skin folder after showing author, licence and preview. Check: a tampered or
   oversized download is refused.
5. **Optional: free layout.** A skin places decks, mixer and browser itself in a fixed
   canvas with stretch zones, as VirtualDJ skins do. This replaces the layout code of a
   workspace, needs a design tool or much hand-written JSON, and fights with zoom, touch
   mode and the 2/4 deck switch. Only if phases 1 to 3 leave a real wish for it.

Rough size: phase 1 about two work blocks, phase 2 two to three, phase 3 depends on the art
route, phase 4 one to two, phase 5 larger than 1 to 4 together.

## 8. Risks and open points

- **Art is the hard part, not code.** An engine with ugly bitmaps looks worse than today's
  vector controls.
- **`widgets.rs` is 1,569 lines.** Phase 1 should move the control painters into their own
  module first, or the change is unreadable.
- **Text on art.** Labels painted on a textured button need the same contrast rule the
  colour skins have; the check has to sample the art, not just a colour.
- **Colour-blind and high-contrast use.** State must never be shown by image hue alone;
  `on` and `off` art must differ in brightness or shape.
- **Downloaded skins are files from strangers.** They are data only (no scripts), size
  capped, and only decoded as PNG; the gallery shows the licence before installing.
- **Not read:** VirtualDJ's deck, split panel and browser pages. They matter only for
  phase 5.

## 9. Decisions needed from Sandra

1. Go for phases 1 and 2 (painted controls in the existing layout)?
2. Art route: vector sources, 3D renders, or painted?
3. Which look for the first skin?
