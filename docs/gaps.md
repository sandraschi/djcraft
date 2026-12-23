# DJCraft Known Gaps

1. **Cross-platform CI verification**: `cpal` and `midir` support Linux (ALSA/PipeWire), macOS (CoreAudio/CoreMIDI), and Windows (WASAPI/WinMM); GitHub Actions matrix (`ubuntu-latest`, `macos-latest`, `windows-latest`) configured in `.github/workflows/ci.yml`.
2. **Optional local external bridges**: AI Booth Chat and external Speech/SFX/VFX/Visualizer/OSC bridges are disabled by default and require user-configured local services.
3. **Accessibility tree & keyboard focus audit**: Needs full RFC-0014 `kittest` keyboard/contrast pass across all deck/mixer controls (including light-mode contrast polish on secondary mixer labels).
4. **GPU stem separation needs models-v2**: DirectML runs the stem models only after their `Split` nodes are rewritten (ONNX Runtime bug); `models-v2` ships rewritten models. With `models-v1` separation stays on the CPU. CUDA and macOS CoreML backends are not ported yet. See `tools/dml/README.md`.
5. **Native batch stemming (resolved 2026-12-23)**: `Batch Stem Crate` and `Batch Stem Folder` now run natively via `djcraft-stems` (DirectML GPU / CPU + FLAC cache + `heavy.lock`), removing the Python `demucs` runtime dependency from the GUI.
