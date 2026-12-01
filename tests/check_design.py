"""Validate project token references and WCAG AA component text contrast."""

from pathlib import Path
import re

import yaml


def luminance(hex_color):
    values = [int(hex_color[index:index + 2], 16) / 255 for index in (1, 3, 5)]
    linear = [(value / 12.92 if value <= 0.04045 else ((value + 0.055) / 1.055) ** 2.4) for value in values]
    return sum(weight * value for weight, value in zip([0.2126, 0.7152, 0.0722], linear))


design = Path(__file__).resolve().parents[1].joinpath("DESIGN.md").read_text(encoding="utf-8")
start, tokens, prose = design.split("---", 2)
assert not start.strip(), "YAML tokens must appear first"
state = yaml.safe_load(tokens)
assert state["version"] == "alpha"
for ref in re.findall(r"\{([a-z-]+)\.([a-z-]+)\}", tokens):
    assert ref[1] in state.get(ref[0], {}), f"unresolved token {'.'.join(ref)}"
for name, color in state["colors"].items():
    assert re.fullmatch(r"#[0-9a-fA-F]{6}", color), f"invalid color {name}"
for name, component in state["components"].items():
    roles = [component[key].removeprefix("{colors.").removesuffix("}") for key in ["backgroundColor", "textColor"]]
    dark, light = sorted(luminance(state["colors"][role]) for role in roles)
    ratio = (light + 0.05) / (dark + 0.05)
    assert ratio >= 4.5, f"{name}: {ratio:.2f}:1 fails AA"
    print(f"{name}: {ratio:.2f}:1")
assert "## Overview" in prose
