#!/usr/bin/env python3
"""Opens a Passwords vault (PDA/appdata/passwords/vault.bin on the card) on a computer
and prints its entries, as text or CSV: a way to read or move your passwords without the
device. The format is described at the top of apps/passwords.pda/main.lua.

  python3 tools/vault.py /path/to/vault.bin            (asks for the password)
  python3 tools/vault.py vault.bin --csv > out.csv     (careful: CSV is not encrypted)

Needs the cryptography package (pip install cryptography).
"""
import argparse
import csv
import getpass
import hashlib
import sys

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

MAGIC = b"ALMANAC-VAULT 1 pbkdf2-sha256 "
FIELDS = ["title", "user", "password", "url", "notes", "changed"]


def unesc(s):
    out, i = [], 0
    while i < len(s):
        if s[i] == "\\" and i + 1 < len(s):
            out.append({"\\": "\\", "t": "\t", "n": "\n"}.get(s[i + 1], s[i + 1]))
            i += 2
        else:
            out.append(s[i])
            i += 1
    return "".join(out)


def open_vault(data, password):
    nl = data.index(b"\n") + 1
    header = data[:nl]
    if not header.startswith(MAGIC):
        raise ValueError("not a Passwords vault (or a newer version)")
    iterations, salt = header[len(MAGIC):-1].split(b" ")
    key = hashlib.pbkdf2_hmac("sha256", password.encode(), bytes.fromhex(salt.decode()),
                              int(iterations), 32)
    box = data[nl:]
    body = AESGCM(key).decrypt(box[:12], box[12:], header)
    entries = []
    for line in body.decode().split("\n"):
        if line:
            parts = [unesc(p) for p in line.split("\t")]
            entries.append(dict(zip(FIELDS, parts + [""] * (len(FIELDS) - len(parts)))))
    return entries


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("vault")
    ap.add_argument("--csv", action="store_true", help="CSV instead of text")
    ap.add_argument("--password", help="(for tests; asked for otherwise)")
    a = ap.parse_args()
    data = open(a.vault, "rb").read()
    password = a.password if a.password is not None else getpass.getpass("Vault password: ")
    try:
        entries = open_vault(data, password)
    except InvalidTag:
        sys.exit("vault: wrong password, or the file was changed")
    if a.csv:
        w = csv.DictWriter(sys.stdout, fieldnames=FIELDS)
        w.writeheader()
        w.writerows(entries)
    else:
        for e in entries:
            print("%s\n  user: %s\n  password: %s\n  web site: %s" % (
                e["title"], e["user"], e["password"], e["url"]))
            if e["notes"]:
                print("  notes: " + e["notes"].replace("\n", "\n         "))


if __name__ == "__main__":
    main()
