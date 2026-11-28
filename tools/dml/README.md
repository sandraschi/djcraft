# DirectML model tools

ONNX Runtime's DirectML execution provider computes the HTDemucs `Split` operator wrongly: outputs come back about 1e4 too large and no error is raised (microsoft/onnxruntime#21007; also reported in sevagh/demucs.onnx#10). Reproduced on Goliath (RTX 4090, Windows DirectML 1.15.6 and NuGet 1.15.4) with ONNX Runtime 1.20 (the `ort` crate DJCraft uses) and 1.24.4. Other operators are fine: rewriting only the `Split` nodes fixes every model.

| Script | Does |
|---|---|
| `inspect_split.py <model.onnx>` | opset, op counts, and the form of every `Split` node |
| `split_to_slice.py <in.onnx> <out.onnx>` | rewrites every `Split` as `Slice` nodes (static bounds when shapes are known, runtime bounds otherwise), drops the unused size constants, runs `onnx.checker` |
| `exact_check.py <orig.onnx> <rewritten.onnx>` | CPU outputs of both must be bit-identical |
| `compare_dml.py <model.onnx> <audio.wav> [offset]` | DirectML vs CPU on real audio (HTDemucs `mix`/`spec` inputs); `--generic` instead of the audio for other models (RoFormer) |

Environment (keep it off the full drive; C: here):

```powershell
$v = Join-Path $env:LOCALAPPDATA 'djcraft\tools\dml-venv'
uv venv $v --python 3.12
uv pip install --python "$v\Scripts\python.exe" --link-mode=copy onnx onnxruntime-directml numpy
```

Results that went into `models-v2` (2026-11-28):

| Model | Split nodes | CPU original vs rewritten | DirectML vs CPU (SDR) |
|---|---|---|---|
| htdemucs | 48 | bit-identical | 78.8 / 99.1 dB (before: -79.2 / -108.1 dB) |
| htdemucs_ft_0..3 | 48 each | bit-identical (ft_2 checked) | 68.0-83.2 / 83.4-93.6 dB |
| melroformer | 98 | bit-identical | 101.6 dB |
| allin1 | 0 | unchanged | not needed |

End to end in DJCraft (`cargo run --release -p djcraft-stems --example gpu_compare`): Fast on DirectML 24-55x realtime vs about 1-2x on the CPU; the built-in self-check now passes (78.0 dB) and `auto` selects DirectML. No bundled `DirectML.dll` is needed: the Windows copy works once the graph is rewritten.
