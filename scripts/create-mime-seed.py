"""Write synthetic RFC 822 messages for create-mime-seed.ps1.

usage: python create-mime-seed.py OUTPUT_DIR

Every message is built from fixed data, so a reader can be checked against the
messages themselves as well as against Notes.
"""
import os
import random
import sys
from email.message import EmailMessage
from email import policy

rng = random.Random(11)
POLICY = policy.SMTP
PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de"
    "0000000c49444154789c63f8cfc000000301010018dd8db00000000049454e44ae426082"
)
WORDS = "Prüfung Übergröße Straße Notiz Beispiel Ablage Größe € – Text Datei".split()


def text(size):
    lines = []
    while sum(map(len, lines)) < size:
        lines.append(" ".join(rng.choice(WORDS) for _ in range(9)) + "\n")
    return "".join(lines)


def message(subject):
    m = EmailMessage(policy=POLICY)
    m["From"] = "Erika Muster <erika@example.invalid>"
    m["To"] = "max@example.invalid"
    m["Subject"] = subject
    m["Date"] = "Tue, 22 Dec 2026 10:00:00 +0100"
    m["Message-ID"] = f"<{rng.getrandbits(64):x}@example.invalid>"
    m["MIME-Version"] = "1.0"
    return m


def build():
    m = message("plain utf-8")
    m.set_content(text(400), charset="utf-8", cte="quoted-printable")
    yield "plain-utf8-qp", m

    m = message("Betreff mit Umlauten: Prüfung Größe")
    m.set_content("Grüße aus dem alten Zeichensatz: äöüß\n", charset="iso-8859-1", cte="8bit")
    yield "plain-latin1-8bit", m

    m = message("windows-1252 base64")
    m.set_content("Preis 12 € – „Anführung“\n", charset="windows-1252", cte="base64")
    yield "plain-cp1252-base64", m

    m = message("html only")
    m.set_content(f"<html><body><p>{text(200)}</p></body></html>\n", subtype="html", cte="quoted-printable")
    yield "html-only", m

    m = message("alternative")
    m.set_content("Nur Text: äöü\n", cte="8bit")
    m.add_alternative("<p>Nur <b>HTML</b>: äöü</p>\n", subtype="html", cte="quoted-printable")
    yield "alternative", m

    m = message("mixed with files")
    m.set_content("Siehe Anhang.\n")
    m.add_attachment(b"%PDF-1.4 synthetic\n" + rng.randbytes(3000), maintype="application", subtype="pdf", filename="bericht.pdf")
    m.add_attachment(rng.randbytes(500), maintype="application", subtype="octet-stream", filename="Prüfung Übergröße €.bin")
    m.add_attachment(text(300), subtype="csv", filename="tabelle.csv", cte="quoted-printable")
    m.add_attachment(b"", maintype="application", subtype="octet-stream", filename="leer.bin")
    yield "mixed-files", m

    m = message("nested")
    m.set_content("Text\n")
    m.add_alternative('<p>Bild: <img src="cid:bild1@example.invalid"></p>\n', subtype="html")
    m.get_payload()[1].add_related(PNG, maintype="image", subtype="png", cid="<bild1@example.invalid>", filename="bild.png", disposition="inline")
    m.add_attachment(rng.randbytes(70_000), maintype="application", subtype="zip", filename="archiv.zip")
    yield "nested", m

    for size in (40_000, 65_000, 200_000, 3_000_000):
        m = message(f"large {size}")
        m.set_content("Großer Anhang\n")
        m.add_attachment(rng.randbytes(size), maintype="application", subtype="octet-stream", filename=f"gross{size}.bin")
        yield f"large-{size}", m

    m = message("long text")
    m.set_content(text(200_000), cte="quoted-printable")
    yield "long-text", m

    m = message("long html")
    m.set_content("<html><body>" + text(150_000) + "</body></html>\n", subtype="html", cte="base64")
    yield "long-html", m

    m = message("forwarded")
    m.set_content("Weitergeleitet\n")
    inner = message("inner message")
    inner.set_content("Innen: äöü\n", cte="quoted-printable")
    inner.add_attachment(rng.randbytes(900), maintype="application", subtype="octet-stream", filename="innen.bin")
    m.add_attachment(inner)
    yield "forwarded", m

    m = message("same names")
    m.set_content("Zwei gleiche Namen\n")
    m.add_attachment(b"eins", maintype="application", subtype="octet-stream", filename="gleich.bin")
    m.add_attachment(b"zwei", maintype="application", subtype="octet-stream", filename="gleich.bin")
    yield "same-names", m

    m = message("Lange Betreffzeile: " + " ".join(WORDS * 4))
    del m["To"]
    m["To"] = ", ".join(f"Empfänger {i} <e{i}@example.invalid>" for i in range(12))
    m["Cc"] = "a@example.invalid, b@example.invalid"
    m["Reply-To"] = "antwort@example.invalid"
    m["References"] = "<eins@example.invalid> <zwei@example.invalid>"
    m["X-Synthetic"] = "eigener Wert: äöü"
    m["X-Priority"] = "1"
    m.set_content("Kopfzeilen\n")
    yield "headers", m


def main():
    target = sys.argv[1]
    os.makedirs(target, exist_ok=True)
    for number, (name, m) in enumerate(build()):
        with open(os.path.join(target, f"{number:02d}-{name}.eml"), "xb") as f:
            f.write(m.as_bytes())


main()
