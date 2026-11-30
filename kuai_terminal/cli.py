"""Command line interface."""
import argparse
import os
import sys

from . import __version__, config, hook
from .player import run


def _height(text):
    return None if text == "auto" else int(text)


def parser():
    p = argparse.ArgumentParser(prog="kuai", description="Play Kuai Kuai animation in the terminal; press any key to skip.")
    p.add_argument("command", nargs="?", choices=("configure", "install-hook", "uninstall-hook"))
    p.add_argument("--version", action="version", version=__version__)
    p.add_argument("--seconds-per-turn", type=float, metavar="SEC", help="seconds per turn (default: 4)")
    p.add_argument("--loops", type=int, metavar="N", help="number of loops, 0 for infinite (default: 1)")
    p.add_argument("--height", type=_height, default=argparse.SUPPRESS, metavar="ROWS",
                   help="fixed target height in rows, or auto to fit the window")
    p.add_argument("--size-mode", choices=config.SIZE_MODES,
                   help="auto fits the window; fixed uses the saved height")
    p.add_argument("--info", action=argparse.BooleanOptionalAction, help="display system information alongside the image")
    end = p.add_mutually_exclusive_group()
    end.add_argument("--keep", dest="keep", action="store_const", const=True, help="keep front frame after playback ends (default)")
    end.add_argument("--clear", dest="keep", action="store_const", const=False, help="clear image after playback ends")
    p.add_argument("--color", choices=config.COLORS, help="color mode (default: auto)")
    p.add_argument("--glyph", choices=config.GLYPHS,
                   help="glyph character mode; auto conservatively defaults to half")
    p.add_argument("--static", action="store_true", help="display front frame only without animation")
    p.add_argument("--shell", choices=("bash", "zsh"), help="target shell for install-hook / uninstall-hook")
    p.add_argument("--startup", action="store_true", help=argparse.SUPPRESS)
    return p


def _hook(args):
    path = hook.rc_path(args.shell)
    if args.command == "install-hook":
        hook.verify_installed()
        changed, backup = hook.install(path)
        print(f"{'Updated' if changed else 'Already up to date, unchanged'}: {path}")
    else:
        changed, backup = hook.uninstall(path)
        print(f"{'Removed' if changed else 'No kuai-terminal block found'}: {path}")
    if backup:
        print(f"Backup: {backup}")
    return 0


def _configure():
    try:
        current = config.load()
    except config.ConfigError as exc:
        print(f"Existing configuration invalid, falling back to defaults: {exc}", file=sys.stderr)
        current = dict(config.DEFAULTS)
    try:
        new = config.configure(current)
    except EOFError:
        print("\nCancelled, settings unchanged.", file=sys.stderr)
        return 1
    print(f"Saved: {config.save(new)}")
    if new["scope"] != "manual":
        print("To play on terminal startup, run 'kuai install-hook'.")
    return 0


def _in_scope(scope, env):
    return scope == "all" or scope == "ssh" and any(
        env.get(k) for k in ("SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"))


def _startup(args):
    if not (sys.stdin and sys.stdin.isatty() and sys.stdout and sys.stdout.isatty()):
        return 0
    if os.environ.get("TERM", "dumb") in ("", "dumb"):
        return 0
    options = config.load()
    if args.glyph is not None:
        options["glyph"] = args.glyph
    if _in_scope(options["scope"], os.environ):
        run(options, args.static)
    return 0


def main(argv=None):
    p = parser()
    args = p.parse_args(argv)
    if args.shell and args.command not in ("install-hook", "uninstall-hook"):
        p.error("--shell is only used with install-hook / uninstall-hook")
    try:
        if args.startup:
            return _startup(args)
        if args.command == "configure":
            return _configure()
        if args.command:
            return _hook(args)
        options = config.load()
        for key in ("seconds_per_turn", "loops", "info", "keep", "color", "glyph", "size_mode"):
            if getattr(args, key) is not None:
                options[key] = getattr(args, key)
        if hasattr(args, "height"):
            options["height"] = args.height
            if args.size_mode is None:
                options["size_mode"] = "auto" if args.height is None else "fixed"
        try:
            options = config.validate(options)
        except config.ConfigError as exc:
            p.error(str(exc))
        number = run(options, args.static)
        return 128 + number if number else 0
    except KeyboardInterrupt:
        return 0 if args.startup else 130
    except BrokenPipeError:
        # avoid a second error while the interpreter flushes stdout
        os.dup2(os.open(os.devnull, os.O_WRONLY), sys.stdout.fileno())
        return 0 if args.startup else 1
    except (OSError, ValueError, hook.HookError) as exc:
        print(f"kuai: {exc}", file=sys.stderr)
        return 0 if args.startup else 1


def entry():
    sys.exit(main())
