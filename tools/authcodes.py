#!/usr/bin/env python3
"""Opens Authenticator's file (PDA/appdata/authenticator/codes.bin on the card) on a computer
and prints its accounts as otpauth:// links, one a line, for another authenticator to import,
or with --codes the code each makes now. The format is at the top of
apps/authenticator.pda/src/lib.rs.

  python3 tools/authcodes.py /path/to/codes.bin             (asks for the password)
  python3 tools/authcodes.py codes.bin --codes

The links are the secrets themselves: don't leave them in a file. Needs the cryptography
package (pip install cryptography).
"""
import argparse, base64, getpass, hashlib, hmac, struct, sys, time, urllib.parse

from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

MAGIC = "ALMANAC-AUTH 1 pbkdf2-sha256"


def open_file(path, password):
    data = open(path, "rb").read()
    nl = data.index(b"\n")
    head = data[:nl].decode()
    magic, iters, salt = head.rsplit(" ", 2)
    if magic != MAGIC:
        sys.exit("not an Authenticator file (or a newer one)")
    key = hashlib.pbkdf2_hmac("sha256", password.encode(), bytes.fromhex(salt), int(iters), 32)
    box = data[nl + 1:]
    try:
        body = AESGCM(key).decrypt(box[:12], box[12:], data[:nl + 1])
    except InvalidTag:
        sys.exit("wrong password, or the file was changed")
    return [l for l in body.decode().splitlines() if l.strip()]


def code(link, now):
    u = urllib.parse.urlparse(link)
    q = {k: v[0] for k, v in urllib.parse.parse_qs(u.query).items()}
    s = q["secret"].upper()
    key = base64.b32decode(s + "=" * (-len(s) % 8))
    algo = {"SHA1": hashlib.sha1, "SHA256": hashlib.sha256, "SHA512": hashlib.sha512}[q.get("algorithm", "SHA1").upper()]
    digits = int(q.get("digits", 6))
    n = int(q.get("counter", 0)) if u.netloc == "hotp" else int(now) // int(q.get("period", 30))
    h = hmac.new(key, struct.pack(">Q", n), algo).digest()
    o = h[-1] & 15
    v = struct.unpack(">I", h[o:o + 4])[0] & 0x7FFFFFFF
    return str(v % 10 ** min(digits, 9)).zfill(digits)


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("file")
    ap.add_argument("--password", help="(asked for if left out)")
    ap.add_argument("--codes", action="store_true", help="print each account's code now")
    a = ap.parse_args()
    pw = a.password if a.password is not None else getpass.getpass("Password: ")
    for link in open_file(a.file, pw):
        if a.codes:
            label = urllib.parse.unquote(urllib.parse.urlparse(link).path.lstrip("/"))
            print(f"{code(link, time.time())}  {label}")
        else:
            print(link)


if __name__ == "__main__":
    main()
