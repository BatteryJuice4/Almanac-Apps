#!/usr/bin/env python3
"""Writes Crossword's own puzzles (apps/crossword.pda/puzzles/*.ipuz), our own grids and clues.

Run after changing one here: python3 tools/mkpuzzles.py
A puzzle is its rows ('#' a block) and a clue for every word, by the word: a word without a
clue, or a clue without a word, stops the program.
"""
import json
import os

PUZZLES = {
    "mini1": ("Mini 1", ["#AGO#", "FLUFF", "ELITE", "NOSED", "#TEN#"], {
        "AGO": "In the past", "FLUFF": "Pocket lint", "ELITE": "The chosen few", "NOSED": "Moved forward slowly, as a car",
        "TEN": "Fingers, all told", "ALLOT": "Share out", "GUISE": "False appearance", "OFTEN": "Many a time",
        "FEN": "Marshy land", "FED": "Gave dinner to"}),
    "mini2": ("Mini 2", ["HOT##", "AWED#", "TEPID", "#DELI", "##ELM"], {
        "HOT": "Like fresh coffee", "AWED": "Filled with wonder", "TEPID": "Neither warm nor cold", "DELI": "Sandwich shop",
        "ELM": "Tree with lopsided leaves", "HAT": "It goes to your head", "OWED": "Had yet to pay", "TEPEE": "Tent of the plains",
        "DILL": "Pickling herb", "DIM": "Turn down the lights"}),
    "week": ("A Busy Week", ["WAS#FOR", "ART#RAY", "REUNITE", "##DOE##", "BLITZED", "AYE#ERR", "RED#SAY"], {
        "WAS": "Used to be", "FOR": "Not against", "ART": "Gallery hangings", "RAY": "Bit of sunshine", "REUNITE": "Bring together again",
        "DOE": "She has no antlers", "BLITZED": "Dealt with in one intense go", "AYE": "Sailor's yes", "ERR": "Slip up",
        "RED": "Stop light", "SAY": "Put into words", "WAR": "Card game that is all luck", "ARE": "Exist, for more than one",
        "STUDIED": "Got ready for the exam", "NOT": "Word of denial", "FRIEZES": "Decorated bands along walls", "OAT": "Porridge grain",
        "RYE": "Dark bread grain", "BAR": "Piece of chocolate, or of soap", "LYE": "Soap maker's need", "ERA": "Long stretch of history",
        "DRY": "In need of rain"}),
    "safe": ("Safe and Sound", ["NAPS#ITEM", "ARIA#NOVA", "REEF#JOIN", "CAREFULLY", "###GAS###", "AMOUNTING", "COMA#IDOL", "EVER#CEDE", "SEND#EASE"], {
        "NAPS": "Afternoon rests", "ITEM": "Thing on a list", "ARIA": "Song at the opera", "NOVA": "Suddenly bright star", "REEF": "Coral home",
        "JOIN": "Become a member", "CAREFULLY": "How to carry eggs", "GAS": "Neither solid nor liquid", "AMOUNTING": "Adding up (to)",
        "COMA": "Haze round a comet's head", "IDOL": "One who is worshipped", "EVER": "At any time", "CEDE": "Give up, as land", "SEND": "Post",
        "EASE": "Lack of effort", "NARC": "Drugs officer, in slang", "ACES": "Highest cards", "AREA": "Length times width", "MOVE": "Player's turn at chess",
        "PIER": "Place to walk over the waves", "OMEN": "Sign of things to come", "SAFEGUARD": "Protection", "FAN": "Summer breeze maker",
        "INJUSTICE": "Wrong that a court should right", "TOOL": "Hammer or saw", "IDEA": "Light bulb, in a cartoon", "EVIL": "Wicked",
        "NODS": "Agrees without a word", "MANY": "A lot", "GLEE": "Great delight"}),
}


def words(rows):
    h, w = len(rows), len(rows[0])
    at = lambda r, c: 0 <= r < h and 0 <= c < w and rows[r][c] != "#"
    n, out, grid = 0, {"Across": [], "Down": []}, []
    for r in range(h):
        line = []
        for c in range(w):
            if not at(r, c):
                line.append("#")
                continue
            a = not at(r, c - 1) and at(r, c + 1)
            d = not at(r - 1, c) and at(r + 1, c)
            n += a or d
            line.append(n if a or d else 0)
            for yes, name, dr, dc in ((a, "Across", 0, 1), (d, "Down", 1, 0)):
                if yes:
                    word, y, x = "", r, c
                    while at(y, x):
                        word, y, x = word + rows[y][x], y + dr, x + dc
                    out[name].append((n, word))
        grid.append(line)
    return grid, out


here = os.path.dirname(os.path.abspath(__file__))
for name, (title, rows, clues) in PUZZLES.items():
    assert len({len(r) for r in rows}) == 1, name
    grid, found = words(rows)
    left = dict(clues)
    lists = {k: [[n, left.pop(w)] for n, w in v] for k, v in found.items()}
    assert not left, (name, left)
    doc = {"version": "http://ipuz.org/v2", "kind": ["http://ipuz.org/crossword#1"], "title": title, "author": "Almanac Apps",
           "copyright": "Part of Almanac Apps, GPL-3.0-or-later", "dimensions": {"width": len(rows[0]), "height": len(rows)},
           "puzzle": grid, "solution": [list(r) for r in rows], "clues": lists}
    with open(os.path.join(here, "..", "apps", "crossword.pda", "puzzles", name + ".ipuz"), "w") as f:
        f.write("{\n" + ",\n".join("%s: %s" % (json.dumps(k), json.dumps(v)) for k, v in doc.items()) + "\n}\n")
print("mkpuzzles: " + ", ".join(PUZZLES))
