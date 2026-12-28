"""Exercise the packaged CLI with disposable user directories and no live profiles."""
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

exe = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as root:
    home = Path(root)
    env = dict(os.environ, HOME=root, USERPROFILE=root, XDG_CONFIG_HOME=str(home/"config"),
               XDG_STATE_HOME=str(home/"state"), ZDOTDIR=root, SHELL="/bin/bash",
               LC_ALL="en_US.UTF-8", KUAI_LANG="")

    def run(*args, code=0, extra=None):
        r = subprocess.run([exe, *args], env={**env, **(extra or {})}, cwd=root, input=b"",
                           capture_output=True, timeout=15)
        assert r.returncode == code, (args, r.returncode, r.stdout, r.stderr)
        return r.stdout.decode().strip()

    for system, language in [("zh_TW.UTF-8","zh-TW"),("zh_CN","zh-CN"),("ko_KR","ko"),
                             ("ja_JP","ja"),("de_DE","en")]:
        text = run("-h",extra={"LC_ALL":system})
        assert text == run("--lang",language,"--help") and "--max-memory" in text
    assert len({run("-h","-L",lang) for lang in ("zh-TW","zh-CN","ko","ja","en")}) == 5
    for tint in ("blue","purple","pink","orange","white","black","#ff69B4","255,105,180",
                 "random","lucky","rainbow","cycle","breathing"):
        run("-b",tint,"-w")
        assert run("conf","g","tint") == tint
    run("-a","bounce,reverse,fade","-D","below","-F","ram,cpu","-A","blue","-U","notify","-w")
    for setting, expected in (("animation","bounce,reverse,fade"),("fields","ram,cpu"),("layout","below"),("accent","blue"),("updates","notify")):
        assert run("conf","g",setting) == expected
    run("-a","spin,,random",code=2)
    run("-F","ram,ram",code=2)
    run("dr")
    run("up","--version","bad",code=1)
    run("conf","r")
    assert run("th","ls") == "* builtin"
    (home/"sample.gif").write_bytes(bytes.fromhex("47494638396101000100800000ff00000000002c00000000010001000002024401003b"))
    run("th","create","sample.gif")
    run("th","set","sample")
    run("th","preview","builtin")
    run("th","export","sample","bag.zip")
    (home/"config/kuai-terminal/themes/sample.gif").unlink()
    assert run("th","ls") == "* builtin"
    run("th","install","bag.zip")
    run("th","install","bag.zip",code=1)
    run("th","p","sample")
    run("th","reset")
    run("th","preview","missing",code=1)
    print("Animation, info settings, diagnostics, theme preview and ZIP round trip OK")
    run("-G","-w")
    assert run("conf","g","display") == "gif"
    run("--8bit","-w")
    assert run("conf","g","display") == "8bit"
    run("conf","s","display","gif")
    run("-8","-w")
    assert run("conf","g","display") == "8bit"
    run("conf","s","tint","rainbow")
    run("ps","s","rainbow")
    run("conf","e","rainbow.json")
    run("conf","r","tint")
    run("ps","o","rainbow")
    assert run("conf","g","tint") == "rainbow"
    run("ps","d","rainbow")
    run("conf","r","tint")
    run("conf","i","rainbow.json")
    run("-b","#ff66gg","-w",code=2)
    run("conf","s","tint","0,256,1",code=1)
    assert run("conf","g","tint") == "rainbow"
    print("Tint presets, import/export and invalid color handling OK")
    run("-b","red","-L","ja","--save","--fps","15","--max-cpu","8","--max-memory","16")
    assert run("-h") == run("-L","ja","-h")
    assert run("-h",extra={"KUAI_LANG":"ko"}) == run("-L","ko","-h")
    assert run("conf","g","tint") == "red"
    run("ps","s","quiet")
    assert run("preset","list") == "quiet"
    run("config","set","height","34")
    assert run("config","get","size_mode") == "fixed"
    run("config","export","output.json")
    run("conf","r")
    run("config","import","output.json")
    assert run("conf","g","height") == "34"
    run("preset","load","quiet")
    assert run("conf","g","height") == "null"
    run("ps","d","quiet")
    assert run("ps","l") == ""
    run("ps","s","../config",code=1)
    run("config","set","fps","31",code=1)
    run("conf","i","missing.json",code=1)
    assert run("conf","g","fps") == "15"
    run("-L","auto","-w")
    assert run("conf","g","lang") == "auto"
    metrics = json.loads(run("--benchmark"))
    assert metrics["frames"] > 0 and metrics["bytes"] > 0
    assert metrics["fps_limit"] == 15 and metrics["cache_limit_bytes"] == 16*1024**2
    assert run("--startup") == ""
    print("5 locales, settings, presets, benchmark, startup OK")

    entry = home/".local/bin/kuai"
    entry.parent.mkdir(parents=True)
    legacy = home/"old-venv-entry"
    legacy.write_bytes(b"previous version")
    if os.name == "posix":
        entry.symlink_to("../../old-venv-entry")
    else:
        entry.write_bytes(legacy.read_bytes())
    rc = home/".bashrc"
    original = b"# old\n# >>> kuai-terminal >>>\nold --startup\n# <<< kuai-terminal <<<\n# end"
    rc.write_bytes(original)
    cfg = home/"config/kuai-terminal/config.json"
    before = cfg.read_bytes()
    check = json.loads(run("migrate","--check","-p","bash"))
    assert Path(check["entry"]) == entry and rc.read_bytes() == original
    run("mg","-p","bash")
    assert entry.read_bytes() == exe.read_bytes() and b"old --startup" not in rc.read_bytes()
    installed = rc.read_bytes()
    rc.write_bytes(installed+b"\n# changed")
    run("mg","-u",code=1)
    assert rc.read_bytes().endswith(b"# changed")
    rc.write_bytes(installed)
    run("migrate","--undo")
    assert entry.read_bytes() == legacy.read_bytes() and rc.read_bytes() == original
    assert cfg.read_bytes() == before
    if os.name == "posix":
        assert entry.is_symlink() and os.readlink(entry) == "../../old-venv-entry"
    print("Migration, change detection, rollback and config preservation OK")
