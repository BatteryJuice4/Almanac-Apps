#!/usr/bin/env python3
"""Checks files Melody saved, with nothing of its own code: python3 -I filecheck.py FILE...
A .mid file: its chunks and every event, each note ended. A .wav file: read by Python's wave
module, 16 bits at 16,000 a second, loud enough, and quiet at the end."""
import struct
import sys
import wave


def midi(data):
    assert data[:8] == b"MThd\0\0\0\x06", "no header"
    kind, tracks, ticks = struct.unpack(">HHH", data[8:14])
    assert (kind, tracks) == (0, 1) and data[14:18] == b"MTrk"
    assert struct.unpack(">I", data[18:22])[0] == len(data) - 22, "the track's length"
    i, now, notes, down, ended = 22, 0, 0, {}, False

    def number():
        nonlocal i
        n = 0
        while True:
            b = data[i]
            i += 1
            n = n << 7 | b & 127
            if b < 128:
                return n

    while i < len(data):
        assert not ended, "something after the end"
        now += number()
        st = data[i]
        i += 1
        if st == 0xFF:
            what = data[i]
            i += 1
            n = number()
            i += n
            ended = what == 0x2F
        elif st & 0xF0 == 0xC0:
            i += 1
        else:
            key = (st & 15, data[i])
            assert data[i] < 128 and data[i + 1] < 128
            i += 2
            if st & 0xF0 == 0x90:
                assert key not in down, "a note begun twice"
                down[key] = now
                notes += 1
            else:
                assert st & 0xF0 == 0x80 and now > down.pop(key), "a note ended before it began"
    assert ended and not down and notes
    return "%d notes, %.1f beats" % (notes, now / ticks)


def wav(path):
    w = wave.open(path)
    assert (w.getnchannels(), w.getsampwidth(), w.getframerate()) == (1, 2, 16000)
    n = w.getnframes()
    d = struct.unpack("<%dh" % n, w.readframes(n))
    assert max(map(abs, d)) > 5000 and max(map(abs, d[-200:])) < 200
    return "%.1f s" % (n / 16000)


for f in sys.argv[1:]:
    print("  %s: %s" % (f.rsplit("/", 1)[-1], midi(open(f, "rb").read()) if f.endswith(".mid") else wav(f)))
