"""The model that finds pictures and videos by a description.

    python3 packaging/model/model.py make <folder>
    python3 -I packaging/model/model.py pack <folder> <folder for the release>

`make` begins with vision_model_quantized.onnx, text_model_quantized.onnx and tokenizer.json of
https://huggingface.co/onnx-community/siglip2-base-patch32-256-ONNX in the first folder. It needs
the packages onnx, onnx_ir and onnxruntime. Those files compute with whole numbers, which spoils
the answers, so it goes back to exact ones, puts four bits for a weight into small blocks, and
keeps only the pieces of Russian and English words. What comes out are pictures.onnx, phrases.onnx
and pieces.txt.

`pack` packs these three with gzip, which the program can read without another library, and writes
their sizes and sums into model.txt, which is a part of the program.

The model is SigLIP 2 by Google, published under the Apache License 2.0.
"""

import collections
import gzip
import hashlib
import json
import pathlib
import re
import sys

LIST = pathlib.Path(__file__).resolve().parent.parent.parent / "crates/nimb-describe/model.txt"
# Other files need another number, because older programs still want the old ones.
RELEASE = "models-1"
FILES = ["pictures.onnx", "phrases.onnx", "pieces.txt"]
HEAD = f"""\
# The model that describes pictures. Written by packaging/model/model.py.
# Name, packed size, size and SHA-256 of what is inside.
release {RELEASE}
"""
# So many of the most frequent pieces with Russian letters stay, and as many with Latin ones.
MOST = 24000


def exact(model):
    """Leaves the weights as they are, but computes with exact numbers in between."""
    import numpy
    from onnx import helper, numpy_helper

    graph = model.graph
    known = {one.name: one for one in graph.initializer}
    made = {output: node for node in graph.node for output in node.output}
    used = collections.defaultdict(list)
    for node in graph.node:
        for name in node.input:
            used[name].append(node)

    def value(name):
        return numpy_helper.to_array(known[name])

    swapped, dropped = {}, set()
    for node in list(graph.node):
        if node.op_type not in ("MatMulInteger", "ConvInteger"):
            continue
        weights = value(node.input[1]).astype(numpy.int32)
        zero = value(node.input[3]).astype(numpy.int32) if len(node.input) > 3 else 0
        (cast,) = used[node.output[0]]
        (end,) = used[cast.output[0]]
        scale = made[next(name for name in end.input if name != cast.output[0])]
        steps = value(next(name for name in scale.input if name in known)).astype(numpy.float32)
        is_conv = node.op_type == "ConvInteger"
        if is_conv and steps.ndim == 1 and steps.size > 1:
            steps = steps.reshape(-1, 1, 1, 1)
        name = node.input[1] + "_float"
        if name not in known:
            whole = ((weights - zero) * steps).astype(numpy.float32)
            known[name] = numpy_helper.from_array(whole, name)
            graph.initializer.append(known[name])
        inputs = [made[node.input[0]].input[0], name]
        kind = "Conv" if is_conv else "MatMul"
        new = helper.make_node(kind, inputs, [end.output[0]], node.name + "_exact")
        if is_conv:
            new.attribute.extend(node.attribute)
        swapped[id(end)] = new
        dropped |= {id(node), id(cast), id(scale)}
    nodes = [swapped.get(id(node), node) for node in graph.node if id(node) not in dropped]
    while True:
        needed = {name for node in nodes for name in node.input}
        needed |= {output.name for output in graph.output}
        left = [node for node in nodes if any(output in needed for output in node.output)]
        if len(left) == len(nodes):
            break
        nodes = left
    del graph.node[:]
    graph.node.extend(nodes)
    needed = {name for node in nodes for name in node.input}
    left = [one for one in graph.initializer if one.name in needed]
    del graph.initializer[:]
    graph.initializer.extend(left)
    return model


def small(model):
    from onnxruntime.quantization.matmul_nbits_quantizer import MatMulNBitsQuantizer

    quantizer = MatMulNBitsQuantizer(
        model, bits=4, block_size=32, is_symmetric=True, accuracy_level=4
    )
    quantizer.process()
    return quantizer.model.model


def chosen(tokenizer):
    """The numbers of the pieces that stay, in their old order."""
    counts = collections.Counter()
    for piece, place in sorted(tokenizer["model"]["vocab"].items(), key=lambda one: one[1]):
        bare = piece.replace("\u2581", "")
        if place < 256 or re.fullmatch(r"<0x..>", piece):
            yield place, piece
            continue
        letters = "russian" if re.fullmatch(r"[а-яёА-ЯЁ]+", bare) else "latin"
        if letters == "russian" or re.fullmatch(r"[\x20-\x7e]*", bare):
            counts[letters] += 1
            if counts[letters] <= MOST:
                yield place, piece


def make(folder):
    import onnx
    from onnx import numpy_helper

    folder = pathlib.Path(folder)
    pictures = small(exact(onnx.load(folder / "vision_model_quantized.onnx")))
    onnx.save(pictures, folder / "pictures.onnx")
    phrases = small(exact(onnx.load(folder / "text_model_quantized.onnx")))
    pieces = list(chosen(json.loads((folder / "tokenizer.json").read_text(encoding="utf-8"))))
    places = [place for place, _ in pieces]
    for index, one in enumerate(phrases.graph.initializer):
        if one.name.endswith("token_embedding.weight_quantized"):
            left = numpy_helper.from_array(numpy_helper.to_array(one)[places], one.name)
            phrases.graph.initializer[index].CopyFrom(left)
    onnx.save(phrases, folder / "phrases.onnx")
    write_pieces(folder, [piece for _, piece in pieces])


def write_pieces(folder, pieces):
    """One in each line. Those with a new line in them cannot be typed, so their line is empty."""
    lines = ["" if re.search(r"[\r\n]", piece) else piece for piece in pieces]
    (folder / "pieces.txt").write_bytes(("\n".join(lines) + "\n").encode())


def pack(folder, release):
    folder, release = pathlib.Path(folder), pathlib.Path(release)
    release.mkdir(parents=True, exist_ok=True)
    lines = []
    for name in FILES:
        whole = (folder / name).read_bytes()
        packed = gzip.compress(whole, 9, mtime=0)
        (release / f"describe-{name}.gz").write_bytes(packed)
        lines.append(f"{name} {len(packed)} {len(whole)} {hashlib.sha256(whole).hexdigest()}\n")
    LIST.write_text(HEAD + "".join(lines), encoding="utf-8")
    print("".join(lines), end="")


if __name__ == "__main__":
    {"make": make, "pack": pack}[sys.argv[1]](*sys.argv[2:])
