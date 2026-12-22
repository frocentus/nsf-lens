# NSF-Lens

Ein **in Rust geschriebener, read-only Prototyp zum Lesen von HCL/IBM-Notes-NSF-
Datenbanken** – entwickelt und empirisch geprüft gegen die lokale
HCL-Notes-14.5-Installation. Der Schwerpunkt dieses Schnitts liegt auf einem
nachvollziehbaren Plan, kleinen Prototypen und der Prüfung von Annahmen, nicht auf
einem fertigen Produkt oder einem NSF-Writer.

- Plan und fortgeschriebene Annahmen: [PLAN.md](PLAN.md)
- Messprotokoll mit allen Zahlen und offenen Abweichungen: [docs/validation.md](docs/validation.md)
- Formatdetails: [docs/format-notes.md](docs/format-notes.md)
- Schreibpfad (experimentell, nur auf Kopien): [docs/writer-roadmap.md](docs/writer-roadmap.md)

## Was der Prototyp kann

`nsf-core` liest unverschlüsselte NSF-/NTF-Dateien aus den lokalen ODS-Generationen
20, 43, 52 und 55:

- Datei-Header, DBINFO, Information2, Superblock-Kopien, CX-Dekomprimierung,
- Bucket Descriptor Block (inkl. UNK-Feldnamen/-typen), RRV-Buckets (modern und
  ODS-20-Kette), Summary-Bucket-Deskriptor-Karte, Buckets/Slots,
- identitätsgeprüfte Note-Enumeration (`RRV-Kennung == Note-Header-Kennung`),
- typisierte Felder (Text, Textliste, Zahl, Datum/Zeitraum, Formel, …),
- HTML-/Non-Summary-Felder, adaptive Item-Zuordnung bei unzuverlässigen Flags,
- Rich-Text je Feld: Text, eingebettete Bilder, Dateiverweise,
- komprimierte Werte (Design- und Dokumentkomprimierung),
- klare Meldungen für nicht lesbare/vermutlich verschlüsselte Container.

`nsf-lens` ist die CLI dazu:

```text
nsf-lens inspect <datei.nsf> [--json]
nsf-lens check <datei1.nsf> <datei2.nsf> ... [--json]
nsf-lens notes <datei.nsf> [--documents-only] [--limit N] [--json]
nsf-lens show <datei.nsf> <rrv-id dezimal|0xhex> [--json] [--full-body]
nsf-lens fields <datei.nsf>
nsf-lens export <datei.nsf> [--output datei.json] [--all-notes]
nsf-lens attachments <datei.nsf> [--extract DIR] [--note ID] [--documents-only] [--json]
nsf-lens mime <datei.nsf> [--extract DIR] [--note ID] [--documents-only] [--json]
nsf-lens images <datei.nsf> [--extract DIR] [--note ID] [--documents-only] [--json]
```

## Schnellstart

Voraussetzung ist die installierte Rust-Toolchain. Auf diesem Rechner fehlt ein
MSVC-Linker; deshalb wurde die bereits installierte GNU-Toolchain verwendet:

```powershell
cargo +stable-x86_64-pc-windows-gnu test
cargo +stable-x86_64-pc-windows-gnu build --release

# Container, Abdeckung und Diagnosen einer Kopie
.\target\release\nsf-lens.exe inspect corpus\fixtures\help145_client.nsf

# Alle Fixtures vergleichen (eine Zeile je Datei)
.\target\release\nsf-lens.exe check (Get-ChildItem corpus\fixtures -File).FullName

# Dokumente auflisten und eines ansehen (nur Textausgabe)
.\target\release\nsf-lens.exe notes corpus\fixtures\help145_client.nsf --documents-only --limit 10
.\target\release\nsf-lens.exe show corpus\fixtures\help145_client.nsf 0x8FA
.\target\release\nsf-lens.exe attachments corpus\fixtures\mail145.ntf --extract out\anhaenge
.\target\release\nsf-lens.exe mime mail.nsf --extract out\mime
.\target\release\nsf-lens.exe images corpus\fixtures\mail145.ntf --extract out\bilder
```

`show --json` liefert strukturierte Feldinformationen; `--max-chars 0` hebt die
Kürzung auf, `--full-body` gibt den gesamten erkannten Body aus. Standardmäßig wird
die Ausgabe gekürzt, damit lange Felder die Konsole nicht überfluten.
`export` schreibt das versionierte JSON für den Feldvergleich und den W0-Import.
`attachments` listet die Dateianhänge mit Größe und SHA-256; mit `--extract DIR`
werden sie nach `DIR\<NoteID>\<Name>` geschrieben. `DIR` muss neu oder leer sein,
vorhandene Dateien werden nie überschrieben. `--note` und `--documents-only`
schränken die Auswahl ein. Ist ein Anhang nicht lesbar, endet der Befehl mit Fehler.
`mime` listet mit denselben Optionen alle Teile von MIME-Mails (Texte, HTML,
Dateien). Textteile werden im ursprünglichen Zeichensatz geschrieben; `show` und
`export` wandeln sie nach UTF-8 um.
`images` listet mit denselben Optionen die Bilder aus Rich-Text-Feldern, ohne
`--documents-only` auch die von Gestaltungselementen.
`show` und `export` (Schlüssel `rich_text`) geben jedes Rich-Text-Feld einzeln aus.
Tabellenzellen trennt ein Tabulator, Tabellenzeilen ein Zeilenumbruch.

**Wichtig:** Das sind lokale Testdaten. `corpus/`, `out/` und `references/` sind
gitignoriert; die Dokumentation enthält nur Zähler und technische IDs, keine
extrahierten Namen, Texte oder Anhänge.

## Kurzer Nachweis

Die 18 kopierten Ausgangsdateien umfassen 7.860 RRV-Einträge. Die korrigierte
Sherlock-Baseline (ohne Nibble-Decoding) zählte 7.184 identitätsgeprüfte Notes;
der aktuelle Parser zählt nach der unten beschriebenen Decodierung 7.235. Die
beiden damals
verschlüsselten Anwendungsdatenbanken `App-A.nsf` und `app-b.nsf` werden
im Ausgangszustand als `OPAQUE_OR_ENCRYPTED` ausgewiesen statt still als leer.

Nach dem Deaktivieren der Verschlüsselung durch den Benutzer zeigte sich, dass ein
Notes-seitiges `db.Compact()` nötig war, damit die Dokumentverweise auf der Platte
vollständig waren. Auf dem unveränderlichen Arbeits-Snapshot (`corpus/v2/pristine`)
liest der Parser
**41 bzw. 20 Live-Dokumente** – deckungsgleich mit Notes COM `AllDocuments`. Die
NoteID-Mengen stimmen vollständig überein. 105 bzw. 133 Notes werden
identitätsgeprüft. Nach der unten beschriebenen Nibble-Decodierung haben im
gesamten lesbaren Korpus **7.235 von 7.235 Notes (100 %)** einen vollständigen
Item-Walk (diese Angabe war zu optimistisch, siehe „Stand 2026-12-22“ unten).
Ein geprüfter Rich-Text-Body war nach Whitespace- und
®-Normalisierung zeichengleich mit `NotesItem.Text` aus Notes COM.

### Stand 2026-12-22

Der automatisierte Feldvergleich gegen Notes COM (`nsf-lens export` +
`scripts/notes-oracle.ps1 -AllItems` + `scripts/compare-oracle.ps1`) ergibt für
die beiden Anwendungsdatenbanken **901 von 901 Text-/Listen-/Zahlenwerten** und
12 von 12 verglichenen Zeitwerten exakt gleich, ohne ASCII-Toleranz; keine
fehlenden oder überzähligen Felder, 61 von 61 UNIDs.

Über den Fixture-Korpus wurden die Itemnamen von 8.622 Notes **aller Klassen**
mit COM verglichen: 8.271 identisch, 338 nur dadurch verschieden, dass COM interne
Objekt-Items ausblendet oder gleichnamige Items zusammenfasst, 13 vom Leser
selbst als unaufgelöst gemeldet (`alog4.ntf`), 0 unerklärt. Details:
[docs/validation.md](docs/validation.md), Abschnitt 16.

Dateianhänge werden gelesen, unkomprimiert sowie mit Huffman und LZ1: **208 von
208** haben denselben SHA-256 wie die von Notes extrahierte Datei (Abschnitt 17).

Rich-Text: Alle **10.023** verglichenen Items haben dieselben CD-Records wie in
Notes, und alle **2.761** von Notes als DXL exportierten Bilder sind bytegleich.
Texte unterscheiden sich höchstens in Leerzeichen, Tabulatoren und Umbrüchen
(Abschnitt 19).

Rohwerte aller Typen und Notes-Klassen: **152.258 Items** aus 9.042 Notes in 25
Datenbanken sind bytegleich mit Notes, keines weicht ab. Auch die in `alog4.ntf`
zuvor ungelesenen Werte sind dabei (Abschnitt 20).

### Ursache der früheren Roh-/API-Abweichung: Nibble-Schicht geklärt

Die zuvor offenen „gekippten Bits“ waren eine **Bucket-Nibble-Kodierung**: In
jedem 512-Byte-Block eines Summary-Buckets ist das Byte bei Offset `0x42` so
verändert, dass seine unteren vier Bits durch eine bucketweite Schlüsselnibble
ersetzt sind; die oberen vier Bits bleiben erhalten. Die ursprünglichen unteren
Nibbles stehen komprimiert und in umgekehrter Blockreihenfolge am Bucket-Ende
(`ceil(blocks/2)` Bytes). `descramble_bucket_nibbles` in
`crates/nsf-core/src/bucket.rs` stellt sie beim `Database::open` in einer
Kopie wieder her. Damit verschwanden alle 19 Wertabweichungen und alle drei
UNID-Abweichungen; zusätzlich stieg die Zahl verifizierter Notes von 7.184 auf
7.235 und die der Dokumente von 2.518 auf 2.539. Details und Messwerte stehen in
[docs/validation.md](docs/validation.md), Abschnitt 10.

## W0: Export/Reimport über die Notes-API

`scripts/notes-import.ps1` legt aus einer Quellkopie per `CreateCopy` ein leeres
Ziel-NSF an, schreibt Dokumente über Notes COM und commitet mit `db.Compact()`.
Unterstützt werden in v0 eindeutige Business-Felder der Typen Text, Textliste und
Zahl; Systemfelder, Rich-Text, Ranges, doppelte und namenlose Felder werden
gezählt und übersprungen. `scripts/verify-w0.ps1` liest das Ziel mit einem frischen
Notes-COM-Oracle und vergleicht jedes importierte Feld gegen den Export.

- **App-A:** 41 Dokumente, 512 Felder importiert, **512/512 per Notes COM
  verifiziert** (397 Text, 6 Textliste, 109 Zahl).
- **App-B:** 20 Dokumente, 300 Felder importiert, **300/300 verifiziert**
  (202 Text, 98 Zahl).

Damit ist der Notes-API-Reimport für diese Teilmenge validiert – ausdrücklich
nicht ein bytegenauer NSF-Writer. Die Quellwerte sind jetzt aus dem
nibble-decodierten Export.

## W1: Nibble-Encoder und In-Memory-Roundtrip

Der Encoder `scramble_bucket_nibbles` ist das Gegenstück zum Decoder. Die neue
experimentelle Crate `nsf-writer` besitzt eine private arbeitende
In-Memory-Schicht:

- **Bytegenauer Roundtrip:** `reencode_nibble_layer` encodiert alle Summary-
  Buckets aus der decodierten Kopie zurück. Für **22 Rohinputs** (16 lesbare
  Fixtures, beide Anwendungs-Snapshots, vier Minimalexperimente) ist das
  Ergebnis SHA-256-identisch mit der Originaldatei.
- **Freie Schlüsselnibble:** Mit erzwungenem Schlüssel `5` (minimal1) bzw. `7`
  (App-A, 2,1 MB) öffnet ein frischer Notes-Prozess die re-encodierte Kopie
  ohne Bucket-Fehler; Dokumente, UNIDs und Feldwerte sind unverändert.
- **In-Memory-Textedit:** `edit_text_field_same_length` ändert ein Textfeld in der
  decodierten Kopie und re-encodiert die Nibble-Tabelle. Notes liest
  `Xachbearbeiter` nach einer 1-Byte-Änderung und `Saxhbearbeiter` nach einer
  Änderung, die auch die Tabellennibble betrifft (2 geänderte Bytes) – jeweils
  nach frischem Prozess und erneutem Öffnen.

W1 ist damit als **Roundtrip- und gleichlange Textänderung** auf einer Kopie
validiert. Eine eigenständige Serialisierung aller Containerstrukturen aus
typisierten Einzelobjekten sowie W2 (neue NSF von Grund auf) sind noch nicht
implementiert.

### W2a: Seed-basierter Minimal-Prototyp

`scripts/create-minimal-seed.ps1` erzeugt über Notes COM eine kleine ODS-55-
Seed-Datei mit einem Dokument. `nsf-writer::seed_variant` (Beispiel
`seed_variant`) erzeugt daraus eine **neue Datei** mit synthetischen Werten:
`TextA=Test1`, `TextE=Synthetic`, `TextF=Testbearbeiter`, `NumberA=42` (10
geänderte Bytes). Frisches Notes-COM liest die Werte, auch nach erneutem Öffnen
in einem weiteren Prozess. Das ist ein **seed-basierter** Nachweis der
Schreibkette, kein Container aus dem Nichts; W2a darf nicht mit einem
from-zero-Writer verwechselt werden.

### W2b: Template im Crate eingebettet

Der Seed ist jetzt als stark komprimierte RLE-Hex-Datei
(`templates/minimal1.rle.hex`, ca. 20 KB) in `nsf-writer` eingebettet.
`generate_minimal <neue-datei.nsf>` braucht **keine Quelldatei und keinen
Notes-Aufruf zur Laufzeit** mehr: Es expandiert den Seed im Speicher, führt die
W1-Text-/Zahländerungen aus und schreibt eine neue ODS-55-Datei
(SHA-256-Präfix `ADA90393755465EE…`). Ein frischer Notes-Prozess
öffnet sie mit einem Dokument und den Werten `Test1`, `Synthetic`,
`Testbearbeiter`, `42`; unser Parser zählt 4 Einträge, 1 verifizierte Note.
Das ist ein self-contained **Template-basierter** Generator – weiterhin kein
from-zero-Serializer für Superblöcke, BDB, RRV und Bitmaps.

### W3: Werte ändern, Dokumente anlegen und löschen, Dateien anhängen

`nsf_writer::set_field` ersetzt Texte, Textlisten, Zahlen, Datumswerte und Rich-Text durch Werte
beliebiger Länge, auch mit Umlauten. Die Quelldatei bleibt unverändert, eine vorhandene Zieldatei
wird nicht überschrieben:

```powershell
cargo run --release -p nsf-writer --example set_field -- quelle.nsf neu.nsf 8F6 TextA text "Größer und länger"
```

Notes liest die Werte, Ansichten zeigen sie, `nfixup` findet keine Fehler. Das gilt für
ODS 55. Fehlt Platz, legt der Writer neue Buckets an, auch über die Kartengrenze von
567 Buckets und über 8-MB-Grenzen hinweg.

`nsf_writer::add_field` ergänzt ein Feld in einem vorhandenen Dokument:

```powershell
cargo run --release -p nsf-writer --example set_field -- --add quelle.nsf neu.nsf 8F6 "Größe" number 42
```

`nsf_writer::create_document` legt ein neues Dokument an:

```powershell
cargo run --release -p nsf-writer --example create_document -- quelle.nsf neu.nsf Form text Kunde Name text "Müller" Tags list "neu|wichtig"
```

Datumswerte stehen in ISO 8601: `date` für einen Wert, `dates` für Listen und Zeiträume.
Ein Zeitpunkt braucht den Abstand zu UTC, damit er eindeutig ist:

```powershell
cargo run --release -p nsf-writer --example create_document -- quelle.nsf neu.nsf Form text Termin Tag date 2024-07-15 Beginn date 2024-07-15T14:30:00+02:00 Urlaub dates "2024-08-01/2024-08-14|2024-12-24"
```

Rich-Text kommt aus einer Textdatei in UTF-8 (`richtextfile`) oder direkt aus der Zeile
(`richtext`). Fett, Kursiv und Schriftgröße gehen über die Bibliothek (`TextRun`):

```powershell
cargo run --release -p nsf-writer --example create_document -- quelle.nsf neu.nsf Form text Brief Body richtextfile brief.txt
```

`longtext` legt einen Text außerhalb des Note-Records ab, damit er nicht zu dessen Grenze
von 64 KB zählt. Ansichten zeigen solche Felder nicht.

`nsf_writer::create_response` legt eine Antwort auf ein Dokument an. Im Beispielprogramm
nennt `--response-to` dessen Note-ID:

```powershell
cargo run --release -p nsf-writer --example create_document -- --response-to 8F6 quelle.nsf neu.nsf Form text Antwort Body richtext "Einverstanden."
```

`nsf_writer::attach_file` hängt Dateien an ein Dokument an. Mit einem Rich-Text-Feld wie
`Body` steht dort ein Verweis auf die Datei, mit `-` erscheint sie unter dem Dokument:

```powershell
cargo run --release -p nsf-writer --example attach_file -- quelle.nsf neu.nsf 8F6 Body rechnung.pdf foto.jpg
```

`nsf_writer::delete_document` löscht Dokumente samt Anhängen und hinterlässt den Vermerk, mit
dem die Replikation sie auch in anderen Repliken löscht:

```powershell
cargo run --release -p nsf-writer --example delete_document -- quelle.nsf neu.nsf 8F6 8FA
```

Antworten auf ein gelöschtes Dokument bleiben, wie in Notes. Profildokumente und Gestaltung
werden nicht gelöscht.

Notes findet neue Dokumente in Ansichten und über ihre Universal-ID und kann sie
weiterbearbeiten.
Feldnamen, die es in der Datenbank noch nicht gibt, werden eingetragen; ein Tippfehler
erzeugt also ein neues Feld. Ein Feld darf höchstens 32 KB lang sein, ein Dokument knapp
64 KB; Rich-Text und `longtext` zählen dabei nicht mit, und Rich-Text darf etwa 7 MB
erreichen. Zahlen und Grenzen: Messprotokoll, Abschnitte 21 bis 29.

Geschrieben wird nur ODS 55. Ältere Datenbanken wandelt Notes in einer Kopie um:

```powershell
& "C:\HCL\Notes\ncompact.exe" -c "C:\Pfad\zur\kopie.nsf"
```

## Notes COM als Oracle

Notes ist auf diesem Rechner installiert und kann über COM befragt werden. Der in
unserer Umgebung funktionierende Aufruf in Windows PowerShell ist:

```powershell
$session = New-Object -Com 'Lotus.NotesSession'
$session.Initialize()
$db = $session.GetDatabase('', 'C:\Pfad\zur\Kopie.nsf')
$db.AllDocuments.Count
```

Die ProgID `Notes.NotesSession` (ohne `Lotus.`) lieferte hier dagegen ein
`System.__ComObject` ohne nutzbare Notes-Member. Das Skript
[scripts/notes-oracle.ps1](scripts/notes-oracle.ps1) exportiert Metadaten, NoteIDs,
UNIDs und ausgewählte Felder als Text/JSON. Notes schreibt beim Öffnen Metadaten:
**Oracle-Läufe nur auf extra angelegten Kopien ausführen.** Weitere
Sicherheitshinweise stehen im Messprotokoll.

## Aufbau

```text
crates/nsf-core/         Bibliothek (Bytes, Header, CX, BDB, RRV, Buckets, Notes, Items, CD)
crates/nsf-cli/          CLI `nsf-lens`
crates/nsf-writer/       Experimentell: Roundtrip, Werte ändern, Dokumente anlegen und löschen, Dateien anhängen
crates/nsf-core/examples/ Entwickler-Proben (Korpusstatistik, Hilfsdiagnosen)
scripts/                 Inventar, Fixture-Kopie, Notes-Oracle, Feldvergleich, W0-Import/Verify
docs/                    Messprotokoll, Formatnotizen, Writer-Roadmap
PLAN.md                  Plan und fortgeschriebener Annahmenstatus
```

Der Parser nimmt eine unveränderliche `&[u8]` entgegen und enthält keine
Schreiboperationen auf die NSF. Alle Dateigrenzen werden geprüft; fehlerhafte
Eingaben liefern `Error`, keine Panics. Die 117 Tests decken unter anderem
CX-Dekomprimierung, TIMEDATE, Item-Layout-Varianten, Header-Grenzen und die
Bucket-Nibble-Tabelle ab.
`cargo clippy --all-targets -- -D warnings` läuft auf der GNU-Toolchain sauber;
`rustfmt` wurde über die MSVC-Toolchain installiert und auf die Quellen angewandt.
Der Robustheits-Smoke-Test über 18 Dateien und 684 truncierte/header-mutierte
Varianten lief ohne Panic.

## Grenzen dieses Schnitts

- **Kein allgemeiner NSF-Writer.** W0 importiert über die Notes-API; W1 kann die
  decodierte In-Memory-Kopie bytegenau re-encodieren; W3 ändert Werte, legt
  Dokumente an, löscht sie und hängt Dateien an. W2b erzeugt eine neue Datei aus einem eingebetteten, von Notes
  stammenden Template. Eine Datenbank ganz ohne Vorlage kann er nicht aufbauen; W2
  im engeren Sinn bleibt offen.
- **Rohwerte vs. Notes-API:** Die frühere Nibble-Abweichung ist durch den
  kompilierten Decoder behoben; nach dem Öffnen werden die Summary-Werte vor dem
  Parsen in einer privaten Kopie restauriert.
- **Keine Entschlüsselung.** Verschlüsselte Container werden als solche gemeldet,
  nicht geöffnet.
- **Keine vollständige Notes-Semantik.** Formulare, Ansichten, ACL-Auswertung,
  Replikationslogik und Signaturprüfung sind nicht implementiert. Feldtypen werden
  überwiegend aus der UNK-Tabelle und Item-Flags abgeleitet; das ist für die
  gezeigten Felder validiert, aber keine vollständige Notes-Formula-Engine.
- **Text:** LMBCS wird nach UTF-8 decodiert (Abschnitt 16.2 im Messprotokoll).
  Formelwerte werden weiterhin nur als Kennung ausgegeben.
- **Non-Summary-Buckets** (ODS 43): Gelesen wird eine einseitige Bucket-Karte.
  Mehrseitige Karten (sehr große alte Dateien) kommen in den Testdaten nicht vor;
  `inspect` meldet sie, und die betroffenen Werte gelten als ungelesen.
- **Anhänge:** Verschlüsselte Dateien werden als solche gemeldet, nicht gelesen.
  Das ältere Objektformat (Signatur `0x0007`, vor ODS 43) wird nicht extrahiert.
- **Rich-Text:** Ausgegeben werden Text, Bilder und Dateiverweise. Schriftstile,
  Links, Abschnitte und alte Notes-Bitmaps werden nicht ausgewertet.
- **MIME:** Verschlüsselte Teile (`$SealData`) werden gemeldet, nicht gelesen.
  Gemeinsam genutzte Objekte (Flag 8) werden als nicht unterstützt gemeldet.
- **Kein Fuzzing abgeschlossen.** Truncation-/Einheitentests sind vorhanden; ein
  breiter Mutationslauf über den Korpus ist der nächste Härtungsschritt.

## Vorarbeiten und Lizenz

Die Arbeit baut auf öffentlich dokumentierten Strukturen und zwei Vorarbeiten auf:

- [Sherlock-Forensics/sherlock-nsf-parser](https://github.com/Sherlock-Forensics/sherlock-nsf-parser)
  (Apache-2.0, Commit `5e3ee051e072`): reiner Rust-Leser; diente als Baseline und
  als Quelle für erprobte Strukturkonstanten/Algorithmen. Teile der
  Container-/CX-/Item-Logik in `nsf-core` sind davon abgeleitet.
- [libyal/libnsfdb](https://github.com/libyal/libnsfdb) (LGPL-3.0-or-later,
  Commit `3072176db8aa`): Formatdokumentation und C-Referenz; keine LGPL-Quellen
  wurden übernommen.

Die Abgabe steht unter Apache-2.0; siehe [LICENSE-APACHE](LICENSE-APACHE) und
[NOTICE.md](NOTICE.md). „Lotus Notes“, „Domino“ und „HCL“ sind Marken ihrer
jeweiligen Inhaber; dieses Projekt ist nicht mit HCL verbunden.
