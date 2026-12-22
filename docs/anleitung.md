# Anleitung

Diese Seite beschreibt alle Befehle zum Lesen und Schreiben samt ihren Grenzen. Einen
schnellen Einstieg gibt das [README](../README.md).

- [Lesen mit `nsf-lens`](#lesen-mit-nsf-lens)
- [Schreiben mit `nsf-writer`](#schreiben-mit-nsf-writer)
- [Grenzen beim Lesen](#grenzen-beim-lesen)
- [Grenzen beim Schreiben](#grenzen-beim-schreiben)

## Lesen mit `nsf-lens`

| Befehl | Zweck |
|---|---|
| `inspect <datei>` | Aufbau, Version und Zustand einer Datenbank |
| `check <datei>...` | mehrere Datenbanken prüfen, eine Zeile je Datei |
| `notes <datei>` | Notes auflisten |
| `show <datei> <note-id>` | Felder und Rich-Text einer Note anzeigen |
| `fields <datei>` | alle Feldnamen der Datenbank |
| `export <datei>` | Dokumente als JSON ausgeben |
| `attachments <datei>` | Dateianhänge auflisten oder speichern |
| `images <datei>` | Bilder aus Rich-Text auflisten oder speichern |
| `mime <datei>` | Teile von MIME-Mails auflisten oder speichern |

`nsf-lens <befehl> --help` zeigt alle Optionen. Außer `fields` und `export` kennen alle
Befehle `--json`; `export` schreibt immer JSON.

**Note-IDs** zeigt `notes` hexadezimal an. `nsf-lens` erwartet sie mit `0x`, etwa `0x8FA`; ohne
`0x` gilt die Zahl als dezimal.

### Notes auflisten und anzeigen

```powershell
nsf-lens notes datenbank.nsf --documents-only --limit 100
nsf-lens show datenbank.nsf 0x8FA --full-body --max-chars 0
```

- `notes` zeigt ohne `--limit` 30 Einträge. `--documents-only` lässt Gestaltungselemente weg.
- `show` kürzt lange Werte auf 240 Zeichen; `--max-chars 0` hebt das auf. `--full-body` gibt
  den ganzen Rich-Text aus statt einer Vorschau.
- In Rich-Text trennt ein Tabulator die Zellen einer Tabelle und ein Umbruch ihre Zeilen.

### Als JSON exportieren

```powershell
nsf-lens export datenbank.nsf --output dokumente.json
```

Exportiert werden alle nicht gelöschten Dokumente. `--all-notes` nimmt Gestaltungselemente und
Löschvermerke dazu. Rich-Text steht je Feld unter dem Schlüssel `rich_text`.

### Anhänge, Bilder und MIME-Teile speichern

```powershell
nsf-lens attachments datenbank.nsf
nsf-lens attachments datenbank.nsf --extract anhaenge --note 0x8FA
nsf-lens images datenbank.nsf --extract bilder --documents-only
nsf-lens mime mail.nsf --extract mails
```

- Ohne `--extract` wird nur aufgelistet, mit Größe und SHA-256.
- Mit `--extract` entstehen Dateien unter `<ordner>\<note-id>\<name>`. Der Ordner muss neu oder
  leer sein.
- `--note` beschränkt auf eine Note, `--documents-only` auf Dokumente.
- `mime` speichert Texte im ursprünglichen Zeichensatz. `show` und `export` wandeln sie nach
  UTF-8 um.
- Ist etwas nicht lesbar, endet der Befehl mit einem Fehler.

## Schreiben mit `nsf-writer`

`nsf-writer` ist eine Bibliothek. Für die Kommandozeile gibt es Beispielprogramme, die aus dem
Projektordner gestartet werden.

> **Experimentell.** Arbeite nur mit Kopien, die in Notes nicht geöffnet sind, und prüfe das
> Ergebnis in Notes, bevor du es verwendest.

Alle Programme lesen eine Quelldatei und schreiben eine neue Datei. Die Quelle bleibt unverändert,
und eine vorhandene Zieldatei wird nie überschrieben. Note-IDs sind hier immer hexadezimal, mit
oder ohne `0x`.

Geschrieben wird nur das Format ODS 55. `nsf-lens inspect` zeigt die Version an. Ältere
Datenbanken wandelt Notes in einer Kopie um. Der Pfad muss vollständig sein:

```powershell
& "C:\HCL\Notes\ncompact.exe" -c "C:\Pfad\zur\kopie.nsf"
```

### Feld ändern oder ergänzen

```powershell
cargo run --release -p nsf-writer --example set_field -- quelle.nsf neu.nsf 8F6 Name text "Größer und länger"
```

`--add` ergänzt ein Feld, das das Dokument noch nicht hat:

```powershell
cargo run --release -p nsf-writer --example set_field -- --add quelle.nsf neu.nsf 8F6 "Größe" number 42
```

### Dokument anlegen

Auf die beiden Dateien folgen beliebig viele Felder, jeweils mit Name, Typ und Wert:

```powershell
cargo run --release -p nsf-writer --example create_document -- quelle.nsf neu.nsf Form text Kunde Name text "Müller" Tags list "neu|wichtig"
```

Mit `--response-to` wird daraus eine Antwort auf ein vorhandenes Dokument:

```powershell
cargo run --release -p nsf-writer --example create_document -- --response-to 8F6 quelle.nsf neu.nsf Form text Antwort Body richtext "Einverstanden."
```

Feldnamen, die es in der Datenbank noch nicht gibt, werden angelegt. Ein Tippfehler erzeugt also
ein neues Feld.

### Feldtypen

| Typ | Wert | Beispiel |
|---|---|---|
| `text` | Text | `"Müller"` |
| `number` | Zahl mit Dezimalpunkt | `42.5` |
| `list` | Textliste | `"neu\|wichtig"` |
| `date` | ein Datum, eine Uhrzeit oder ein Zeitpunkt | `2024-07-15`, `14:30`, `2024-07-15T14:30:00+02:00` |
| `dates` | Datumsliste, Zeiträume mit `/` | `"2024-08-01/2024-08-14\|2024-12-24"` |
| `richtext` | Rich-Text aus der Befehlszeile | `"Einverstanden."` |
| `richtextfile` | Rich-Text aus einer Textdatei in UTF-8 | `brief.txt` |
| `longtext` | langer Text, der nicht zur Dokumentgröße zählt | `"..."` |

- Bei `create_document` trennt `|` die Einträge einer Liste. Bei `set_field` steht jeder Eintrag
  als eigenes Argument.
- Ein Zeitpunkt braucht seinen Abstand zu UTC, damit er eindeutig ist.
- Felder vom Typ `longtext` erscheinen nicht in Ansichten.
- Fett, Kursiv und Schriftgröße gehen nur über die Bibliothek (`TextRun`).

### Dateien anhängen

```powershell
cargo run --release -p nsf-writer --example attach_file -- quelle.nsf neu.nsf 8F6 Body rechnung.pdf foto.jpg
```

`Body` ist das Rich-Text-Feld, in dem ein Verweis auf die Dateien stehen soll. Mit `-` statt eines
Feldnamens erscheinen sie unter dem Dokument.

### Dokumente löschen

```powershell
cargo run --release -p nsf-writer --example delete_document -- quelle.nsf neu.nsf 8F6 8FA
```

Gelöscht wird endgültig und samt Anhängen. Zurück bleibt ein Löschvermerk, mit dem die Replikation
das Dokument auch in anderen Repliken löscht. Antworten auf das Dokument bleiben erhalten, wie in
Notes.

## Grenzen beim Lesen

- **Verschlüsselung:** Verschlüsselte Datenbanken, Anhänge und MIME-Teile werden als solche
  gemeldet, aber nicht gelesen.
- **Rich-Text:** Ausgegeben werden Text, Bilder und Dateiverweise. Schriftstile, Links,
  Abschnitte und alte Notes-Bitmaps werden nicht ausgewertet.
- **Formeln** erscheinen nur als Kennung, nicht als Quelltext.
- **Notes-Logik:** Masken, Ansichten, Zugriffsrechte und Signaturen werden nicht ausgewertet. Wer
  die Datei lesen kann, sieht also auch Dokumente mit Leserfeldern.
- **Sehr alte Anhänge** aus der Zeit vor ODS 43 (Signatur `0x0007`) lassen sich nicht speichern.
- **MIME-Teile**, die sich mehrere Notes teilen, werden als nicht unterstützt gemeldet.
- **Sehr große Dateien mit ODS 43** können eine mehrseitige Karte der Non-Summary-Buckets haben.
  `inspect` meldet das; die betroffenen Werte gelten als ungelesen.

## Grenzen beim Schreiben

Was der Writer nicht sicher beherrscht, lehnt er mit einer Fehlermeldung ab.

| Größe | Höchstens |
|---|---|
| Feld (`text`, `list`, `longtext`) | 32 KB |
| Dokument ohne Rich-Text, `longtext` und Anhänge | knapp 64 KB |
| Rich-Text-Feld | etwa 7 MB |
| Dateien je Dokument | 256, jede unter 2 GB (geprüft bis 20 MB) |
| Antworten auf ein Dokument | etwa 15.800, bei großen Dokumenten weniger |
| Dokumente je Datenbank | geschätzt 36.000 bis 50.000 |

- **Signierte und verschlüsselte Inhalte** lassen sich nicht ändern.
- **Rich-Text** wird immer als Ganzes ersetzt, samt Bildern und Verweisen. Bilder, Tabellen, Links
  und Farben lassen sich nicht schreiben, MIME-Inhalte auch nicht.
- **Feldnamen** dürfen nicht mit `$` beginnen und höchstens 250 Zeichen lang sein. Neue Namen dürfen
  nur westeuropäische Zeichen enthalten.
- **Feldtyp:** Er bleibt beim Ändern gleich. Aus einem Datum wird also keine Datumsliste.
- **Datumswerte** vor 1753 werden abgelehnt.
- **Anhänge** werden nicht komprimiert, und ein Dateiname darf je Dokument nur einmal vorkommen.
  Einzelne Anhänge entfernen geht nicht.
- **Antworten:** Ein vorhandenes Dokument lässt sich nicht nachträglich zur Antwort machen. Felder
  aus dem Elterndokument werden nicht übernommen.
- **Gestaltung und Profildokumente** können weder gelöscht noch beantwortet werden.
- **Gelöschte Inhalte** können in unbenutzten Teilen der Datei stehen bleiben, bis Notes sie
  kompaktiert.
- **Eine neue Datenbank** lässt sich nicht von Grund auf erzeugen. Nötig ist eine vorhandene, die
  auch leer sein kann.

Belege und Messwerte zu diesen Angaben stehen im [Messprotokoll](validation.md), Abschnitte 16 bis 20
zum Lesen und 21 bis 29 zum Schreiben.
