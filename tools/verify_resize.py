"""POSIX PTY regression checks; this does not emulate terminal font rendering."""
import argparse
import fcntl
import gzip
import json
import os
from pathlib import Path
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time


def capture(command, args, changes=(), stop_after=None):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 100, 200, 0, 0))
    before = termios.tcgetattr(slave)
    def session():
        os.setsid()
        fcntl.ioctl(0, termios.TIOCSCTTY, 0)
    with tempfile.TemporaryDirectory() as config_home:
        env = {**os.environ, 'TERM': 'xterm-256color', 'COLORTERM': 'truecolor',
               'XDG_CONFIG_HOME': config_home, 'PYTHONIOENCODING': 'utf-8'}
        proc = subprocess.Popen(command + args, cwd='/tmp', stdin=slave, stdout=slave,
                                stderr=slave, env=env, preexec_fn=session)
        started, raw, pending, applied, sent = time.monotonic(), bytearray(), list(changes), [], False
        try:
            while True:
                elapsed = time.monotonic() - started
                if proc.poll() is None:
                    while pending and elapsed >= pending[0][0]:
                        _, rows, cols = pending.pop(0)
                        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', rows, cols, 0, 0))
                        proc.send_signal(signal.SIGWINCH)
                        applied.append((rows, cols))
                    if stop_after is not None and elapsed >= stop_after and not sent:
                        os.write(master, b'x')
                        sent = True
                if select.select([master], [], [], .02)[0]:
                    raw.extend(os.read(master, 65536))
                elif proc.poll() is not None:
                    break
                if elapsed > 30:
                    raise RuntimeError('PTY timeout')
        finally:
            if proc.poll() is None:
                proc.kill()
            proc.wait()
            after = termios.tcgetattr(slave)
            os.close(master)
            os.close(slave)
        text = raw.decode('utf-8')
        enters, leaves = text.count('\x1b[?1049h'), text.count('\x1b[?1049l')
        if leaves:
            alternate, normal = text.split('\x1b[?1049l', 1)
        else:
            alternate, normal = '', text
        visible = re.sub(r'\x1b\[[0-9;?]*[A-Za-z]', '', normal)
        result = dict(exit_code=proc.returncode, seconds=time.monotonic()-started,
                      bytes=len(raw), termios_restored=before == after,
                      alternate_enters=enters, alternate_leaves=leaves,
                      alternate_newlines=alternate.count('\n'),
                      normal_rows=normal.count('\n'),
                      max_normal_columns=max((len(line.rstrip('\r')) for line in visible.splitlines()), default=0),
                      normal_screen_clears=normal.count('\x1b[2J'),
                      pre_row_erases=alternate.count('\x1b[2K'),
                      sync_begin=alternate.count('\x1b[?2026h'),
                      sync_end=alternate.count('\x1b[?2026l'),
                      max_sync_frame_bytes=max((len(frame.encode('utf-8')) for frame in
                          re.findall(r'\x1b\[\?2026h(.*?)\x1b\[\?2026l', alternate, re.S)), default=0),
                      applied_resizes=applied, key_sent=sent,
                      cursor_restored='\x1b[?25h' in text)
        return result, bytes(raw)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path)
    parser.add_argument('--executable', default=str(Path.home() / '.local/bin/kuai'))
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    if args.source:
        code = f'import sys;sys.path.insert(0,{str(args.source.resolve())!r});from kuai_terminal.cli import main;sys.exit(main(sys.argv[1:]))'
        command = [sys.executable, '-c', code]
    else:
        command = [args.executable]
    results = {}
    cases = {
        'resize': (['--loops', '0', '--height', 'auto', '--glyph', 'quadrant', '--color', 'truecolor'],
                   ((.2, 40, 100), (.4, 16, 50), (.6, 80, 160), (.8, 4, 6),
                    (1.0, 60, 120), (1.2, 24, 80), (1.4, 100, 200)), 2.4),
        'auto-static': (['--static', '--height', 'auto', '--glyph', 'quadrant', '--color', 'truecolor'], (), None),
        'fixed-static': (['--static', '--height', '34', '--glyph', 'quadrant', '--color', 'truecolor'], (), None),
        'large-animation': (['--loops', '0', '--height', '90', '--glyph', 'quadrant', '--color', 'truecolor'], (), 1.2),
    }
    for name, (options, changes, stop_after) in cases.items():
        result, raw = capture(command, options, changes, stop_after)
        (args.output / (name + '.ansi.gz')).write_bytes(gzip.compress(raw, mtime=0))
        results[name] = result
    (args.output / 'results.json').write_text(json.dumps(results, indent=2) + '\n')
    print(json.dumps(results, indent=2))
    if args.check:
        resize = results['resize']
        assert resize['exit_code'] == 0 and resize['termios_restored'], resize
        assert resize['alternate_enters'] == resize['alternate_leaves'] == 1, resize
        assert resize['alternate_newlines'] == 0 and resize['normal_rows'] == 90, resize
        assert resize['normal_screen_clears'] == 0 and resize['cursor_restored'], resize
        assert len(resize['applied_resizes']) == 7 and resize['key_sent'], resize
        assert results['auto-static']['normal_rows'] == 90, results
        assert results['auto-static']['max_normal_columns'] == 152, results
        assert results['fixed-static']['normal_rows'] == 34, results
        for name in ('resize', 'large-animation'):
            case = results[name]
            assert case['pre_row_erases'] == 0, case
            assert case['sync_begin'] == case['sync_end'] > 0, case
            assert case['normal_rows'] == 90 and case['cursor_restored'], case
        assert all(result['exit_code'] == 0 and result['termios_restored'] for result in results.values()), results


if __name__ == '__main__':
    main()
