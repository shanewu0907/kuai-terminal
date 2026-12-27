"""Select the highest published release in each channel and verify its assets."""
import hashlib
import json
import os
import re
import subprocess
import urllib.error
import urllib.request
from pathlib import Path

REPO = "shanewu0907/kuai-terminal"
BASE = "https://shanewu0907.github.io/apt"
SITE = Path("site")


def select(releases):
    latest = {}
    for rel in releases:
        match = re.fullmatch(r"v(\d+)\.(\d+)\.(\d+)(?:-beta\.(\d+))?", rel["tag_name"])
        if not match or rel["draft"] or tuple(map(int, match.groups()[:3])) < (3, 2, 0):
            continue
        beta = match[4] is not None
        if rel["prerelease"] != beta:
            raise ValueError("release channel mismatch")
        channel = "beta" if beta else "stable"
        key = tuple(map(int, match.groups("0")))
        if channel not in latest or key > latest[channel][0]:
            latest[channel] = key, rel
    if not latest:
        raise ValueError("no published packages")
    return {channel: rel for channel, (_, rel) in latest.items()}


def fetch(release, name):
    asset, = [a for a in release["assets"] if a["name"] == name]
    url = f"https://github.com/{REPO}/releases/download/{release['tag_name']}/{name}"
    with urllib.request.urlopen(url, timeout=90) as response:
        data = response.read()
    if asset["digest"] != "sha256:" + hashlib.sha256(data).hexdigest():
        raise ValueError(f"release asset digest mismatch for {name}")
    return data


def prepare(channel, release):
    upstream = release["tag_name"][1:]
    version = upstream.replace("-beta.", "~beta.")
    checksums = fetch(release, "SHA256SUMS").decode().splitlines()
    for arch in ("amd64", "arm64"):
        name = f"kuai_{upstream}_{arch}.deb"
        data = fetch(release, name)
        if f"{hashlib.sha256(data).hexdigest()}  {name}" not in checksums:
            raise ValueError(f"checksum mismatch for {name}")
        package = SITE / "pool" / channel / arch / name
        package.parent.mkdir(parents=True, exist_ok=True)
        package.write_bytes(data)
        for field, expected in (("Package", "kuai"), ("Version", version), ("Architecture", arch)):
            actual = subprocess.check_output(["dpkg-deb", "-f", package, field], text=True).strip()
            if actual != expected:
                raise ValueError(f"unexpected {field} in {name}")


def main():
    pages = json.loads(subprocess.check_output([
        "gh", "api", "--paginate", "--slurp", f"repos/{REPO}/releases?per_page=100"]))
    latest = select(rel for page in pages for rel in page)
    versions = {channel: rel["tag_name"] for channel, rel in latest.items()}
    print(versions)
    try:
        with urllib.request.urlopen(BASE + "/versions.json", timeout=15) as response:
            old = json.load(response)
    except urllib.error.HTTPError as exc:
        if exc.code != 404:
            raise
        old = {}
    if os.environ["GITHUB_EVENT_NAME"] == "schedule":
        if versions == old:
            return
        for channel, tag in old.items():
            if channel not in versions or subprocess.call([
                    "dpkg", "--compare-versions", versions[channel][1:], "ge", tag[1:]]):
                raise ValueError("automatic downgrade or channel deletion blocked")
    for channel, release in latest.items():
        prepare(channel, release)
    (SITE / "versions.json").write_text(json.dumps(versions, sort_keys=True))
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print("changed=true", file=output)


if __name__ == "__main__":
    main()
