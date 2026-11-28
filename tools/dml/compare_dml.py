"""Run an HTDemucs ONNX graph on the CPU and DirectML providers with real audio, compare outputs.

Usage: python compare_dml.py <model.onnx> <audio.wav (16-bit PCM, 44.1 kHz stereo)> [offset_seconds]

The `spec` input is an STFT of the same audio framed like HTDemucs (n_fft 4096, hop 1024,
2048 bins x 336 frames, complex as channels), so both providers see realistic data.
"""
import sys
import wave

import numpy as np
import onnxruntime as ort

L = 343980  # segment samples
F, T = 2048, 336


def load_segment(path: str, offset_s: float) -> np.ndarray:
    with wave.open(path, "rb") as w:
        assert w.getsampwidth() == 2 and w.getnchannels() == 2, "need 16-bit stereo WAV"
        w.setpos(int(offset_s * w.getframerate()))
        raw = w.readframes(L)
    x = np.frombuffer(raw, dtype="<i2").astype(np.float32).reshape(-1, 2).T / 32768.0
    if x.shape[1] < L:
        x = np.pad(x, ((0, 0), (0, L - x.shape[1])))
    return x


def spec_of(x: np.ndarray) -> np.ndarray:
    n_fft, hop = 4096, 1024
    win = np.hanning(n_fft + 1)[:-1].astype(np.float32)
    pad = n_fft // 2 + 3 * hop
    out = np.zeros((4, F, T), dtype=np.float32)
    for c in range(2):
        xp = np.pad(x[c], (pad, pad), mode="reflect")
        frames = np.stack([xp[i * hop : i * hop + n_fft] * win for i in range(T + 4)])
        z = np.fft.rfft(frames, axis=1)[2 : 2 + T, :F].T / np.sqrt(n_fft)
        out[2 * c] = z.real
        out[2 * c + 1] = z.imag
    return out[None]


def run(model: str, providers, feeds):
    so = ort.SessionOptions()
    if providers[0] == "DmlExecutionProvider":
        so.enable_mem_pattern = False
        so.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL
    s = ort.InferenceSession(model, so, providers=providers)
    names = [o.name for o in s.get_outputs()]
    return names, s.run(None, feeds)


def generic_feeds(model: str):
    """Deterministic inputs of the declared shapes (models without mix/spec inputs, e.g. RoFormer)."""
    s = ort.InferenceSession(model, providers=["CPUExecutionProvider"])
    rng = np.random.default_rng(7)
    return {
        i.name: (0.5 * rng.standard_normal([d if isinstance(d, int) else 1 for d in i.shape])).astype(np.float32)
        for i in s.get_inputs()
    }


def main() -> None:
    model, audio = sys.argv[1], sys.argv[2]
    offset = float(sys.argv[3]) if len(sys.argv) > 3 else 0.0
    if audio == "--generic":
        feeds = generic_feeds(model)
    else:
        mix = load_segment(audio, offset)[None]
        feeds = {"mix": mix, "spec": spec_of(mix[0])}
    print("ort", ort.get_version_string(), "| model", model)
    names, cpu = run(model, ["CPUExecutionProvider"], feeds)
    _, dml = run(model, ["DmlExecutionProvider", "CPUExecutionProvider"], feeds)
    for n, a, b in zip(names, cpu, dml):
        err = float(np.sum((a.astype(np.float64) - b) ** 2))
        sig = float(np.sum(a.astype(np.float64) ** 2))
        sdr = 10 * np.log10(sig / max(err, 1e-30))
        print(f"  {n:<9} shape {list(a.shape)}  SDR dml-vs-cpu {sdr:8.1f} dB  peak cpu {np.abs(a).max():.4f} dml {np.abs(b).max():.4f}  finite {np.isfinite(b).all()}")


if __name__ == "__main__":
    main()
