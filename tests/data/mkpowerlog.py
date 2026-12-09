#!/usr/bin/env python3
"""Writes tests/data/powerlog/powerlog.bin: a made-up week of the system's power history
(os/firmware/os/powerlog.h: 8-byte records, time UTC, kind, percent, millivolts) ending at
2026-12-08 10:00 in New York (15:00 UTC), the time tests/powerlog.txt sets.

Each day: on at 7:30 for 20 minutes, at 12:15 for 10, at 19:00 for 40 (a reading every
30 minutes while on), an alarm at 6:45 on weekdays, a background wake every 2 hours, the
battery losing 0.5% an hour off and 6% an hour on; charged on the evening of Dec 4.
Run it again after changing it: python3 tests/data/mkpowerlog.py
"""
import os
import struct

START, ON, ALARM, BG, OFF, PLUG, UNPLUG, SAMPLE = range(1, 9)
END = 1796742000  # 2026-12-08 15:00 UTC
T0 = END - 7 * 86400
NY = -5 * 3600  # EST

recs = []
pct = 80.0


def mv(p):
    return int(3300 + p * 9)


def note(t, kind):
    recs.append((t, kind, int(round(pct)), mv(pct)))


t = T0
note(t, START)
note(t + 60, OFF)
events = []
for day in range(8):
    base = T0 - (T0 + NY) % 86400 + day * 86400  # local midnight, as UTC
    wd = (4 + day) % 7  # 2026-12-01 was a Tuesday: T0 is Tue Dec 1
    if wd not in (0, 6):
        events.append((base + 6 * 3600 + 45 * 60 - NY, "alarm", 2 * 60))
    for h, m, length in ((7, 30, 20), (12, 15, 10), (19, 0, 40)):
        events.append((base + h * 3600 + m * 60 - NY, "on", length * 60))
    for h in range(0, 24, 2):
        events.append((base + h * 3600 + 5 * 60 - NY, "bg", 60))
charge = (T0 + 3 * 86400 + 20 * 3600 - NY, T0 + 4 * 86400 + 7 * 3600 - NY)  # Dec 4-5
events.sort()
last = T0 + 60
plugged = False
charged = False
for when, what, length in events:
    if when + length > END:
        break
    if not plugged and not charged and when >= charge[0]:
        pct -= (charge[0] - last) / 3600 * 0.5
        note(charge[0], PLUG)
        plugged = True
        last = charge[0]
    if plugged and when >= charge[1]:
        pct = 100.0
        note(charge[1], UNPLUG)
        plugged = False
        charged = True
        last = charge[1]
    if not plugged:
        pct -= (when - last) / 3600 * 0.5
    note(when, {"alarm": ALARM, "on": ON, "bg": BG}[what])
    k = 1800
    while k < length:
        if not plugged:
            pct -= 1800 / 3600 * 6
        note(when + k, SAMPLE)
        k += 1800
    if not plugged:
        pct -= (length % 1800 or 1800) / 3600 * 6
    note(when + length, OFF)
    last = when + length
# the test turns it on at END
here = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(here, "powerlog", "powerlog.bin"), "wb") as f:
    for t, k, p, m in recs:
        f.write(struct.pack("<IBbH", t, k, max(0, min(100, p)), m))
print("mkpowerlog: %d records, ends at %d%%" % (len(recs), round(pct)))
