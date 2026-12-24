"""Paints the atlas of the skin "Warm Vintage (painted)" with an image model in ComfyUI.

    uv run --with pillow --with numpy python tools/skin-art/warm_vintage_painted.py \
        --comfy http://127.0.0.1:<port> --source <atlas of Warm Vintage (3D)> --out <folder>

Each piece of the rendered atlas is enlarged, put on a plain ground and handed to
FLUX.2 klein 4B (Apache-2.0) as the picture to repaint; the prompt asks for the same
object in gouache. The answer is cut back to the region and gets the outline (alpha) of
the rendered piece, so the painted atlas fits the same `art` entry.

Pads and keys are painted once, in their unlit state. The other states are the rendered
states with the brush work of the painted one laid over them, so a pad does not change
its strokes when it lights up. Pointer, tracks and the platter overlay are copied.

ComfyUI needs flux-2-klein-4b-fp8.safetensors, qwen_3_4b.safetensors and
flux2-vae.safetensors. Results are read from its temp folder; the enlarged pieces stay
in its input folder under djcraft/.
"""

import argparse
import io
import json
import os
import time
import urllib.parse
import urllib.request
import uuid

import numpy as np
from PIL import Image, ImageFilter

WIDTH, HEIGHT = 1024, 640
REGIONS = {
    "disc": (0, 0, 384, 384),
    "overlay": (384, 0, 384, 384),
    "knob_body": (768, 0, 160, 160),
    "knob_pointer": (768, 160, 160, 160),
    "card": (0, 384, 256, 256),
    "pad_off": (256, 384, 80, 64),
    "pad_on": (336, 384, 80, 64),
    "pad_hover": (416, 384, 80, 64),
    "pad_pressed": (496, 384, 80, 64),
    "button_off": (256, 456, 72, 44),
    "button_on": (328, 456, 72, 44),
    "button_hover": (400, 456, 72, 44),
    "button_pressed": (472, 456, 72, 44),
    "fader_cap": (576, 384, 64, 40),
    "xf_cap": (640, 384, 40, 64),
    "fader_track": (688, 384, 24, 80),
    "xf_track": (576, 456, 80, 24),
}
# Pieces that DJCraft multiplies by a colour: they are stored without any colour of their own.
GREY = {"pad_off", "pad_on", "pad_hover", "pad_pressed", "button_on"}

STYLE = (
    "Repaint this as a hand-painted gouache illustration with visible soft brush strokes, "
    "like a vintage hi-fi advertisement from the 1960s. Keep the object exactly where it is, "
    "with the same outline, size, proportions and straight top-down view. Keep the plain "
    "background. No text, no letters, no extra objects."
)
# Piece -> (what it is, enlargement, seed).
PAINTED = {
    "knob_body": ("A round radio knob seen from above: dark fluted bakelite skirt, brass "
                  "collar, domed cream top.", 5, 11),
    "disc": ("A black vinyl record seen from above with fine grooves, a brass rim with "
             "strobe dots and a cream paper label in the middle.", 2, 12),
    "card": ("A square plate of dark lacquered walnut wood with horizontal grain and a thin "
             "brass inlay line near its edge.", 3, 13),
    "pad_off": ("A rectangular rubber drum pad with rounded corners in dark grey, seen from "
                "above, with a soft highlight along its top edge.", 9, 14),
    "button_off": ("A rectangular push button of dark brown bakelite with rounded corners "
                   "and a thin brass rim, seen from above.", 10, 15),
    "fader_cap": ("A cream bakelite slider cap with fine ridges and a brass centre line, "
                  "seen from above.", 10, 16),
    "xf_cap": ("A cream bakelite slider cap with fine ridges and a brass centre line, seen "
               "from above.", 10, 17),
}
# State -> the painted state whose brush work it takes.
DERIVED = {
    "pad_on": "pad_off",
    "pad_hover": "pad_off",
    "pad_pressed": "pad_off",
    "button_on": "button_off",
    "button_hover": "button_off",
    "button_pressed": "button_off",
}
# States that are the painted piece itself, only lighter or darker.
SHADED = ("pad_hover", "button_hover", "button_pressed")
COPIED = ("knob_pointer", "overlay", "fader_track", "xf_track")
GROUND = (150, 140, 126)
CARD_CONTRAST = 0.55
EDGE = 16  # the model works on sizes that are multiples of this


def graph(image_name, prompt, width, height, seed):
    """The ComfyUI prompt: repaint `image_name` after `prompt`, four steps, no guidance."""
    return {
        "1": {"class_type": "UNETLoader",
              "inputs": {"unet_name": "flux-2-klein-4b-fp8.safetensors", "weight_dtype": "default"}},
        "2": {"class_type": "CLIPLoader",
              "inputs": {"clip_name": "qwen_3_4b.safetensors", "type": "flux2", "device": "default"}},
        "3": {"class_type": "VAELoader", "inputs": {"vae_name": "flux2-vae.safetensors"}},
        "4": {"class_type": "LoadImage", "inputs": {"image": image_name}},
        "5": {"class_type": "CLIPTextEncode", "inputs": {"clip": ["2", 0], "text": prompt}},
        "6": {"class_type": "ConditioningZeroOut", "inputs": {"conditioning": ["5", 0]}},
        "7": {"class_type": "VAEEncode", "inputs": {"pixels": ["4", 0], "vae": ["3", 0]}},
        "8": {"class_type": "ReferenceLatent", "inputs": {"conditioning": ["5", 0], "latent": ["7", 0]}},
        "9": {"class_type": "ReferenceLatent", "inputs": {"conditioning": ["6", 0], "latent": ["7", 0]}},
        "10": {"class_type": "CFGGuider",
               "inputs": {"model": ["1", 0], "positive": ["8", 0], "negative": ["9", 0], "cfg": 1.0}},
        "11": {"class_type": "KSamplerSelect", "inputs": {"sampler_name": "euler"}},
        "12": {"class_type": "Flux2Scheduler", "inputs": {"steps": 4, "width": width, "height": height}},
        "13": {"class_type": "EmptyFlux2LatentImage",
               "inputs": {"width": width, "height": height, "batch_size": 1}},
        "14": {"class_type": "RandomNoise", "inputs": {"noise_seed": seed}},
        "15": {"class_type": "SamplerCustomAdvanced",
               "inputs": {"noise": ["14", 0], "guider": ["10", 0], "sampler": ["11", 0],
                          "sigmas": ["12", 0], "latent_image": ["13", 0]}},
        "16": {"class_type": "VAEDecode", "inputs": {"samples": ["15", 0], "vae": ["3", 0]}},
        "17": {"class_type": "PreviewImage", "inputs": {"images": ["16", 0]}},
    }


class Comfy:
    def __init__(self, address):
        self.address = address.rstrip("/")
        self.client = uuid.uuid4().hex

    def _json(self, path, payload=None):
        data = None if payload is None else json.dumps(payload).encode()
        request = urllib.request.Request(self.address + path, data=data)
        if data is not None:
            request.add_header("Content-Type", "application/json")
        with urllib.request.urlopen(request, timeout=60) as answer:
            return json.loads(answer.read())

    def upload(self, name, image):
        """Puts `image` into ComfyUI's input folder and returns the name LoadImage wants."""
        body = io.BytesIO()
        image.save(body, "PNG")
        mark = uuid.uuid4().hex
        parts = []
        for field, value in (("subfolder", "djcraft"), ("overwrite", "true")):
            parts.append(f'--{mark}\r\nContent-Disposition: form-data; name="{field}"\r\n\r\n{value}\r\n'.encode())
        parts.append(
            f'--{mark}\r\nContent-Disposition: form-data; name="image"; filename="{name}"\r\n'
            "Content-Type: image/png\r\n\r\n".encode() + body.getvalue() + b"\r\n"
        )
        parts.append(f"--{mark}--\r\n".encode())
        request = urllib.request.Request(self.address + "/upload/image", data=b"".join(parts))
        request.add_header("Content-Type", f"multipart/form-data; boundary={mark}")
        with urllib.request.urlopen(request, timeout=60) as answer:
            stored = json.loads(answer.read())
        return f'{stored["subfolder"]}/{stored["name"]}' if stored.get("subfolder") else stored["name"]

    def run(self, prompt):
        """Queues `prompt`, waits for it and returns the first image it made."""
        queued = self._json("/prompt", {"prompt": prompt, "client_id": self.client})
        prompt_id = queued["prompt_id"]
        deadline = time.time() + 600
        while time.time() < deadline:
            history = self._json(f"/history/{prompt_id}")
            if prompt_id in history:
                entry = history[prompt_id]
                if entry.get("status", {}).get("status_str") == "error":
                    raise RuntimeError(f"ComfyUI could not run the prompt: {entry['status']}")
                for output in entry.get("outputs", {}).values():
                    for image in output.get("images", []):
                        query = urllib.parse.urlencode(
                            {"filename": image["filename"], "subfolder": image["subfolder"],
                             "type": image["type"]})
                        with urllib.request.urlopen(f"{self.address}/view?{query}", timeout=60) as answer:
                            return Image.open(io.BytesIO(answer.read())).convert("RGB")
                raise RuntimeError("ComfyUI finished the prompt without an image.")
            time.sleep(1.0)
        raise RuntimeError("ComfyUI did not finish the prompt in ten minutes.")


def up(value):
    return (value + EDGE - 1) // EDGE * EDGE


def paint(comfy, name, piece, folder):
    """`piece` (RGBA) repainted by the model, at its own size, with its own outline."""
    what, factor, seed = PAINTED[name]
    w, h = piece.size
    big = piece.resize((w * factor, h * factor), Image.LANCZOS)
    # Room around the piece, so the model sees an object on a ground and not a texture.
    canvas_w, canvas_h = up(big.width + big.width // 3), up(big.height + big.height // 3)
    left, top = (canvas_w - big.width) // 2, (canvas_h - big.height) // 2
    sheet = Image.new("RGB", (canvas_w, canvas_h), GROUND)
    sheet.paste(big, (left, top), big)
    sheet.save(os.path.join(folder, f"{name}_in.png"))
    stored = comfy.upload(f"{name}.png", sheet)
    answer = comfy.run(graph(stored, f"{what} {STYLE}", canvas_w, canvas_h, seed))
    answer.save(os.path.join(folder, f"{name}_out.png"))
    if answer.size != sheet.size:
        answer = answer.resize(sheet.size, Image.LANCZOS)
    cut = answer.crop((left, top, left + big.width, top + big.height)).resize((w, h), Image.LANCZOS)
    cut.putalpha(piece.getchannel("A"))
    # The model is free with brightness. Text and lit states count on the tones of the
    # rendered piece, so the painted one is brought back to its mean.
    return shaded(cut, cut, piece)


def luminance(rgb):
    return rgb[..., 0] * 0.2126 + rgb[..., 1] * 0.7152 + rgb[..., 2] * 0.0722


def with_brush_work(state, rendered, painted):
    """`state` (rendered) with the strokes that turned `rendered` into `painted`."""
    a = np.asarray(state, dtype=np.float32) / 255.0
    before = luminance(np.asarray(rendered.convert("RGB"), dtype=np.float32) / 255.0)
    after = luminance(np.asarray(painted.convert("RGB"), dtype=np.float32) / 255.0)
    # Only the fine part of the change: the broad shading of each state stays its own.
    change = (after + 0.08) / (before + 0.08)
    # Pillow blurs 8-bit images only: the change (0 to 2) goes through one.
    as_bytes = (np.clip(change, 0.0, 2.0) * 127.5 + 0.5).astype(np.uint8)
    blurred = Image.fromarray(as_bytes, "L").filter(ImageFilter.GaussianBlur(6))
    broad = np.asarray(blurred, dtype=np.float32) / 127.5
    strokes = np.clip(change / np.maximum(broad, 1e-3), 0.6, 1.6)
    a[..., :3] = np.clip(a[..., :3] * strokes[..., None], 0.0, 1.0)
    return Image.fromarray((a * 255.0 + 0.5).astype(np.uint8), "RGBA")


def shaded(painted, rendered, state):
    """`painted`, as much lighter or darker as `state` is against `rendered`."""
    a = np.asarray(painted, dtype=np.float32) / 255.0
    before = luminance(np.asarray(rendered.convert("RGB"), dtype=np.float32) / 255.0)
    after = luminance(np.asarray(state.convert("RGB"), dtype=np.float32) / 255.0)
    inside = np.asarray(rendered.getchannel("A")) > 200
    factor = (after[inside].mean() + 0.02) / (before[inside].mean() + 0.02)
    factor = min(max(factor, 0.4), 2.5)
    a[..., :3] = np.clip(a[..., :3] * factor, 0.0, 1.0)
    return Image.fromarray((a * 255.0 + 0.5).astype(np.uint8), "RGBA")


def finish(name, piece):
    """Greys for the pieces DJCraft colours, and a clear rim so regions cannot bleed."""
    a = np.asarray(piece, dtype=np.uint8).copy()
    if name == "card":
        # Labels sit on the plate: its grain is pulled towards its mean colour so that
        # small text stays easy to read.
        rgb = a[..., :3].astype(np.float32)
        mean = rgb[a[..., 3] > 200].mean(axis=0)
        a[..., :3] = np.clip(mean + (rgb - mean) * CARD_CONTRAST + 0.5, 0, 255).astype(np.uint8)
    if name in GREY:
        grey = luminance(a[..., :3].astype(np.float32))
        a[..., :3] = np.clip(grey + 0.5, 0, 255).astype(np.uint8)[..., None]
    if name not in COPIED:
        a[:2, :, 3] = 0
        a[-2:, :, 3] = 0
        a[:, :2, 3] = 0
        a[:, -2:, 3] = 0
    return Image.fromarray(a, "RGBA")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--comfy", required=True, help="address of ComfyUI, e.g. http://127.0.0.1:<port>")
    parser.add_argument("--source", required=True, help="atlas.png of Warm Vintage (3D)")
    parser.add_argument("--out", required=True, help="folder for the pieces and atlas.png")
    parser.add_argument("pieces", nargs="*", help="paint only these; the others come from --out/pieces")
    args = parser.parse_args()

    source = Image.open(args.source).convert("RGBA")
    if source.size != (WIDTH, HEIGHT):
        raise SystemExit(f"{args.source} is {source.size}, expected {(WIDTH, HEIGHT)}.")
    folder = os.path.join(args.out, "pieces")
    os.makedirs(folder, exist_ok=True)
    rendered = {name: source.crop((x, y, x + w, y + h)) for name, (x, y, w, h) in REGIONS.items()}

    comfy = Comfy(args.comfy)
    painted = {}
    for name in PAINTED:
        kept = os.path.join(folder, f"{name}.png")
        if args.pieces and name not in args.pieces and os.path.exists(kept):
            painted[name] = Image.open(kept).convert("RGBA")
            continue
        started = time.time()
        painted[name] = paint(comfy, name, rendered[name], folder)
        painted[name].save(kept)
        print(f"{name}: painted in {time.time() - started:.0f} s")

    atlas = Image.new("RGBA", (WIDTH, HEIGHT), (0, 0, 0, 0))
    for name, (x, y, _, _) in REGIONS.items():
        if name in painted:
            piece = painted[name]
        elif name in SHADED:
            base = DERIVED[name]
            piece = shaded(painted[base], rendered[base], rendered[name])
        elif name in DERIVED:
            base = DERIVED[name]
            piece = with_brush_work(rendered[name], rendered[base], painted[base])
        else:
            piece = rendered[name]
        piece = finish(name, piece)
        piece.save(os.path.join(folder, f"{name}_final.png"))
        atlas.paste(piece, (x, y))
    atlas.save(os.path.join(args.out, "atlas.png"), optimize=True)
    print(f"atlas: {os.path.join(args.out, 'atlas.png')}")


if __name__ == "__main__":
    main()
