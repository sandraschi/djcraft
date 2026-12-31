# Asset attribution

Every non-code asset in this repository is listed here with its author, source and licence. `cargo xtask assets` (part of `cargo xtask ci`) fails if an asset file is missing from this table.

**Policy (mandatory):** DJCraft contains no proprietary vendor iconography, images, templates, themes, sounds, fonts or other assets. Every asset is original work by DJCraft contributors or openly licensed material on the storytold/craft-contrib licence allowlist.

| Asset | Author | Source | Licence | Notes |
|---|---|---|---|---|
| `docs/brochure/djcraft-brochure.pdf` | DJCraft contributors | created for DJCraft | MIT OR Apache-2.0 | domain brochure |
| `docs/images/live-console-battle.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | Battle Console dark theme screenshot |
| `docs/images/booth-crate-split.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | Booth + Crate split workspace screenshot |
| `docs/images/live-console-shocking-pink-4deck.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | 4-Deck Shocking Pink theme screenshot |
| `docs/images/daylight-booth.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | Daylight Booth light theme screenshot |
| `docs/images/crates-gig-prep.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | 2-pane Crates & Gig Prep screenshot |
| `docs/images/djcraft-battle.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | Battle theme screenshot |
| `docs/images/djcraft-crates.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | Crates view screenshot |
| `docs/images/djcraft-starship.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | Starship Console skin screenshot |
| `docs/images/djcraft-settings.png` | DJCraft contributors | captured from DJCraft | MIT OR Apache-2.0 | Settings window screenshot |
| `crates/djcraft-app/assets/skins/warm-vintage-3d/atlas.png` | DJCraft contributors | rendered in Blender by `tools/skin-art/warm_vintage_3d.py`, which models every piece from numbers and reads no file | MIT OR Apache-2.0 | atlas of the skin Warm Vintage (3D), built into the application |
| `crates/djcraft-app/assets/skins/warm-vintage-painted/atlas.png` | DJCraft contributors | made by `tools/skin-art/warm_vintage_painted.py`: every piece of the Warm Vintage (3D) atlas repainted by the image model FLUX.2 klein 4B (Black Forest Labs, Apache-2.0) run locally in ComfyUI, from that piece and a text prompt alone; outlines, pointer, tracks and overlay are those of the 3D atlas | MIT OR Apache-2.0 | atlas of the skin Warm Vintage (painted), built into the application; made with an image model |

## Third-party code (ported)

| Code | Where in DJCraft | Upstream | Authors | Licence |
|---|---|---|---|---|
| ClubCraft stem separation (`crates/stems`: STFT/iSTFT, Demucs `apply_model` pipeline, Mel-Band RoFormer wrapper, ONNX Runtime backend, FLAC stem cache, examples, progressive test) | `crates/djcraft-stems` | github.com/beneaze/ClubCraft @ `9afec47` | The ClubCraft contributors | MIT OR Apache-2.0 |
| ClubCraft offline resampler (`crates/audio/src/resample.rs`) | `crates/djcraft-stems/src/resample.rs` | same | The ClubCraft contributors | MIT OR Apache-2.0 |
| ClubCraft progressive stem buffer (`crates/core/src/stems.rs`) and `StemKind` | `crates/djcraft-audio/src/stem_track.rs` | same | The ClubCraft contributors | MIT OR Apache-2.0 |
| Residual stem mix formula and stem fade constants (`crates/engine/src/deck.rs`) | `crates/djcraft-audio/src/output.rs` (`residual_mix`) | same | The ClubCraft contributors | MIT OR Apache-2.0 |

Every ported file starts with a provenance header; the file-by-file changes are in `docs/CLUBCRAFT_PORT_LOG.md`.

## Models (not in git; downloaded separately)

Release `models-v1` of this repository mirrors ClubCraft's `models-v1` ONNX pack without COCOLA. Release `models-v2` is the same models with every `Split` node rewritten as `Slice` (`tools/dml/split_to_slice.py`) so DirectML computes them correctly; the weights are unchanged.

| Model | Used for | Authors | Licence |
|---|---|---|---|
| Demucs v4 `htdemucs`, `htdemucs_ft` | Stem separation (Fast; High, Ultra, drums/bass in Best) | Meta Platforms (Rouard, Massa, Defossez) | MIT |
| Mel-Band RoFormer vocal model | Vocals in Best quality | Kimberley Jensen (architecture: Wang, Lu, Won) | MIT |
| All-In-One structure model | Section detection (planned, Phase 2) | Taejun Kim, Juhan Nam | MIT |
| Model JSON manifests | Model metadata | The ClubCraft contributors | MIT OR Apache-2.0 |

COCOLA (ClubCraft's mashup re-ranker) is deliberately not included: its training data contains MoisesDB, which is licensed for non-commercial research only.

## Runtime libraries

| Library | Platform | Licence |
|---|---|---|
| ONNX Runtime (via the `ort` crate, prebuilt binaries) | Windows, Linux, macOS | MIT (Microsoft) |

## Release documentation assets

- `docs/booklet/cover_preview.png` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.4.0.designcraft` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.4.0.epub` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.4.0.pdf` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.5.0.designcraft` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.5.0.epub` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.5.0.pdf` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.7.1.designcraft` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.7.1.epub` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.7.1.pdf` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.7.3.designcraft` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.7.3.epub` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/booklet/djcraft-manual-v0.7.3.pdf` -- Owner's manual generated from this repository's own Markdown docs and screenshots with Storytold DesignCraft (`designcraft-cli`) by Sandra Schipal (`MIT OR Apache-2.0`).
- `docs/screenshots/01_main.png` -- Screenshot of this app's own window, captured from the released build by Sandra Schipal (`MIT OR Apache-2.0`).
