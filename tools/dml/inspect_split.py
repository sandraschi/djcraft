"""Inspect an ONNX model: opset, op counts, and every Split node's form.

Usage: python inspect_split.py <model.onnx>
"""
import collections
import sys

import onnx


def main() -> None:
    model = onnx.load(sys.argv[1], load_external_data=False)
    opset = {o.domain or "ai.onnx": o.version for o in model.opset_import}
    print("opset", opset)
    counts = collections.Counter(n.op_type for n in model.graph.node)
    print("nodes", len(model.graph.node))
    print("top ops", counts.most_common(15))
    inits = {i.name for i in model.graph.initializer}
    consts = {n.output[0] for n in model.graph.node if n.op_type == "Constant"}
    forms = collections.Counter()
    for n in model.graph.node:
        if n.op_type != "Split":
            continue
        attrs = {a.name: onnx.helper.get_attribute_value(a) for a in n.attribute}
        sizes_input = n.input[1] if len(n.input) > 1 and n.input[1] else None
        if sizes_input:
            src = "initializer" if sizes_input in inits else ("Constant" if sizes_input in consts else "dynamic")
            form = f"split-input:{src}"
        elif "split" in attrs:
            form = "split-attr"
        elif "num_outputs" in attrs:
            form = "num_outputs"
        else:
            form = "equal-implicit"
        forms[(form, attrs.get("axis", 0), len(n.output))] += 1
    print("Split forms (form, axis, outputs): count")
    for k, v in forms.most_common():
        print(" ", k, v)


if __name__ == "__main__":
    main()
