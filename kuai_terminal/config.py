"""Validated JSON settings."""
import json
import math
import os
import tempfile
from pathlib import Path

SCOPES = ("all", "ssh", "manual")
COLORS = ("auto", "truecolor", "256", "mono")
GLYPHS = ("auto", "sextant", "quadrant", "half")
SIZE_MODES = ("auto", "fixed")
DEFAULTS = {
    "scope": "all", "seconds_per_turn": 4, "loops": 1, "height": None,
    "info": False, "keep": True, "color": "auto", "glyph": "auto", "size_mode": "auto",
}


class ConfigError(ValueError):
    pass


def config_path():
    base = os.environ.get("XDG_CONFIG_HOME", "")
    root = Path(base) if os.path.isabs(base) else Path.home() / ".config"
    return root / "kuai-terminal" / "config.json"


def _is_int(value, low, high):
    return type(value) is int and low <= value <= high


def check(key, value):
    """Return value, or raise ConfigError."""
    if key == "scope":
        ok, hint = isinstance(value, str) and value in SCOPES, "/".join(SCOPES)
    elif key == "color":
        ok, hint = isinstance(value, str) and value in COLORS, "/".join(COLORS)
    elif key == "glyph":
        ok, hint = isinstance(value, str) and value in GLYPHS, "/".join(GLYPHS)
    elif key == "size_mode":
        ok, hint = isinstance(value, str) and value in SIZE_MODES, "/".join(SIZE_MODES)
    elif key in ("info", "keep"):
        ok, hint = isinstance(value, bool), "true/false"
    elif key == "seconds_per_turn":
        ok = type(value) in (int, float) and 0.1 <= value <= 3600 and math.isfinite(value)
        hint = "number between 0.1 and 3600"
    elif key == "loops":
        ok, hint = _is_int(value, 0, 1_000_000), "integer between 0 and 1000000 (0 = infinite)"
    elif key == "height":
        ok, hint = value is None or _is_int(value, 2, 500), "'auto' or integer between 2 and 500"
    else:
        raise ConfigError(f"Unknown setting: {key}")
    if not ok:
        raise ConfigError(f"Invalid {key}, must be {hint}")
    return value


def validate(data):
    if not isinstance(data, dict):
        raise ConfigError("Top level of configuration file must be a JSON object")
    result = {**DEFAULTS, **{k: check(k, v) for k, v in data.items()}}
    if "size_mode" not in data:
        result["size_mode"] = "fixed" if result["height"] is not None else "auto"
    if result["size_mode"] == "fixed" and result["height"] is None:
        raise ConfigError("Fixed size requires a numeric height; set height or choose auto size")
    return result


def load(path=None):
    path = path or config_path()
    try:
        return validate(json.loads(path.read_text(encoding="utf-8")))
    except FileNotFoundError:
        return dict(DEFAULTS)
    except ConfigError as exc:
        raise ConfigError(f"{path}: {exc}") from exc
    except (OSError, ValueError, RecursionError) as exc:
        raise ConfigError(f"{path}: Failed to read configuration: {exc}") from exc


def save(data, path=None):
    path = path or config_path()
    text = json.dumps(validate(data), indent=2) + "\n"
    path.parent.mkdir(parents=True, exist_ok=True)
    target = Path(os.path.realpath(path))
    fd, tmp = tempfile.mkstemp(prefix=".kuai-", dir=target.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as stream:
            stream.write(text)
        os.replace(tmp, target)
    except BaseException:
        Path(tmp).unlink(missing_ok=True)
        raise
    return path


_YES = {"y": True, "yes": True, "true": True, "n": False, "no": False, "false": False}
_QUESTIONS = (
    ("scope", "Autoplay scope: all (all interactive terminals) / ssh / manual (manual only)", str),
    ("seconds_per_turn", "Seconds per turn", float),
    ("loops", "Number of loops (0 = infinite)", int),
    ("size_mode", "Image size: auto (fit window) / fixed (saved height)", str),
    ("height", "Fixed target height in rows (largest baked height: 90; shrinks to fit)", int),
    ("info", "Display system info y/n", lambda s: _YES[s]),
    ("keep", "Keep front frame after exit y/n", lambda s: _YES[s]),
    ("color", "Color mode: auto / truecolor / 256 / mono", str),
    ("glyph", "Glyph mode: auto / sextant / quadrant / half", str),
)


def _show(value):
    return {None: "auto", True: "y", False: "n"}.get(value, value) if (
        value is None or isinstance(value, bool)) else value


def configure(current, ask=input, say=print):
    """Ask every question, returning new validated settings."""
    result = dict(current)
    for key, label, parse in _QUESTIONS:
        if key == "height":
            if result["size_mode"] == "auto":
                continue
            if result["height"] is None:
                result["height"] = 34
        while True:
            answer = ask(f"{label} [{_show(result[key])}]: ").strip().lower()
            if not answer:
                break
            try:
                result[key] = check(key, parse(answer))
                break
            except ConfigError as exc:
                say(exc)
            except (ValueError, KeyError):
                say("Invalid input, please try again.")
    return validate(result)
