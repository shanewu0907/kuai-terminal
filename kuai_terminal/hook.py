"""Safely add/remove the marked startup block in a shell rc file."""
import hashlib
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

BEGIN = b"# >>> kuai-terminal >>>"
END = b"# <<< kuai-terminal <<<"
BLOCK = re.compile(
    rb"^" + re.escape(BEGIN) + rb"( nl)?\r?\n(?:(?!# (?:>>>|<<<) kuai-terminal).*\n)*?"
    + re.escape(END) + rb"\r?(?:\n|\Z)", re.M)
MARKER = re.compile(rb"^# (?:>>> kuai-terminal >>>|<<< kuai-terminal <<<)", re.M)
# Drops the '' (cwd) path entry so a new terminal never imports code from the
# current directory; does nothing once the package is uninstalled.
_PATH = 'import sys; sys.path[:] = [p for p in sys.path if p]; import importlib.util as u; '
STARTUP = _PATH + (
    'u.find_spec("kuai_terminal") or sys.exit(0); '
    'from kuai_terminal.cli import main; sys.exit(main(["--startup"]))')


class HookError(RuntimeError):
    pass


def rc_path(shell=None, env=None):
    env = os.environ if env is None else env
    shell = shell or os.path.basename(env.get("SHELL", ""))
    if shell == "bash":
        return Path.home() / ".bashrc"
    if shell == "zsh":
        zdot = env.get("ZDOTDIR", "")
        return (Path(zdot) if os.path.isabs(zdot) else Path.home()) / ".zshrc"
    raise HookError("Cannot determine shell; please specify --shell bash or --shell zsh")


def verify_installed():
    """The hook runs outside this directory, so the package must be installed."""
    if getattr(sys, "frozen", False):
        if not os.path.isfile(sys.executable):
            raise HookError("The standalone executable is missing")
        return
    result = subprocess.run(
        [sys.executable, "-c", _PATH + 'sys.exit(not u.find_spec("kuai_terminal"))'],
        cwd=Path.home(), stdin=subprocess.DEVNULL, capture_output=True)
    if result.returncode:
        raise HookError("kuai-terminal is not installed in the current Python environment; please install with pipx or pip first")


def block(newline_added=False, executable=None):
    executable = os.path.abspath(executable or sys.executable)
    if "\n" in executable or "\r" in executable:
        raise HookError("Python path contains newlines, cannot install")
    exe = shlex.quote(executable)
    invocation = (exe + ' --startup' if getattr(sys, "frozen", False)
                  else exe + ' -c ' + shlex.quote(STARTUP))
    body = (
        'case $- in *i*)\n'
        '  if [ -t 0 ] && [ -t 1 ] && [ "${TERM:-dumb}" != dumb ] && [ -x ' + exe + ' ]; then\n'
        f'    {invocation} || :\n'
        '  fi ;;\n'
        'esac\n')
    return (BEGIN + (b" nl" if newline_added else b"") + b"\n"
            + os.fsencode(body) + END + b"\n")


def _find(data):
    """The single well-formed block, None, or an error for damaged markers."""
    found = list(BLOCK.finditer(data))
    if len(found) > 1 or len(MARKER.findall(data)) != 2 * len(found):
        raise HookError("kuai-terminal markers are incomplete or duplicated; please check manually, file unchanged")
    return found[0] if found else None


def with_block(data, executable=None):
    match = _find(data)
    if match:
        return (data[:match.start()] + block(bool(match[1]), executable) + data[match.end():])
    missing = bool(data) and not data.endswith(b"\n")
    return data + (b"\n" if missing else b"") + block(missing, executable)


def without_block(data):
    match = _find(data)
    if not match:
        return data
    before, after = data[:match.start()], data[match.end():]
    if match[1] and not after and before.endswith(b"\n"):
        before = before[:-1]  # the newline we added
    return before + after


def _read(path):
    try:
        return path.read_bytes()
    except FileNotFoundError:
        return None


def _digest(data):
    return None if data is None else hashlib.sha256(data).digest()


def _backup(path, data):
    stem = f"{path}.kuai-backup-{time.strftime('%Y%m%d%H%M%S')}"
    for number in range(1000):
        target = Path(stem + (f"-{number}" if number else ""))
        try:
            fd = os.open(target, os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_BINARY", 0), 0o600)
        except FileExistsError:
            continue
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        shutil.copymode(path, target)
        return target
    raise HookError("Failed to create backup file")


def update(path, change):
    """Apply change(bytes) -> bytes. Returns (changed, backup path or None)."""
    path = Path(os.path.realpath(path))  # keep symlinked dotfiles as symlinks
    original = _read(path)
    digest = _digest(original)
    new = change(original or b"")
    if new == (original or b""):
        return False, None
    backup = None if original is None else _backup(path, original)
    fd, name = tempfile.mkstemp(prefix=".kuai-", dir=path.parent)
    tmp = Path(name)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(new)
            stream.flush()
            os.fsync(stream.fileno())
        if original is None:
            tmp.chmod(0o644)
        else:
            old, made = path.stat(), tmp.stat()
            if (old.st_uid, old.st_gid) != (made.st_uid, made.st_gid):
                os.chown(tmp, old.st_uid, old.st_gid)
            shutil.copymode(path, tmp)
        if _digest(_read(path)) != digest:
            raise HookError(f"{path} was modified during processing; aborted without writing, please try again")
        os.replace(tmp, path)
    finally:
        tmp.unlink(missing_ok=True)
    return True, backup


def install(path):
    return update(path, with_block)


def uninstall(path):
    return update(path, without_block)
