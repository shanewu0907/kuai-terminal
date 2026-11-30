"""Fragmented ASCII row model: validates protocol behavior, not real fonts."""
import io
import re
import unittest
from unittest import mock

from kuai_terminal import player
from kuai_terminal.config import DEFAULTS


class RowDisplay:
    def __init__(self, synchronized):
        self.supported = synchronized
        self.hold = False
        self.grid = list('AAAA')
        self.visible = 'AAAA'
        self.row, self.col = 1, 0
        self.pending = ''
        self.snapshots = [self.visible]

    def feed(self, fragment):
        for char in fragment:
            if self.pending or char == '\x1b':
                self.pending += char
                if not re.fullmatch(r'\x1b\[[0-9;?]*[A-Za-z]', self.pending):
                    continue
                token, self.pending = self.pending, ''
                if token == player.SYNC_BEGIN and self.supported:
                    self.hold = True
                elif token == player.SYNC_END and self.supported:
                    self.hold = False
                elif token.endswith('H'):
                    coords = token[2:-1].split(';')
                    self.row, self.col = int(coords[0]), int(coords[1]) - 1
                elif token == '\x1b[2K' and self.row == 1:
                    self.grid = [' '] * 4
                elif token == '\x1b[K' and self.row == 1:
                    self.grid[self.col:] = [' '] * max(0, 4 - self.col)
            elif self.row == 1:
                if self.col < 4:
                    self.grid[self.col] = char
                self.col += 1
            if not self.hold:
                self.visible = ''.join(self.grid)
                self.snapshots.append(self.visible)


class Output(io.StringIO):
    encoding = 'utf-8'


class FrameUpdatesTest(unittest.TestCase):
    def make_player(self):
        out = Output()
        with mock.patch.object(player.Player, 'terminal_size', return_value=(80, 24)):
            instance = player.Player(dict(DEFAULTS), out, None, {})
        instance.alternate = True
        instance.drawn = ['AAAA']
        instance.lines = lambda _: ['BBBB']
        return instance, out

    def test_fragmented_row_replacement_has_no_black_intermediate_row(self):
        instance, out = self.make_player()
        with mock.patch.object(instance, 'terminal_size', return_value=(80, 24)):
            instance.draw(0)
        data = out.getvalue()
        self.assertNotIn('\x1b[2K', data)
        self.assertTrue(data.startswith(player.SYNC_BEGIN))
        self.assertTrue(data.endswith(player.SYNC_END))
        # Arbitrary transport boundaries include partial CSI sequences.
        for supported in (True, False):
            for chunk_size in (1, 2, 7, 64):
                display = RowDisplay(supported)
                for offset in range(0, len(data), chunk_size):
                    display.feed(data[offset:offset + chunk_size])
                self.assertEqual(display.visible, 'BBBB')
                self.assertNotIn('    ', display.snapshots)
                if supported:
                    self.assertTrue(set(display.snapshots) <= {'AAAA', 'BBBB'})
        old = RowDisplay(False)
        old.feed('\x1b[1;1H\x1b[2KBBBB')
        self.assertIn('    ', old.snapshots)

    def test_resize_clear_is_deferred_inside_the_new_frame(self):
        instance, out = self.make_player()
        with mock.patch.object(instance, 'terminal_size', return_value=(100, 40)):
            instance.resized()
            self.assertEqual(out.getvalue(), '')
            self.assertTrue(instance.clear_pending)
            instance.draw(0)
        data = out.getvalue()
        self.assertLess(data.index(player.SYNC_BEGIN), data.index('\x1b[2J'))
        self.assertLess(data.index('BBBB'), data.index(player.SYNC_END))
        self.assertFalse(instance.clear_pending)

    def test_partial_failed_write_closes_sync_before_leaving_alternate(self):
        instance, out = self.make_player()
        writes = []
        original = instance.write
        def interrupted(text):
            writes.append(text)
            if len(writes) == 2:
                # Simulate failure after the terminal received the frame prefix.
                original(player.SYNC_BEGIN)
                raise OSError('simulated transport failure')
            original(text)
        instance.write = interrupted
        instance.animate = lambda _: instance.write_frame('BBBB')
        with self.assertRaises(OSError):
            instance.play(None)
        data = out.getvalue()
        self.assertLess(data.index(player.SYNC_END), data.index('\x1b[?1049l'))
        self.assertFalse(instance.sync_active)
        self.assertTrue(data.endswith('\x1b[?25h'))
