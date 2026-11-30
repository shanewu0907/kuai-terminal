import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from kuai_terminal import config


class ConfigTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "sub" / "config.json"

    def test_defaults_and_roundtrip(self):
        self.assertEqual(config.load(self.path), config.DEFAULTS)
        wanted = {**config.DEFAULTS, "scope": "ssh", "height": 10, "loops": 0}
        config.save(wanted, self.path)
        self.assertEqual(config.load(self.path), wanted)
        self.assertEqual(os.listdir(self.path.parent), ["config.json"])

    def test_rejects_bad_values(self):
        for bad in ([], {"x": 1}, {"scope": "nope"}, {"scope": []}, {"loops": True}, {"loops": -1},
                    {"loops": 1.5}, {"height": 1}, {"height": "5"}, {"info": 1}, {"keep": None},
                    {"color": 256}, {"glyph": "invalid"}, {"glyph": 6}, {"size_mode": "other"},
                    {"size_mode": "fixed", "height": None}, {"seconds_per_turn": 0}, {"seconds_per_turn": float("nan")},
                    {"seconds_per_turn": float("inf")}, {"seconds_per_turn": True}):
            with self.subTest(bad), self.assertRaises(config.ConfigError):
                config.validate(bad)

    def test_bad_file(self):
        self.path.parent.mkdir()
        for raw in (b"{", b"\xff", b'{"seconds_per_turn": NaN}'):
            self.path.write_bytes(raw)
            with self.subTest(raw), self.assertRaises(config.ConfigError):
                config.load(self.path)

    def test_xdg(self):
        base = str(self.path.parent)
        with mock.patch.dict(os.environ, XDG_CONFIG_HOME=base):
            self.assertEqual(config.config_path(), Path(base) / "kuai-terminal" / "config.json")
        with mock.patch.dict(os.environ, XDG_CONFIG_HOME="relative"):
            self.assertEqual(config.config_path().parts[-3:], (".config", "kuai-terminal", "config.json"))

    def test_configure_retries_and_keeps_blank(self):
        answers = iter(["bad", "manual", "2.5", "0", "auto", "y", "n", "", "sextant"])
        messages = []
        new = config.configure(dict(config.DEFAULTS), lambda _: next(answers), messages.append)
        self.assertEqual(len(messages), 1)
        self.assertEqual(new, dict(scope="manual", seconds_per_turn=2.5, loops=0, height=None,
                                   info=True, keep=False, color="auto", glyph="sextant", size_mode="auto"))

    def test_existing_config_gains_conservative_glyph_default(self):
        self.path.parent.mkdir()
        self.path.write_text('{"scope":"ssh","height":34}', encoding="utf-8")
        result = config.load(self.path)
        self.assertEqual(result["glyph"], "auto")
        self.assertEqual(result["height"], 34)
        self.assertEqual(result["scope"], "ssh")
        self.assertEqual(result["size_mode"], "fixed")
        self.assertEqual(config.validate({"height": None})["size_mode"], "auto")

    def test_cli_size_mode_and_legacy_height_flags(self):
        from kuai_terminal import cli
        fixed = {**config.DEFAULTS, "height": 34, "size_mode": "fixed"}
        with mock.patch.object(config, "load", side_effect=lambda: dict(fixed)), mock.patch.object(cli, "run", return_value=0) as run:
            for args, expected in (([], ("fixed", 34)), (["--height", "auto"], ("auto", None)),
                                   (["--height", "54"], ("fixed", 54)),
                                   (["--size-mode", "auto"], ("auto", 34))):
                cli.main(args)
                options = run.call_args.args[0]
                self.assertEqual((options["size_mode"], options["height"]), expected)

    def test_configure_fixed_height_and_auto_keep_target(self):
        answers = iter(["", "", "", "fixed", "46", "", "", "", ""])
        configured = config.configure(dict(config.DEFAULTS), lambda _: next(answers))
        self.assertEqual((configured["size_mode"], configured["height"]), ("fixed", 46))
        answers = iter(["", "", "", "auto", "", "", "", ""])
        configured = config.configure(configured, lambda _: next(answers))
        self.assertEqual((configured["size_mode"], configured["height"]), ("auto", 46))

    def test_cli_keeps_configured_glyph_and_supports_override(self):
        from kuai_terminal import cli
        with mock.patch.object(config, "load", return_value={**config.DEFAULTS, "glyph": "sextant"}), mock.patch.object(cli, "run", return_value=0) as run:
            self.assertEqual(cli.main(["--static"]), 0)
            self.assertEqual(run.call_args.args[0]["glyph"], "sextant")
            self.assertEqual(cli.main(["--glyph", "half"]), 0)
            self.assertEqual(run.call_args.args[0]["glyph"], "half")

    def test_cli_help_and_configure_prompts_are_english(self):
        import io
        from contextlib import redirect_stdout
        from kuai_terminal import cli
        out = io.StringIO()
        with redirect_stdout(out), self.assertRaises(SystemExit) as exit_status:
            cli.main(["--help"])
        self.assertEqual(exit_status.exception.code, 0)
        self.assertTrue(out.getvalue().isascii())
        prompts = []
        def ask(prompt):
            prompts.append(prompt)
            return ""
        self.assertEqual(config.configure(dict(config.DEFAULTS), ask), config.DEFAULTS)
        self.assertEqual(len(prompts), 8)
        self.assertTrue(all(prompt.isascii() for prompt in prompts))


if __name__ == "__main__":
    unittest.main()
