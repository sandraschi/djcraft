"""Check that a rewritten model computes exactly what the original does (CPU provider).

Usage: python exact_check.py <original.onnx> <rewritten.onnx>
Feeds deterministic pseudo-random inputs of the model's declared shapes and reports the largest
absolute difference per output (0.0 means bit-identical).
"""
import sys

import numpy as np
import onnxruntime as ort


def feeds_for(sess):
    rng = np.random.default_rng(1234)
    out = {}
    for i in sess.get_inputs():
        shape = [d if isinstance(d, int) else 1 for d in i.shape]
        out[i.name] = (0.1 * rng.standard_normal(shape)).astype(np.float32)
    return out


def main() -> None:
    a = ort.InferenceSession(sys.argv[1], providers=["CPUExecutionProvider"])
    b = ort.InferenceSession(sys.argv[2], providers=["CPUExecutionProvider"])
    feeds = feeds_for(a)
    ra = a.run(None, feeds)
    rb = b.run(None, feeds)
    worst = 0.0
    for o, x, y in zip(a.get_outputs(), ra, rb):
        d = float(np.max(np.abs(x.astype(np.float64) - y)))
        worst = max(worst, d)
        print(f"  {o.name:<10} max |orig - rewritten| = {d:.3e}")
    print("BIT-IDENTICAL" if worst == 0.0 else f"DIFFERENT (worst {worst:.3e})")


if __name__ == "__main__":
    main()
