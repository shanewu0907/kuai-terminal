"""Linux standalone lifecycle against a local, offline release fixture."""
import hashlib
import os
import pty
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


with tempfile.TemporaryDirectory(dir=Path.cwd()) as temp:
    home = Path(temp)
    dest = home / ".local/bin/kuai"
    dest.parent.parent.mkdir(mode=0o700)
    dest.parent.mkdir(mode=0o700)
    shutil.copyfile(sys.argv[1], dest)
    dest.chmod(0o700)
    original = digest(dest)
    env = dict(HOME=temp, XDG_CONFIG_HOME=temp, LANG="C.UTF-8",
               PATH=f"{temp}:/usr/bin:/bin")
    version = "4.0.0-beta.2"
    arch = {"x86_64":"x86_64", "aarch64":"arm64"}[platform.machine()]
    name = f"kuai-terminal-{version}-linux-{arch}"
    asset = home / (name + ".tar.gz")
    # Preserve updater functionality in the replacement for the rollback test.
    copy = home / "test-copy"
    shutil.copyfile(dest, copy)
    with copy.open("ab") as fp:
        fp.write(b"offline test")
    with tarfile.open(asset, "w:gz", compresslevel=1) as bundle:
        bundle.add(copy, arcname=name+"/kuai")
    fake = home / "curl"
    fake.write_text("""#!/bin/sh
for arg; do url=$arg; done
case "$url" in
 */tags/v4.0.0-beta.2) echo '{"tag_name":"v4.0.0-beta.2","draft":false,"prerelease":true}' ;;
 */SHA256SUMS) cat "$HOME/SHA256SUMS" ;;
 */*.tar.gz) cat "$HOME/${url##*/}" ;;
 *) exit 1 ;;
esac
""")
    fake.chmod(0o700)

    def interact(*args, code=0, answer=b"y\n"):
        master, slave = pty.openpty()
        try:
            os.write(master, answer)
            result = subprocess.run([dest, *args], env=env, stdin=slave,
                                    capture_output=True, timeout=30)
            assert result.returncode == code, (args, result.stderr)
        finally:
            os.close(master)
            os.close(slave)

    sums = home / "SHA256SUMS"
    sums.write_text("0"*64 + "  " + asset.name + "\n")
    interact("up", "--version", version, code=1)
    assert digest(dest) == original
    sums.write_text(digest(asset) + "  " + asset.name + "\n")
    interact("up", "--version", version, answer=b"n\n")
    assert digest(dest) == original
    interact("up", "--version", version)
    assert digest(dest) == digest(copy)
    interact("up", "--rollback")
    assert digest(dest) == original
    interact("un")
    assert not dest.exists()
    print("Offline checksum rejection, cancellation, replacement, rollback and uninstall passed")
