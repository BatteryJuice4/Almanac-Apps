#!/usr/bin/env python3
"""Big, made-up web pages for the Browser's speed check (tests/speed/browser.sh): an article
the size of a long encyclopedia page (about 170 KB of HTML: menus, a sidebar, thousands of
links, tables, references), a 40 KB style sheet and a script that changes the page. The same
bytes every run (a fixed seed), so runs can be compared.

  tests/speed/mkpages.py OUT_DIR
"""
import os
import random
import sys

out = sys.argv[1]
os.makedirs(out, exist_ok=True)
r = random.Random(2026)
WORDS = ("hedge hawthorn blackthorn hazel field lane stake binder pleacher billhook winter "
         "spring wren robin fieldfare berry stem bank ditch shelter stock sheep water hill "
         "village parish common old new laid cut bent woven thick green brown slow").split()


def words(n):
    return " ".join(r.choice(WORDS) for _ in range(n))


def para():
    parts = []
    for _ in range(r.randint(4, 8)):
        s = words(r.randint(6, 16))
        if r.random() < 0.35:
            s = f'{s} <a href="/wiki/{r.choice(WORDS)}_{r.randint(1, 999)}" title="{words(2)}">{words(r.randint(1, 3))}</a>'
        if r.random() < 0.15:
            s += f'<sup class="reference"><a href="#cite-{r.randint(1, 300)}">[{r.randint(1, 300)}]</a></sup>'
        parts.append(s.capitalize() + ",")
    return "<p>" + " ".join(parts)[:-1] + ".</p>\n"


body = []
body.append('<div id="mw-head"><ul class="menu">' + "".join(
    f'<li><a href="/m/{i}">{words(1)}</a></li>' for i in range(40)) + "</ul></div>\n")
body.append('<div id="sidebar" class="sidebar"><ul>' + "".join(
    f'<li><a href="/s/{i}">{words(2)}</a></li>' for i in range(120)) + "</ul></div>\n")
body.append('<div id="content" class="mw-body"><h1 id="firstHeading">Hedge laying</h1>\n')
body.append('<div id="toc"><ol>' + "".join(f'<li><a href="#s{i}">{words(2)}</a></li>' for i in range(24)) + "</ol></div>\n")
for s in range(24):
    body.append(f'<h2 id="s{s}">{words(3).capitalize()}</h2>\n')
    for _ in range(r.randint(5, 9)):
        body.append(para())
    if s % 4 == 1:
        rows = "".join("<tr>" + "".join(f"<td>{words(2)}</td>" for _ in range(5)) + "</tr>" for _ in range(12))
        body.append(f'<table class="wikitable"><tr><th>Region</th><th>Style</th><th>Stakes</th><th>Binders</th><th>Notes</th></tr>{rows}</table>\n')
    if s % 5 == 2:
        body.append("<ul>" + "".join(f"<li>{words(8)}</li>" for _ in range(10)) + "</ul>\n")
body.append('<h2 id="refs">References</h2><ol class="references">' + "".join(
    f'<li id="cite-{i}"><a href="https://example.org/{i}">{words(5)}</a>, {words(4)}, {1900 + i % 120}.</li>'
    for i in range(1, 301)) + "</ol></div>\n")
body.append('<div id="footer">' + " | ".join(f'<a href="/f/{i}">{words(2)}</a>' for i in range(60)) + "</div>\n")

head = ('<!DOCTYPE html><html><head><meta charset="utf-8"><title>Hedge laying</title>'
        '<link rel="stylesheet" href="/big.css"><script src="/big.js"></script></head><body>\n')
open(os.path.join(out, "big.html"), "w").write(head + "".join(body) + "</body></html>\n")

css = []
for i in range(900):
    sel = r.choice(["#content", ".mw-body", "div", "#sidebar", "ul.menu", "table.wikitable", "p", "li", "h2", "a"])
    sel2 = r.choice(["a", "span", "p", "li", "td", "th", ".reference", "sup", "h3", "img"])
    prop = r.choice(["color: #222", "margin: 0 0 1em", "font-weight: bold", "display: block",
                     "text-transform: none", "font-style: italic", "padding: 2px 4px", "border: 1px solid #ccc",
                     "line-height: 1.6", "text-decoration: none"])
    css.append(f"{sel} {sel2}:hover, .c{i} > {sel2} {{ {prop}; }}\n")
css.append("#sidebar, #mw-head, #footer { display: none; }\n")
open(os.path.join(out, "big.css"), "w").write("".join(css))

open(os.path.join(out, "big.js"), "w").write("""
document.addEventListener('DOMContentLoaded', function () {
  var ps = document.getElementsByTagName('p');
  var n = 0;
  for (var i = 0; i < ps.length; i++) { n += ps[i].textContent.length; }
  var note = document.createElement('p');
  note.textContent = 'This page has ' + ps.length + ' paragraphs, ' + n + ' letters.';
  document.getElementById('content').appendChild(note);
});
""")
for f in ("big.html", "big.css", "big.js"):
    print(f, os.path.getsize(os.path.join(out, f)))
