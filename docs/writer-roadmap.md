# Vom Lesen zum Schreiben – Roadmap und Voraussetzungen

Der Rust-Reader und die CLI sind absichtlich **read-only**. Die folgenden Schritte
beschreiben den Weg zum Schreiben; W0 ist als separater Notes-API-Prototyp
umgesetzt. W1 ist als experimentelle `nsf-writer`-Crate für den bytegenauen
Nibble-Roundtrip und gleichlange Textänderungen umgesetzt; die weitergehende
strukturelle Serialisierung und W2–W3 sind noch Roadmap.

**Nachtrag W0:** `scripts/notes-import.ps1` und `scripts/verify-w0.ps1` importieren
App-A mit 41 Dokumenten/512 Feldern und App-B mit 20 Dokumenten/300
Feldern; jedes importierte Feld wurde mit frischem Notes-COM-Oracle verifiziert.
**Nachtrag W1:** `nsf-writer::reencode_nibble_layer` erzeugt aus der decodierten
Kopie wieder bytegenaue Rohbytes (22/22 Rohinputs identisch), und
`edit_text_field_same_length` liefert eine auf einer Kopie Notes-lesbare
gleichlange Textänderung. Details: `docs/validation.md`, Abschnitte 9 und 11.

**Nachtrag W3:** `nsf_writer::set_field` ändert Texte, Textlisten und Zahlen auf
beliebige Länge, in einer neuen Datei und nur für ODS 55. Ansichten, `nfixup` und
`ncompact` kommen damit zurecht (`docs/validation.md`, Abschnitt 21).
`nsf_writer::create_document` legt neue Dokumente an (Abschnitt 22). Beide belegen bei
Bedarf neuen Platz: Buckets, Kartenseiten, Bitmaps, RRV-Buckets und Seiten im
Verzeichnis der Universal-IDs (Abschnitt 23). `nsf_writer::add_field` ergänzt Felder;
neue Feldnamen werden in die Namenstabelle eingetragen (Abschnitt 24). Datumswerte,
Datumslisten und Zeiträume: Abschnitt 25. Lange Texte, Rich-Text und das erste Dokument
einer leeren Datenbank: Abschnitt 26. `nsf_writer::delete_document` löscht Dokumente mit
Löschvermerk für die Replikation (Abschnitt 27). `nsf_writer::attach_file` hängt Dateien
an (Abschnitt 28), `nsf_writer::create_response` legt Antwortdokumente an (Abschnitt 29).

**Entschieden:** Geschrieben wird nur ODS 55. Ältere Datenbanken wandelt Notes vorher um
(Abschnitt 24.4).

Die geplanten Schritte sind damit umgesetzt. Bekannte Lücken, noch ohne Reihenfolge:

- Verschlüsselte Dokumente und Felder in signierten Dokumenten ändern.
- Anhänge komprimieren, einzelne Anhänge entfernen, MIME-Inhalte schreiben.
- Dokumente, die Notes wegen ihrer Größe anders ablegt (etwa mehr als 15.800 Antworten).

## Was der Leser bereits über den Schreibpfad gelernt hat

- ODS 20 und ODS 43/52/55 haben verschiedene Adressierungs- und Wertlayouts. Ein
  Writer braucht mindestens ein ODS-Profil (realistisch: zunächst nur ODS 55).
- Datei-Header-Größe, DBINFO, `Information2`, Superblock-Kopien, BDB, Summary-
  Deskriptor-Karte, RRV-Buckets, Bucket-Slot-Tabellen und Note-Header greifen
  ineinander. Eine neue Note ist kein isolierter Append.
- Der beobachtete Zwischenzustand nach dem Deaktivieren der Verschlüsselung zeigt:
  Ein gültiger Header und eine kleinere Datei bedeuten nicht, dass alle Notizen
  erreichbar sind. Notes schrieb die Dokument-RRV erst nach `db.Compact()` bzw.
  beim vollständigen Schließen. Ein Writer muss einen vollständig konsistenten
  Commit erzeugen und mit Notes prüfen.
- Notes ist selbst ein Schreiber: Beim Öffnen von Kopien änderten sich Metadaten
  und Datei-Hashes; ein nicht sauber beendeter Notes-Prozess konnte von der Platte
  abweichende Werte liefern. Tests brauchen deshalb definierte Snapshots,
  Hashes und einen frischen Notes-Prozess.

## Empfohlene Stufen

### W0 – Schreiben über die Notes-API (zuerst, risikoarm)

Ziel: Daten aus einem NSF in ein neues NSF schreiben, ohne NSF-Bytes selbst zu
manipulieren.

1. Mit `Lotus.NotesSession` + `Initialize()` eine **Kopie** öffnen.
2. Mit `NotesDatabase.CreateCopy()` eine leere Zieldatenbank aus einem geprüften
   Template/einer leeren Quell-DB erzeugen. `CreateCopy` kopiert Design und ACL,
   aber keine Dokumente (in diesem Lauf: 0 Dokumente; das ist dokumentiertes
   Verhalten).
3. Dokumente feldweise lesen und über `CreateDocument`/`ReplaceItemValue`/`Save`
   in die Ziel-DB schreiben. Rich-Text, Anhänge und Leserlisten sind eigene
   Typfälle; mit einfachen Text-/Zahlenfeldern beginnen.
4. Ergebnis mit `AllDocuments`, Stichprobenfeldern und erneutem Öffnen verifizieren.

Dieser Weg trainiert die Feld-/Semantikmapping-Schicht und liefert einen
Roundtrip-Referenzpfad, schreibt aber keine NSF-Struktur.

### W1 – Synthetische Writer-Fixtures im Speicher

Eigene Einheiten zum Serialisieren der bereits gelesenen Strukturen bauen:

- `Information2`, Superblock-Body (inkl. CX-Komprimierung/Prüfsumme),
- BDB mit RRV-Deskriptoren und UNK-Tabelle,
- Summary-Bucket mit Slot-Tabelle, RRV-Bucket, Note-Record mit Item-Werten.

Zuerst nur **im Speicher** und gegen den eigenen Parser; danach eine neue Datei in
`out/` schreiben. Jede Struktur bekommt einen Roundtrip-Test und Malformed-Tests.
Noch keine Änderung an bestehenden NSF-Dateien.

### W2 – Neue, minimale NSF in einer Wegwerfkopie

Ein Writer erzeugt eine neue Datei (nicht In-place) mit einer kleinen,
wohldefinierten Dokumentmenge. Benötigt werden mindestens:

- gültige Größen-/Positionsbeziehungen aller oben genannten Ebenen,
- freie/belegte Buckets und Bitmaps, soweit Notes sie beim Öffnen prüft,
- korrekte RRV-/Bucket-Referenzen und Identitätskennungen,
- Superblock-/BDB-/Bucket-Prüfsummen und Kandidatenkopien,
- Verhalten mit dem Journal/Transaktionszustand, das Notes beim Öffnen erwartet.

Abnahme: Notes öffnet die Datei ohne Reparaturdialog, `AllDocuments.Count` und
alle Testfelder stimmen, Schließen/erneutes Öffnen ändert die Erwartung nicht.
Bis dahin bleibt der Writer ein Experiment in einem eigenen Crate/Feature, nie
Teil des stabilen `nsf-lens`-Kommandos.

### W3 – Änderungen an bestehenden Datenbanken

Erst nach W2: Schreiben in eine **Kopie** einer bestehenden DB (z. B. neues
Dokument, Feld ändern, Anhang hinzufügen). Dafür sind zusätzlich zu lösen:

- Bucket-Auswahl/Neuanlage, Freispeicher, Bitmap-/Reserved-Bereiche,
- Aktualisierung der RRV-/Summary-Deskriptor-Karten und aller relevanten Zähler,
- Transaktions-/Wiederanlaufverhalten, Dateisperren, Journal,
- View-Indizes, Volltextindex, Replikationsmetadaten und `$UpdatedBy`/`$Revisions`.
  Notes kann Indizes neu aufbauen; der Writer darf sich nicht darauf verlassen,
  dass sein minimaler Datensatz für Ansichten ausreicht.

In-place-Schreiben auf produktive Datenbanken ist ausdrücklich **nicht** Teil der
Roadmap für diesen Prototyp. Originale unter `%NOTES_DATA_DIR%` werden vom
Reader/Writer nicht geöffnet; nur Kopien in Workspace-Verzeichnissen.

## Sicherheitsregeln für jeden Schreibschritt

1. Vorher Hash und Größe sichern; nie eine vorhandene Datei überschreiben.
2. In eine neue temporäre Datei schreiben, erst nach erfolgreicher Validierung
   atomar umbenennen.
3. Notes muss auf der Kopie geschlossen sein, solange der Writer schreibt; danach
   eine frische Notes-Instanz zum Öffnen verwenden.
4. Abnahme mit unabhängigem Notes-COM (Dokumentzahl, NoteIDs, Felder) und eigenem
   Reader; Abweichungen blockieren den Commit.
5. Verschlüsselung, ACL-/Signatur-/Leserfelder und ID-Dateien sind zunächst
   außerhalb des Umfangs. Dafür reichen reine Container-Kenntnisse nicht.

## Offene technische Fragen vor W2

- Die Bucket-Nibble-Prüfsumme (512-Byte-Blöcke, Offset `0x42`, Tabelle am
  Bucket-Ende) ist geklärt und im Reader implementiert (`docs/validation.md`,
  Abschnitt 10).
- Prüfsummen, Allocation-Bitmap, Freiplatz und Log geänderter Notes sind geklärt
  (`docs/validation.md`, Abschnitt 21), ebenso die `data_note_identifier_table` und das
  Verzeichnis der Universal-IDs (Abschnitt 22) und das Anlegen neuer
  Buckets (Abschnitt 23).
- `set_field` ersetzt nur die neueste Superblock-Kopie. Notes nimmt das an; wie es bei
  einer beschädigten Kopie auf ältere zurückgreift, ist nicht geprüft.
- Welche Notes-Version/Ods ein Writer als Ziel deklariert und wie er von Notes
  mit älteren/neueren Versionen behandelt wird.
- Ob ein minimaler eigener Writer realistisch ist oder ob ein Notes-API-/DXL-
  Export/Import als dauerhafter Schreibweg vorzuziehen ist. Für den Produktnutzen
  ist W0 oft die robustere Wahl; der Roh-Writer bleibt ein Forschungsziel.

W0 und die W1-Roundtrip-Schicht sind umgesetzt und verifiziert. Die W2a/W2b-
Vorstufen erzeugen per W1-Edit + Re-Encoding aus einem Notes-COM-Minimal-Seed
eine neue, von Notes akzeptierte Kopie mit synthetischen Text-/Zahlenwerten;
W2b bettet den Seed RLE-komprimiert im Crate ein und benötigt zur Laufzeit
weder Quelldatei noch Notes. Die nächste konkrete Arbeit ist die strukturelle
Serialisierung der Containerobjekte für einen echten from-zero-W2-Writer sowie
eine Bestandsaufnahme der Block-/Bitmap-Strukturen aus den Superblock-Bodies;
parallel bleiben Mutationstests für den Reader sinnvoll. Der erste eigene
Serialisierer auf dem from-zero-Weg ist ein CX-Literal-Encoder
(`compress_cx_literals`) mit Roundtrip-Tests; die eigentlichen Container-
Serialisierer für W2 sind noch zu bauen.
