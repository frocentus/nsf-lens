# NSF-Lens – Plan, Annahmen und Nachweise

Stand: 2026-12-22. Dieser Plan wird nach jedem Prototyp anhand der Messergebnisse
fortgeschrieben. Er ist kein Versprechen, dass ein Format vollständig beherrscht wird:
Jede Aussage bekommt eine Probe, eine Quelle und – wo möglich – einen unabhängigen
Vergleich.

## 1. Ziel und Grenze des ersten Schnitts

Ziel ist eine in Rust geschriebene, sicher benutzbare **Lesebibliothek und CLI für
HCL/IBM-Notes-NSF-Dateien**, die zuerst an den lokalen Notes-Daten geprüft wird.
Schreiben ist ausdrücklich ein späterer Schnitt. Dieser Schnitt legt dafür nur die
notwendigen Datenstrukturen und Sicherheitsinvarianten an; er schreibt **keine**
Originaldatenbank und noch keine NSF-Datei.

Leitplanken:

- `%NOTES_DATA_DIR%` wird ausschließlich gelesen. Geparst und getestet wird auf
  kontrollierten Kopien im Workspace; Hashes werden vorher/nachher verglichen.
- Kein „best effort“-Raten bei Identität oder Typen: Ein Treffer wird nur akzeptiert,
  wenn NoteID bzw. RRV-Kennung und Struktur zusammenpassen. Was nicht belegt werden kann,
  wird als `Unsupported`/`Unresolved` mit Offset gemeldet, nicht als Inhalt ausgegeben.
- Alle Dateizugriffe sind gegen Überläufe und übergroße Längen gesichert. Fehlerhafte
  Eingaben dürfen keinen Panic und keine riesigen Allokationen auslösen.
- Keine neuen Abhängigkeiten ohne konkreten Zweck. Der Kern bleibt rein Rust und
  unabhängig von einer installierten Notes-Installation.
- Lokale Inhalte (Namen, Mails, Anhänge) sind Testdaten, keine öffentlichen Fixtures.
  Ins Repository kommen nur Code, Dokumentation und synthetische/öffentliche Fixtures.

## 2. Ausgangslage

Bekannt sind zwei komplementäre Vorarbeiten:

| Quelle | Stärke | Für uns kritisch zu prüfen |
|---|---|---|
| [Sherlock NSF Parser](https://github.com/Sherlock-Forensics/sherlock-nsf-parser) | reiner Rust-Leser, Identity-gating, Items, CD-Stream, Anhänge | Version/Stand, Abdeckung der lokalen ODS-Generation, noch offene Encryption-Erkennung, nur lesend |
| [libyal/libnsfdb](https://github.com/libyal/libnsfdb) | Formatdokumentation und C-Referenz für Header, Superblock, BDB, RRV, Buckets, Items, Kompression | dokumentiert teils ältere ODS-Stände; experimenteller Status |

Beide werden als Referenz bzw. Vergleichsoracle verwendet, nicht ungeprüft als Wahrheit.
Die lokale HCL-Notes-Installation kann – falls COM/Notes das zulässt – als unabhängiges
Oracle für Datenbankmetadaten, Dokumentzahlen und ausgewählte Felder dienen. Ein
Notes-Oracle ist wertvoller als ein weiterer Parser, weil es die proprietäre
Implementierung selbst befragt.

## 3. Hypothesen und ihre Prüfungen

Jede Hypothese bekommt einen Status: `offen`, `bestätigt`, `eingeschränkt`, `widerlegt`.
Messwerte und verwendete Dateien werden in `docs/validation.md` protokolliert.

| ID | Hypothese | Kleine Probe / Abbruchkriterium |
|---|---|---|
| H1 | Die lokalen NSF-Dateien haben unterschiedliche, aber mit den Dokumenten beschreibbare ODS-Versionen und Containerlayouts. | Header mehrerer `.nsf`/`.ntf` lesen, Version, Dateilänge, RRV-/BDB-Positionen tabellieren. |
| H2 | Der Weg `DBINFO → RRV → Bucket/Slot → Note` findet die Dokumente; die NoteID am Ziel bestätigt den Treffer. | Daten- und Nichtdaten-RRV auszählen, Auflösungsquote messen, Stichproben mit Notes vergleichen. Abbruch, wenn Identität nicht überprüfbar ist. |
| H3 | Feldnamen und -typen kommen aus der Unique-Name-Key-Tabelle des BDB, nicht aus geratenen IDs. | Bekannte Felder (z. B. Form, Subject) an mehreren DBs auflösen; gegen Notes-Feldliste prüfen. |
| H4 | Zusammenfassungs-Items sind typisiert und überwiegend direkt lesbar; lange Inhalte liegen im Non-Summary-Stream und sind ggf. komprimiert. | Item-Walk mit Längen-/Endgrenzen implementieren; Text-, Zahlen-, Datums- und Listenwerte gegen Oracle prüfen. |
| H5 | Rich-Text und Anhänge sind über CD-Records und Objekt-Items erreichbar; nicht jede Kompression/Variante ist sofort abgedeckt. | Einen bekannten Text und einen Anhang aus einer Testkopie rekonstruieren; SHA-1/Bytevergleich; nicht unterstützte Fälle sauber melden. |
| H6 | Die installierte Notes-Version stellt ein unabhängiges Oracle bereit (COM oder CLI), ohne die Produktionsdaten zu verändern. | Nur Kopien öffnen; Metadaten und Dokumentzahl auslesen. Falls nicht verfügbar: als Einschränkung dokumentieren und andere Quellen nutzen. |
| H7 | Für einen späteren Schreiber reichen Lesen + Dokumentation nicht; Allokation, freie Listen/Transaktionen, Bucket-Neuaufbau und Notes-Kompatibilität müssen separat nachgewiesen werden. | Einen Schreib-Spike nur auf einer Wegwerfdatei planen; erste Voraussetzungen (Header-Flags, freie Blöcke, Journal) aus den Daten ableiten. Kein Schreiben in diesem Schnitt. |

## 4. Architektur (Vorschlag, wird an Messungen angepasst)

```
nsf-lens/
  crates/
    nsf-core/   Bibliothek: bounded reader, Strukturen, Decoder, Provenienz
    nsf-cli/    CLI: inspect, notes, show, check, extract (nur lesend)
  docs/         Plan, Messprotokoll, Formatnotizen, Schreib-Roadmap
  scripts/      reproduzierbare Korpus-/Oracle-Läufe (PowerShell)
  tests/        synthetische Fixtures; lokale Korpusläufe nur explizit/ignoriert
  references/   geklonte Vorarbeiten (nicht Teil des Ergebnisses; .gitignore)
```

Schichten im Kern:

1. **Bytes/Slices**: checked little-endian reads, explizite Grenzen, keine Panics.
2. **Container**: File-Header, DB-Header, DBINFO-Erweiterungen, Superblock-Auswahl,
   BDB/BDT, RRV, Bucket-Index/Slot-Tabelle.
3. **Records**: Note-Header, Item-Walk (Summary), Non-Summary/CD-Stream, Werte/Typen.
4. **Anwendung**: stabile Ansicht (`Inspect`, `Notes`, `Show`, `Check`) mit
   Herkunftsangaben (Datei-Offset, NoteID/UNID, NameID) und expliziten Warnungen.

Die ersten Prototypen sind absichtlich klein und einzeln ausführbar. Sie werden erst
zusammengeführt, wenn ihre Annahmen belegt sind:

- **P0 Inventar**: Hashes, Größen, Magic/ODS, Testkopie.
- **P1 Referenz**: Sherlock auf Kopien; Ausgabe/Fehler und Abdeckung als Baseline.
- **P2 Rohstrukturen**: eigener Rust-Prototyp liest Header, Info2, Superblock, BDB/UNK
  und RRV; Vergleich der Zahlen mit Sherlock/Doku.
- **P3 Auflösung**: Bucket/Slot → Note; Identitätsprüfung; Item-Namen und -Werte.
- **P4 Inhalt**: Non-Summary/CD, Rich-Text, Anhang, Kompression; nur so weit wie
  verifizierbar. Nicht abgedeckte Varianten werden mit Grund ausgewiesen.

## 5. Test- und Nachweisstrategie

- **Unit/Property-artig**: handgebaute Bytes für Grenzen, Überläufe, abgeschnittene
  Strukturen; Parser darf nur `Result` liefern.
- **Differentielle Tests**: eigene Ergebnisse gegen Sherlock (Rust) und – wo möglich –
  libnsfdb/Notes-COM; Abweichungen werden erklärt, nicht weggeglättet.
- **Korpusläufe**: alle lesbaren `.nsf` im Testset; je Datei ODS, Containergrößen,
  RRV-/Bucket-Zahlen, Note-Klassen, Auflösungsquote, Fehler. Keine personenbezogenen
  Inhalte in Berichte übernehmen (nur Zähler und Feldnamen).
- **Roundtrip ist für Lesen nicht anwendbar**: Ersatzweise müssen Werte gegen das
  Notes-Oracle und Rohbytes/Checksummen geprüft werden. Ein späterer Writer braucht
  echte Notes-Öffnungstests und ist deshalb ein eigener Meilenstein.
- **Sicherheit**: `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check`;
  zusätzlich Truncation-/Mutationstests über die lokalen Kopien (nur lesend).

## 6. Arbeitsreihenfolge und Entscheidungspunkte

1. **Plan + Inventar** (dieser Schritt): Datenpfade, Hashes, Kopie, keine Änderungen
   im Notes-Datenverzeichnis. Ergebnis: Korpusübersicht.
2. **Vorarbeiten prüfen**: beide Repos auf Stand/Umfang lesen; Sherlock-Baseline
   bauen und auf Kopien laufen lassen. Entscheidung: eigene Implementierung gegen
   die dokumentierten Strukturen (nicht bloßes Wrapper-Crate), weil Schreiben und
   Fehlerkontrolle eigenen Code brauchen.
3. **P2/P3**: low-level Rust-Kern + CLI-Skelett; Zahlen gegen Baseline/Doku.
   Entscheidungspunkt: falls eine ODS-Variante nicht verstanden wird, wird sie
   ausgewiesen und nicht in die Tiefe geraten.
4. **P4**: Items, Werte, Text/Anhänge; Notes-Oracle oder Sherlock als Gegenprobe.
   Entscheidungspunkt: fertig für diesen Schnitt, wenn Metadaten, Feldnamen/Typen,
   typische Skalarwerte und mindestens ein Non-Summary-Inhalt belegt sind; der Rest
   steht als klar benannte Lücke im Bericht.
5. **Härtung/Doku**: Tests, Beispielaufrufe, Messbericht, Schreib-Roadmap.

## 7. Schreibpfad – bewusst noch nicht implementiert

Ein NSF-Schreiber ist nicht „Parser rückwärts“. Er braucht mindestens:

- Kenntnis der Ziel-ODS und der von Notes erwarteten Header-/Superblock-Redundanz,
- Bucket- und Blockallokation, Freispeicher, RRV-/UNK-Aktualisierung und gültige
  Längen/Prüfsummen,
- Verhalten bei geöffneten Datenbanken/Journal/Transaktionen und Replikationsmetadaten,
- Validierung durch echtes Notes/Domino (nicht nur durch den eigenen Parser).

Roadmap: zuerst **Export/Reimport über die Notes-API** (risikoarm, kein NSF-Schreiben),
dann **neue, minimale NSF in einer Wegwerfkopie** mit Header + Design + wenigen Notes,
erst danach In-place-Änderungen bestehender Datenbanken. Jeder Schritt nur auf Kopien,
mit Hash-/Backup-Nachweis und Notes-Öffnungstest.

## 8. Ergebnistypen dieses Sprints

- dieses Plan-Dokument mit fortgeschriebenen Status,
- Rust-Workspace mit `nsf-core` und `nsf-cli`,
- `docs/validation.md`: Messwerte, Oracle-Vergleiche, bewiesene und widerlegte Annahmen,
- `docs/writer-roadmap.md`: konkrete nächste Schritte für den Schreibpfad,
- Tests und ein reproduzierbarer Beispielaufruf auf einer Testkopie.

## 9. Fortschreibung nach den Prototypen (2026-12-21)

| Annahme | Ergebnis | Beleg |
|---|---|---|
| H1 unterschiedliche ODS/Header-Größen | **bestätigt** | 50 Dateien: ODS 20/43/52/55, DB-Header 768/1024/2048 Byte; Info2 liegt bei den geprüften modernen Dateien weiter bei Offset 520. |
| H2 RRV → Bucket/Slot → Note mit Identitätsprüfung | **bestätigt** | 17 lesbare Ausgangs-Fixtures: nach Nibble-Decodierung 7.235 verifizierte Notes aus 7.860 RRV-Einträgen (Sherlock-Baseline ohne Decoding: 7.184). Nach Entschlüsselung zusätzlich 41 + 20 Live-Dokumente, NoteID-Mengen deckungsgleich mit Notes COM. |
| H3 Feldnamen aus BDB/UNK | **bestätigt** | 108 bzw. 85 Feldnamen in den entschlüsselten Anwendungs-DBs; typische Formulare und Werte stimmen mit COM überein. |
| H4 Items typisiert und direkt lesbar | **bestätigt nach Korrektur** | 7.235 von 7.235 Notes (100 %) mit vollständigem Item-Walk. `ITEM_SUMMARY` allein reicht nicht: Inline-/Non-Summary-Layout muss über Offset/Größen abgeglichen werden; Itemanzahl im Header kann veraltet sein. |
| H5 Rich-Text/Anhänge über CD-Stream | **bestätigt** | 10.023 Rich-Text-Items haben dieselben CD-Records wie in Notes, Texte weichen nur in Leerraum ab; 2.761/2.761 Bilder sind bytegleich. `$FILE`-Anhänge (unkomprimiert, Huffman, LZ1) sind **bestätigt**: 208/208 per SHA-256 gegen Notes. |
| H6 Notes COM als Oracle | **bestätigt mit Korrektur** | Nicht `Notes.NotesSession`, sondern `New-Object -Com 'Lotus.NotesSession'` + `.Initialize()` funktioniert in Windows PowerShell. |
| H7 Schreiben separat | **bestätigt** | Kein NSF-Writer implementiert. Nach Entschlüsselung war ein Notes-seitiges `db.Compact()` nötig, bevor die Dokument-RRV vollständig auf Platte war. Siehe Writer-Roadmap. |

Die ausführlichen Messwerte stehen in [`docs/validation.md`](docs/validation.md), die
Schreibvoraussetzungen in [`docs/writer-roadmap.md`](docs/writer-roadmap.md).

## 10. Fortsetzung: Feld-Oracle und W0 (gleicher Tag)

- **Paket 1.1 umgesetzt und geklärt:** `nsf-lens export` schreibt versioniertes
  JSON; `scripts/notes-oracle.ps1 -AllItems` exportiert alle Notes-Items;
  `scripts/compare-oracle.ps1` vergleicht Dokumente, UNIDs, Feldnamen, Texte,
  Textlisten und Zahlen automatisch. Nach der Nibble-Decodierung (Abschnitt 11)
  stimmen 812 von 818 vergleichbaren Business-Werten überein, 0 Werte weichen ab;
  6 Werte sind vorhanden, aber ihr BDB-Name fehlt (`deaktiviert`).
- **Paket 1.2 umgesetzt:** Alle 7.235 verifizierten Notes der 17 lesbaren
  Ausgangs-Fixtures haben jetzt einen vollständigen Item-Walk – vorher 7.178
  (dann 7.184 nach der Itemanzahl-Recovery).
  Ursache der letzten Lücken: zu große Header-Itemanzahl plus dahinter liegende
  Wertbytes sowie ein Slot, der kleiner als die deklarierte Note war.
- **W0 umgesetzt:** `scripts/notes-import.ps1` erzeugt über `CreateCopy` ein leeres
  Ziel-NSF und schreibt Dokumente per Notes COM; `db.Compact()` ist Teil des
  Commits. `scripts/verify-w0.ps1` prüft den Zielstand unabhängig über ein frisches
  Notes-COM-Oracle. App-A: 41 Dokumente, 512 Felder, 512/512 korrekt.
  App-B: 20 Dokumente, 300 Felder, 300/300 korrekt. Nicht unterstützte,
  doppelte, namenlose und Systemfelder werden gezählt und nicht still verändert.

## 11. Nächster Schritt umgesetzt: Nibble-Schicht geklärt

Ein kontrolliertes Notes-COM-Experiment (`GetDbDirectory().CreateDatabase(...)`,
frische DB, ein Dokument mit Text-/Zahlenfeldern) reproduzierte die Abweichung:
Das Wort `Beispieltext` stand roh als `Safhbearbeiter` in der Datei, Notes COM
las aber `Beispieltext`. Die Abweichung tritt an **jedem 512-Byte-Block bei
Offset `0x42`** auf. Dort ist die untere Nibble durch eine bucketweite Schlüssel-
nibble ersetzt; die Originalnibbles stehen gepackt und in umgekehrter
Blockreihenfolge in einem Table am Bucket-Ende. Die Tabelle wird durch den
`footer_size`-Bereich gedeckt; die Slot-Tabelle bleibt davor unverändert.

`crates/nsf-core/src/bucket.rs::descramble_bucket_nibbles` stellt die Nibbles
in der privaten `Vec<u8>`-Kopie von `Database` wieder her. Validiert wurde:

- Einzelexperimente mit einem 12.000-Byte-Muster: 20 Abweichungen an genau
  `offset % 512 == 0x42`; die Tabelle enthielt alle 23 Originalnibbles inklusive
  der Fälle, in denen Schlüssel und Original zufällig gleich waren.
- Gezielte Ein-Byte-Änderungen an anderen Positionen änderten die rohe
  Schlüsselnibble nicht; eine Änderung am Originalbyte wurde von Notes korrekt
  gelesen und die Tabelle wurde beim Neu-Schreiben konsistent aktualisiert.
- Eine manuelle Änderung der Schlüsselnibble führt bei Notes zu
  „Bucket is corrupt“; die Schicht ist also eine echte Prüfsumme, keine
  willkürliche Anzeigetransformation.
- Nach der Decodierung: 812/818 Business-Werte verglichen, 0 Wertabweichungen,
  6 nur fehlende BDB-Namen; UNIDs 61/61 exakt. Der Korpus steigt von 7.184 auf
  **7.235 verifizierte Notes** und 2.518 auf **2.539 Dokumente**; alle 7.235 haben
  vollständigen Item-Walk, 0 `items_stop`/`unexplained`.
- 18 Unit-Tests (zwei neue synthetische Bucket-Tests), Clippy `-D warnings` sauber.

Der Decoder wirkt in den geprüften Dateien mit passender Bucket-Tabelle
(ODS 52/55; die ODS-20/43-Fixtures blieben zahlenmäßig unverändert). Als
offen bleiben nur die 6 fehlenden UNK-Namen (`deaktiviert` in NameID 107) und die
allgemeine ASCII-Darstellung mehrbytiger Nicht-ASCII-Zeichen.

## 12. W1: Nibble-Encoder und In-Memory-Roundtrip

- `scramble_bucket_nibbles` ist das Gegenstück zu `descramble_bucket_nibbles`.
  Neue Unit-Tests prüfen alle Blöcke, Tabellenpackung, und dass der zweite
  Encode-Lauf wieder dieselben Rohbytes liefert (21 Tests insgesamt).
- Die experimentelle Crate `crates/nsf-writer` (Workspace-Member, nicht Teil der
  stabilen `nsf-lens`-CLI) enthält `reencode_nibble_layer`. Für 22 Rohinputs
  ergibt decode → reencode **byte-identische** Dateien (SHA-256 gleich). Mit
  erzwungenen Schlüsseln (5 im Minimalfall, 7 in App-A) öffnet ein frischer
  Notes-Prozess die Kopie ohne Bucket-Fehler; die Oracle-Werte bleiben gleich.
- `edit_text_field_same_length` ändert ein Textfeld in der decodierten Kopie und
  baut die Nibble-Tabelle neu. Notes liest die geänderten Werte
  `Xachbearbeiter` (1 geändertes Byte) und `Saxhbearbeiter` (2 Bytes, inklusive
  Tabellennibble) nach frischem Prozess und erneutem Öffnen unverändert.
- **Grenze:** W1 deckt den bytegenauen In-Memory-Roundtrip und gleichlange
  Textänderungen ab. Die eigenständige Serialisierung von Information2,
  Superblöcken, BDB, RRV-Buckets und neu anzulegenden Summary-Buckets sowie W2
  (neue NSF von Grund auf) bleiben offen. W1 ist kein bytegenauer NSF-Writer aus
  typisierten Objekten.
- **W2a-Vorstufe:** Aus dem Notes-COM-erzeugten Minimal-Seed
  (`scripts/create-minimal-seed.ps1`) erzeugt `seed_variant` eine neue Datei mit
  synthetischen Text-/Zahlenwerten (10 geänderte Bytes). Ein frischer
  Notes-Prozess liest `TextA=Test1`, `TextE=Synthetic`,
  `TextF=Testbearbeiter`, `NumberA=42`, auch nach zweitem Öffnen. Das validiert
  die Schreibkette auf einer Kopie, ersetzt aber keinen from-zero-Container.
- **W2b, eingebettetes Template:** `nsf-writer/templates/minimal1.rle.hex`
  (ca. 18 KB) enthält den Notes-COM-Seed RLE-komprimiert (9.024 Byte). Zwei
  neue Unit-Tests prüfen Expansion/Parsen und Determinismus.
  `generate_minimal <ziel>` erzeugt ohne externe Quelldatei und ohne Notes zur
  Laufzeit eine neue ODS-55-Datei mit synthetischem Dokument; SHA-256-Präfix
  `ADA90393755465EE…`. Frisches Notes-COM liest
  alle synthetischen Werte. Das ist self-contained, aber weiterhin
  template-basiert und **kein** from-zero-Writer.

## 13. W2 from-zero: CX-Literal-Encoder als erster Baustein

`compress_cx_literals` und `compress_cx_chain_literals` in `nsf-core::cx` sind
die ersten eigenen Schreib-Serialisierer: Modus 7, `0 + 8 Bit`-Literale,
Standard-Endmarker, optional als length-prefixierte Kette. Zwei Roundtrip-Tests
mit dem Reader-Decompressor decken leer, kurz, binär und 1 KiB ab. Es folgen
Datei-Header/Info2, Superblock-Body, BDB/UNK, RRV-Buckets, Summary-Bucket mit
Slot-/Nibble-Tabelle, Note-Record sowie Bitmaps/Freispeicher. Erst danach kann
eine neue Datei ohne Vorlage entstehen und gegen Notes geprüft werden.

Ergänzend serialisiert `nsf-writer::container` die bekannten Datei-/DBINFO- und
Info2-Felder sowie den 100-Byte-Superblock-Header; die Parser-Roundtrips sind
getestet. Gegen den Seed ist der Superblock-Header byte-identisch; im Datei-
Header bleiben 63 Erweiterungsbytes unmodelliert und werden nicht kopiert.

`serialize_rrv_bucket` erzeugt moderne RRV-Buckets (Header, Einträge, Logik-
codes, XOR-32-Prüfsumme) aus `RrvLocation`-Listen. Der Writer-Test vergleicht die
geparsten Einträge beider Seed-Buckets nach Serialisierung und Rückparse.

`serialize_bdb` baut BDB-Deskriptoren, UNK-Tabelle und Feldnamtexte und
komprimiert den Body literal-only; der Parser-Roundtrip liefert das gleiche
`Bdb`-Modell. Zusätzliche BDB-Headerfelder außerhalb des Modells sind noch nicht
serialisiert.

`compress_cx_runs` ergänzt CX-Backreferences für wiederholte Einzelbytes; der
Roundtrip-Test deckt kurze, lange Null-/0xAA-Läufe und gemischte Daten ab.

`serialize_superblock` baut aus Superblock-Header und unkomprimiertem Body einen
kompletten Block inklusive run-CX-Encoding und XOR-32-Footer; der Parser-
Roundtrip von Header, Body und Footer ist getestet.

`serialize_note_header` schreibt die modellierten Felder des kompakten
64-Byte- und des vollen 100-Byte-Note-Headers; der Parser-Roundtrip ist an den
Seed-Notes getestet.

## 14. Stand 2026-12-22 und nächste Schritte

Korrigiert (Belege in `docs/validation.md`, Abschnitt 16):

- **H3** galt nur fast: Der letzte Feldname jeder modernen Datei fehlte.
- **H4** galt nicht für 100 Notes, deren Itemliste still verkürzt wurde. Die
  Angaben „100 %“ in den Abschnitten 9–11 sind damit überholt.
- LMBCS wird decodiert; Umlaute stimmen exakt mit Notes überein.

Reihenfolge ab hier – Lesen vor Schreiben:

1. ~~**`$FILE`-Anhänge** lesen, inklusive Huffman/LZ1.~~ Erledigt, siehe
   `docs/validation.md`, Abschnitt 17. Die als `not_a_note_record` gemeldeten
   RRV-Einträge sind Objekte (Signatur `0x001B`).
2. ~~**Non-Summary-Buckets** (Slot-Adresse `0x81……`), Testfall `alog4.ntf`.~~
   Erledigt, siehe `docs/validation.md`, Abschnitt 20.
3. ~~**Rich-Text- und MIME-Werte** gegen Notes vergleichen.~~ Erledigt, siehe
   `docs/validation.md`, Abschnitte 18 und 19.
4. **Schreiben:** ~~LMBCS-Encoder, Allocation-Bitmap, Werte mit anderer Länge.~~
   Erledigt für ODS 55, siehe `docs/validation.md`, Abschnitt 21. ~~Neue
   Dokumente~~: Abschnitt 22. ~~Neue Buckets~~: Abschnitt 23. ~~Neue
   Feldnamen~~: Abschnitt 24. ~~Datumswerte~~: Abschnitt 25.
   ~~Lange Texte, Rich-Text, leere Datenbanken~~: Abschnitt 26.
   ~~Dokumente löschen~~: Abschnitt 27. ~~Anhänge hinzufügen~~: Abschnitt 28.
   ~~Antwortdokumente~~: Abschnitt 29. Die Liste der nächsten Schritte in
   `docs/writer-roadmap.md` ist damit abgearbeitet.
