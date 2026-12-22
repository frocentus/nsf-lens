# NSF-Lens

NSF-Lens liest Datenbanken von HCL Notes und Domino (`.nsf`, `.ntf`), ohne dass Notes installiert
sein muss. Das Projekt ist in Rust geschrieben und besteht aus einem Kommandozeilenprogramm und
zwei Bibliotheken. Eine davon kann Datenbanken auch ändern.

> **Status:** Prototyp. Das Lesen ist an vielen Datenbanken mit Notes 14.5 verglichen. Das Schreiben
> ist experimentell und nur für Kopien gedacht.

## Funktionen

**Lesen** (ODS 20, 43, 52 und 55)

- Dokumente und Gestaltungselemente auflisten, Felder anzeigen
- Rich-Text und MIME-Mails als Text ausgeben
- Dateianhänge, Bilder und MIME-Teile speichern
- Dokumente als JSON exportieren

**Schreiben** (nur ODS 55, immer in eine neue Datei)

- Dokumente und Antwortdokumente anlegen
- Felder ändern und ergänzen: Text, Listen, Zahlen, Datumswerte, Rich-Text
- Dateien anhängen
- Dokumente löschen, auch für die Replikation

ODS ist die Version des Dateiformats; `nsf-lens inspect` zeigt sie an.

## Installation

Voraussetzung ist [Rust](https://www.rust-lang.org/tools/install) ab Version 1.75.

```powershell
git clone https://github.com/frocentus/nsf-lens.git
```

```powershell
cd nsf-lens
```

```powershell
cargo install --path crates/nsf-cli
```

Danach steht der Befehl `nsf-lens` zur Verfügung. Fehlt unter Windows der Linker, hilft der Hinweis
unter [Bauen und testen](docs/entwicklung.md#bauen-und-testen).

## Schnellstart

Überblick über eine Datenbank:

```powershell
nsf-lens inspect datenbank.nsf
```

Dokumente auflisten und eines davon anzeigen:

```powershell
nsf-lens notes datenbank.nsf --documents-only
```

```powershell
nsf-lens show datenbank.nsf 0x8FA
```

Alle Dokumente als JSON exportieren und Anhänge speichern:

```powershell
nsf-lens export datenbank.nsf --output dokumente.json
```

```powershell
nsf-lens attachments datenbank.nsf --extract anhaenge
```

Ein Dokument anlegen. Das Ergebnis steht in `neu.nsf`, die Quelle bleibt unverändert:

```powershell
cargo run --release -p nsf-writer --example create_document -- quelle.nsf neu.nsf Form text Kunde Name text "Müller"
```

Alle Befehle, Optionen und Feldtypen erklärt die [Anleitung](docs/anleitung.md).

## Als Bibliothek verwenden

```toml
[dependencies]
nsf-core = { git = "https://github.com/frocentus/nsf-lens" }
nsf-writer = { git = "https://github.com/frocentus/nsf-lens" }
```

```rust
use nsf_core::Database;
use nsf_writer::{create_document, edit::now, FieldValue};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bytes = std::fs::read("quelle.nsf")?;
    let db = Database::open(&bytes)?;

    // Note-ID und Universal-ID aller Dokumente ausgeben
    for note in db.enumerate_notes()?.notes {
        if note.header.note_class.is_document() && !note.header.is_likely_deletion_stub() {
            println!("{:X} {}", note.rrv_identifier, note.header.unid_hex());
        }
    }

    // Dokument anlegen und als neue Datei speichern
    let fields = [
        ("Form", FieldValue::Text("Kunde")),
        ("Umsatz", FieldValue::Number(1200.0)),
    ];
    let created = create_document(&db, &fields, now()?)?;
    std::fs::write("neu.nsf", created.image)?;
    Ok(())
}
```

## Einschränkungen

- Verschlüsselte Datenbanken und Inhalte werden erkannt, aber nicht entschlüsselt.
- Masken, Ansichten, Zugriffsrechte und Signaturen werden nicht ausgewertet.
- Geschrieben wird nur ODS 55. Ältere Datenbanken muss Notes vorher umwandeln.
- Signierte Felder lassen sich nicht ändern.
- Neue Datenbanken lassen sich nicht von Grund auf erzeugen, nur aus einer vorhandenen.

Alle Einschränkungen und Größengrenzen stehen in der Anleitung:
[beim Lesen](docs/anleitung.md#grenzen-beim-lesen) und
[beim Schreiben](docs/anleitung.md#grenzen-beim-schreiben).

## Dokumentation

| Dokument | Inhalt |
|---|---|
| [Anleitung](docs/anleitung.md) | alle Befehle, Feldtypen und Grenzen |
| [Entwicklung](docs/entwicklung.md) | Aufbau, Tests, Vergleich mit Notes |
| [Formatnotizen](docs/format-notes.md) | wie NSF-Dateien aufgebaut sind |
| [Messprotokoll](docs/validation.md) | was wie geprüft wurde, mit Ergebnissen |
| [Roadmap zum Schreiben](docs/writer-roadmap.md) | Entscheidungen und offene Punkte |

## Lizenz

NSF-Lens steht unter der [Apache-Lizenz 2.0](LICENSE-APACHE). Teile des Lesers sind vom
[Sherlock NSF Parser](https://github.com/Sherlock-Forensics/sherlock-nsf-parser) (Apache-2.0)
abgeleitet. Als Formatreferenz diente außerdem [libnsfdb](https://github.com/libyal/libnsfdb), ohne
Code daraus zu übernehmen. Einzelheiten stehen in [NOTICE.md](NOTICE.md).

„Lotus Notes“, „Domino“ und „HCL“ sind Marken ihrer jeweiligen Inhaber. Dieses Projekt ist nicht mit
HCL verbunden.
