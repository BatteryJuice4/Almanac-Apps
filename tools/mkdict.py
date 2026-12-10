#!/usr/bin/env python3
"""Turns a WordNet in the Global WordNet Association's XML format (WN-LMF) into a
dictionary file for the Almanac's Dictionary app.

    python3 tools/mkdict.py english-wordnet-2024.xml english.dict [--title "English"]

Open English WordNet (https://en-word.net, CC BY 4.0) publishes this format; so do other
wordnets. Only Python's standard library is used. Copy the result to the card's
PDA/appdata/dictionary/.

The file (all numbers little-endian; varint: 7 bits a byte, low first; "ALDIC" version 1;
read by crates/dict):

  Header, 128 bytes:
    0   "ALDIC\\0" and u16 version (1)
    8   u32 flags (0)
    12  u32 word count
    16  u32 block count, u32 offset of the block index, u32 its length
    28  u32 offset of the blocks, u32 their length
    36  u32 offset of the entries, u32 their length
    44  u32 offset of the synsets, u32 their length
    52  u32 offset of the credit, u32 its length (ASCII: the source and its license)
    60  u32 synset count
    64  40 bytes: the title (ASCII, NUL-padded); 24 bytes 0
  Block index: per block: u32 offset (from the blocks' start), u16 length, u8 the length
    of its first key, the key.
  Blocks: up to 64 keys each, in order: u8 length, the key (lower case ASCII), varint the
    offset of its entry (from the entries' start).
  Entries: varint length + the word as written; u8 flags; flags 0: varint count, the
    offsets of its synsets (from the synsets' start), commonest sense first; flags 1 (a
    form such as "mice"): varint count, the offsets of the entries it is a form of.
  Synsets: u8 part of speech (n v a s r), varint word count + the words (varint length +
    text), varint length + the definition, varint count + the examples, varint count +
    relations: u8 kind (1 kind of, 2 kinds, 3 part of, 4 has part, 5 opposite, 6 similar,
    7 also see), varint length + the word it leads to.
  Text is ASCII: accents are removed (the device's fonts draw ASCII only).
"""
import argparse
import struct
import sys
import unicodedata
import xml.etree.ElementTree as ET

POS_ORDER = {"n": 0, "v": 1, "a": 2, "s": 2, "r": 3}
POS_CODE = {"n": b"n", "v": b"v", "a": b"a", "s": b"s", "r": b"r"}
RELS = {"hypernym": 1, "instance_hypernym": 1, "hyponym": 2, "instance_hyponym": 2,
        "part_holonym": 3, "member_holonym": 3, "substance_holonym": 3,
        "part_meronym": 4, "member_meronym": 4, "substance_meronym": 4,
        "antonym": 5, "similar": 6, "also": 7}
REL_MAX = 12  # of each kind, for a synset
BLOCK = 64


def ascii_text(s):
    s = unicodedata.normalize("NFKD", s or "")
    s = "".join(c for c in s if not unicodedata.combining(c))
    for a, b in (("‘", "'"), ("’", "'"), ("“", '"'), ("”", '"'),
                 ("–", "-"), ("—", "-"), ("…", "...")):
        s = s.replace(a, b)
    return "".join(c if 32 <= ord(c) < 127 else "?" for c in s).strip()


def word_of(form):
    return ascii_text(form.replace("_", " "))


def key_of(word):
    return word.lower()[:255]


def put_varint(out, v):
    while True:
        b = v & 0x7F
        v >>= 7
        out.append(b | (0x80 if v else 0))
        if not v:
            return


def put_str(out, s):
    b = s.encode("ascii")
    put_varint(out, len(b))
    out += b


def read_lmf(path):
    """entries: [(word, pos, [(sense id, synset id)], [forms])], synsets: {id: info},
    sense_word: {sense id: word}, sense_rels: {sense id: [(rel, target sense)]}, lexicon
    attributes."""
    entries, synsets, sense_word, sense_rels, lexicon = [], {}, {}, {}, {}
    for ev, el in ET.iterparse(path, events=("start", "end")):
        tag = el.tag.rsplit("}", 1)[-1]
        if ev == "start":
            if tag == "Lexicon" and not lexicon:
                lexicon = dict(el.attrib)
            continue
        if tag == "LexicalEntry":
            lem = el.find("Lemma")
            if lem is None:
                el.clear()
                continue
            word = word_of(lem.get("writtenForm", ""))
            pos = lem.get("partOfSpeech", "n")
            senses = []
            for s in el.findall("Sense"):
                senses.append((s.get("id"), s.get("synset")))
                sense_word[s.get("id")] = word
                for r in s.findall("SenseRelation"):
                    sense_rels.setdefault(s.get("id"), []).append((r.get("relType"), r.get("target")))
            forms = [word_of(f.get("writtenForm", "")) for f in el.findall("Form")]
            if word:
                entries.append((word, pos, senses, forms))
            el.clear()
        elif tag == "Synset":
            d = el.find("Definition")
            synsets[el.get("id")] = {
                "pos": el.get("partOfSpeech", "n"),
                "def": ascii_text(d.text if d is not None else ""),
                "ex": [ascii_text(e.text) for e in el.findall("Example") if e.text],
                "rels": [(r.get("relType"), r.get("target")) for r in el.findall("SynsetRelation")],
                "members": [],
            }
            el.clear()
    return entries, synsets, sense_word, sense_rels, lexicon


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("src", help="a WN-LMF .xml file")
    ap.add_argument("out", help="the dictionary file to write")
    ap.add_argument("--title", help="its name (default: the wordnet's label)")
    a = ap.parse_args()

    entries, synsets, sense_word, sense_rels, lex = read_lmf(a.src)
    if not entries or not synsets:
        sys.exit("mkdict: no words in %s (is it WN-LMF XML?)" % a.src)

    # each synset's words, in the order their senses appear
    for word, pos, senses, _ in entries:
        for sid, syn in senses:
            if syn in synsets and word not in synsets[syn]["members"]:
                synsets[syn]["members"].append(word)
    # sense relations (opposites) belong to the synset of their sense
    sense_syn = {sid: syn for _, _, senses, _ in entries for sid, syn in senses}
    for sid, rels in sense_rels.items():
        syn = sense_syn.get(sid)
        for rel, target in rels:
            if syn in synsets and rel == "antonym" and target in sense_word:
                synsets[syn].setdefault("opp", []).append(sense_word[target])

    order = sorted(synsets)
    syn_off, body = {}, bytearray()
    for sid in order:
        s = synsets[sid]
        syn_off[sid] = len(body)
        body += POS_CODE.get(s["pos"], b"n")
        put_varint(body, len(s["members"]))
        for w in s["members"]:
            put_str(body, w)
        put_str(body, s["def"])
        put_varint(body, len(s["ex"]))
        for e in s["ex"]:
            put_str(body, e)
        rels = []
        for rel, target in s["rels"]:
            k = RELS.get(rel)
            if k and target in synsets and synsets[target]["members"]:
                rels.append((k, synsets[target]["members"][0]))
        rels += [(5, w) for w in s.get("opp", [])]
        rels.sort(key=lambda r: r[0])
        kept, count = [], {}
        for k, w in rels:
            if count.get(k, 0) < REL_MAX and (k, w) not in kept:
                kept.append((k, w))
                count[k] = count.get(k, 0) + 1
        put_varint(body, len(kept))
        for k, w in kept:
            body.append(k)
            put_str(body, w)
    synset_bytes = body

    # entries by key: the words, then forms that aren't words themselves
    by_key = {}
    for word, pos, senses, forms in entries:
        e = by_key.setdefault(key_of(word), {"word": word, "senses": []})
        for _, syn in senses:
            if syn in syn_off:
                e["senses"].append((POS_ORDER.get(pos, 4), len(e["senses"]), syn))
    forms_of = {}
    for word, pos, senses, forms in entries:
        for f in forms:
            k = key_of(f)
            if f and k not in by_key:
                forms_of.setdefault(k, (f, []))
                if key_of(word) not in forms_of[k][1]:
                    forms_of[k][1].append(key_of(word))
    keys = sorted(set(by_key) | set(forms_of))
    ent_off, ents = {}, bytearray()
    for k in keys:  # the words first, so a form knows where its words are
        if k in by_key:
            e = by_key[k]
            ent_off[k] = len(ents)
            put_str(ents, e["word"])
            ents.append(0)
            syns = [s for _, _, s in sorted(e["senses"])]
            seen = []
            for s in syns:
                if s not in seen:
                    seen.append(s)
            put_varint(ents, len(seen))
            for s in seen:
                put_varint(ents, syn_off[s])
    for k in keys:
        if k not in by_key:
            f, bases = forms_of[k]
            ent_off[k] = len(ents)
            put_str(ents, f)
            ents.append(1)
            put_varint(ents, len(bases))
            for b in bases:
                put_varint(ents, ent_off[b])

    blocks, index = bytearray(), bytearray()
    nblocks = 0
    for i in range(0, len(keys), BLOCK):
        chunk = keys[i:i + BLOCK]
        start = len(blocks)
        for k in chunk:
            kb = k.encode("ascii")
            blocks.append(len(kb))
            blocks += kb
            put_varint(blocks, ent_off[k])
        first = chunk[0].encode("ascii")
        index += struct.pack("<IHB", start, len(blocks) - start, len(first)) + first
        nblocks += 1

    title = a.title or lex.get("label") or "Dictionary"
    lic = lex.get("license", "")
    for url, name in (("creativecommons.org/licenses/by/4.0", "CC BY 4.0"),
                      ("creativecommons.org/licenses/by/3.0", "CC BY 3.0"),
                      ("wordnet.princeton.edu/license", "WordNet License")):
        if url in lic:
            lic = name
    credit = "%s %s (%s)" % (lex.get("label", "WordNet"), lex.get("version", ""), lic)
    credit = ascii_text(credit.replace(" ()", ""))
    if "en-word.net" in lex.get("url", "") or lex.get("id") == "oewn":
        credit += ". Open English WordNet: en-word.net, based on Princeton WordNet 3.0."
    credit_b = credit.encode("ascii")

    head_len = 128
    off = head_len
    index_off = off
    blocks_off = index_off + len(index)
    ents_off = blocks_off + len(blocks)
    syn_off_all = ents_off + len(ents)
    credit_off = syn_off_all + len(synset_bytes)
    head = struct.pack("<6sHI", b"ALDIC\0", 1, 0)
    head += struct.pack("<I3I", len(keys), nblocks, index_off, len(index))
    head += struct.pack("<8I", blocks_off, len(blocks), ents_off, len(ents),
                        syn_off_all, len(synset_bytes), credit_off, len(credit_b))
    head += struct.pack("<I", len(synsets))
    head += ascii_text(title).encode("ascii")[:39].ljust(40, b"\0")
    head = head.ljust(head_len, b"\0")
    with open(a.out, "wb") as f:
        f.write(head + index + blocks + ents + synset_bytes + credit_b)
    total = head_len + len(index) + len(blocks) + len(ents) + len(synset_bytes) + len(credit_b)
    print("mkdict: %s: %d words (%d forms), %d synsets, %d KB" % (
        a.out, len(keys), len(forms_of), len(synsets), total // 1024))


if __name__ == "__main__":
    main()
