"""Rewrite every `Split` node of an ONNX model as `Slice` nodes (same math, same weights).

Why: ONNX Runtime's DirectML Split kernel computes HTDemucs wrongly (outputs ~1e4 too large,
no error raised; microsoft/onnxruntime#21007, reproduced with ORT 1.20 and 1.24.4 on an RTX 4090).
Slice is unaffected, and splitting into slices is exactly equivalent on every provider.

Usage: python split_to_slice.py <in.onnx> <out.onnx>

Handles splits given by a sizes input (initializer / Constant), the opset<13 `split` attribute,
`num_outputs`, and implicit equal splits. Static bounds are used when shape inference knows the
axis length; otherwise the bounds are computed at runtime (Shape -> Gather -> Div).
"""
import sys

import numpy as np
import onnx
from onnx import helper, numpy_helper, shape_inference

INT64_MAX = np.iinfo(np.int64).max


def const(graph_nodes, name, values):
    t = numpy_helper.from_array(np.asarray(values, dtype=np.int64), name=name)
    graph_nodes.append(helper.make_node("Constant", [], [name], value=t, name=name + "_const"))
    return name


def main() -> None:
    src, dst = sys.argv[1], sys.argv[2]
    model = onnx.load(src)
    try:
        inferred = shape_inference.infer_shapes(model)
    except Exception as e:  # noqa: BLE001 - best effort, dynamic fallback below
        print("shape inference failed, using dynamic bounds:", e)
        inferred = model
    shapes = {}
    for vi in list(inferred.graph.value_info) + list(inferred.graph.input) + list(inferred.graph.output):
        dims = [d.dim_value if d.HasField("dim_value") else None for d in vi.type.tensor_type.shape.dim]
        shapes[vi.name] = dims
    inits = {i.name: numpy_helper.to_array(i) for i in model.graph.initializer}
    consts = {}
    for n in model.graph.node:
        if n.op_type == "Constant":
            for a in n.attribute:
                if a.name == "value":
                    consts[n.output[0]] = numpy_helper.to_array(a.t)

    new_nodes, static_n, dynamic_n, splits = [], 0, 0, 0
    for n in model.graph.node:
        if n.op_type != "Split":
            new_nodes.append(n)
            continue
        splits += 1
        attrs = {a.name: helper.get_attribute_value(a) for a in n.attribute}
        axis = int(attrs.get("axis", 0))
        x = n.input[0]
        k = len(n.output)
        sizes = None
        if len(n.input) > 1 and n.input[1]:
            sizes = inits.get(n.input[1], consts.get(n.input[1]))
            if sizes is None:
                raise SystemExit(f"{n.name}: dynamic split sizes are not supported")
            sizes = [int(s) for s in np.asarray(sizes).ravel()]
        elif "split" in attrs:
            sizes = [int(s) for s in attrs["split"]]
        dims = shapes.get(x)
        rank = len(dims) if dims else None
        ax = axis if axis >= 0 or rank is None else axis + rank
        length = dims[ax] if dims and ax is not None and ax < len(dims) else None
        base = (n.name or x).replace("/", "_") + "_s2s"
        if sizes is None and length:
            sizes = [length // k] * k
        if sizes is not None:
            static_n += 1
            starts = np.cumsum([0] + sizes[:-1]).tolist()
            for i, out in enumerate(n.output):
                st = const(new_nodes, f"{base}_st{i}", [starts[i]])
                en = const(new_nodes, f"{base}_en{i}", [starts[i] + sizes[i]])
                axn = const(new_nodes, f"{base}_ax{i}", [axis])
                new_nodes.append(helper.make_node("Slice", [x, st, en, axn], [out], name=f"{base}_slice{i}"))
        else:
            if ax is None:
                raise SystemExit(f"{n.name}: negative axis with unknown rank")
            dynamic_n += 1
            shp = base + "_shape"
            new_nodes.append(helper.make_node("Shape", [x], [shp], name=shp))
            idx = const(new_nodes, base + "_axidx", [ax])
            dim = base + "_dim"
            new_nodes.append(helper.make_node("Gather", [shp, idx], [dim], axis=0, name=dim))
            kk = const(new_nodes, base + "_k", [k])
            part = base + "_part"
            new_nodes.append(helper.make_node("Div", [dim, kk], [part], name=part))
            axn = const(new_nodes, base + "_axn", [axis])
            prev = const(new_nodes, base + "_zero", [0])
            for i, out in enumerate(n.output):
                if i + 1 < k:
                    mult = const(new_nodes, f"{base}_m{i + 1}", [i + 1])
                    end = f"{base}_end{i}"
                    new_nodes.append(helper.make_node("Mul", [part, mult], [end], name=end))
                else:
                    end = const(new_nodes, f"{base}_endmax", [INT64_MAX])
                new_nodes.append(helper.make_node("Slice", [x, prev, end, axn], [out], name=f"{base}_slice{i}"))
                prev = end
    # Drop Constant nodes whose outputs are no longer used (the old Split size inputs).
    used = {i for n in new_nodes for i in n.input} | {o.name for o in model.graph.output}
    pruned = [n for n in new_nodes if not (n.op_type == "Constant" and n.output[0] not in used)]
    removed = len(new_nodes) - len(pruned)
    del model.graph.node[:]
    model.graph.node.extend(pruned)
    if removed:
        print(f"removed {removed} unused Constant nodes")
    onnx.checker.check_model(model)
    onnx.save(model, dst)
    print(f"{src}: {splits} Split -> Slice ({static_n} static, {dynamic_n} dynamic) -> {dst}")


if __name__ == "__main__":
    main()
