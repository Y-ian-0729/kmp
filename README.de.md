[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · **Deutsch** · [Español](README.es.md) · [Français](README.fr.md)

# KMP · Wo es hakt, einfach klicken

Markiere unter Windows eine Formel, eine Textstelle oder ein Stück Code auf dem Bildschirm. Die KI erklärt dir den Ausschnitt. Speichere hilfreiche Antworten als Markdown-Karten, um später die passende Buchseite wiederzufinden oder verwandte Begriffe im Wissensgraphen zu entdecken.

**[Für Windows herunterladen](https://github.com/Y-ian-0729/kmp/releases/latest)** · [Neues in v0.3.4](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.4) · [Problem melden](https://github.com/Y-ian-0729/kmp/issues)

> **Vor dem Update** prüfe, ob dein bisheriger Tresor ausgewählt ist. Beende KMP vollständig und sichere den gesamten Ordner des Tresors sowie den Ordner mit den Anwendungsdaten (standardmäßig `%LOCALAPPDATA%\kmp`). Beim ersten Start von v0.3.4 ordnet KMP deine bisherigen Einträge dem dann eingestellten Tresor zu.

## Schnellstart

1. **Installieren.** Lade für Windows 10 (ab Version 1809) oder Windows 11 auf der [Downloadseite](https://github.com/Y-ian-0729/kmp/releases/latest) die Datei mit der Endung `x64-setup.exe` herunter. Für die zentrale Verteilung gibt es ein `.msi`-Paket.
2. **KI-Dienst einrichten.** Wähle in den Einstellungen unter „Fragen und Bilder“ den Anbieter und das Modell aus. Gib unter „Dienstschlüssel“ den passenden API-Schlüssel ein. Für Diagramme brauchst du ein Modell, das Bilder verarbeiten kann. Die Websuche ist optional.
3. **Eine Aufgabe markieren.** Klicke im Chat auf „Ausschnitt erklären“ und dann auf „Auswahl starten“. Beginne innerhalb von 10 Sekunden, einen Rahmen zu ziehen. Beim Loslassen der Maustaste wird der Ausschnitt gesendet. Alternativ kannst du beim Ziehen `Alt+1` (Standardbelegung) gedrückt halten und die Tasten zum Senden loslassen. Mit `Esc` brichst du ab.
4. **Eine Karte anlegen.** Speichere die Erklärung und klicke auf „Gespeichert · Karte öffnen“. Klicke beim Wiederholen auf „Abfragen“. Schreibe erst deine Antwort auf und blende dann die Erklärung zum Vergleich ein.

## Von der Frage zur Wiederholung

| Ziel | Vorgehen |
| --- | --- |
| Nachfragen | Markiere im kleinen Fenster die Stelle, die du zitieren möchtest, und übernimm sie in den Hauptchat. Bearbeite deine Frage vor dem Senden. Du kannst eine Antwort stoppen und erneut anfordern. Beim Seitenwechsel bleibt dein Entwurf für die laufende Sitzung erhalten. |
| Eine Karte finden | Filtere nach Titel, Stichwort oder Kernaussage. Beim Verlassen einer geänderten Karte kannst du weiterarbeiten, speichern oder die Änderungen verwerfen. |
| Den Wissensgraphen erkunden | Bewege die Maus über einen Knoten, um direkte Verbindungen zu sehen. Ein Klick öffnet die Karte. Ziehe auf einer freien Fläche, um den Graphen zu verschieben, und zoome mit dem Mausrad. Schließe die Karte, klicke ins Leere oder drücke `Esc`, um die Hervorhebung aufzuheben. |
| Lernmaterial lesen und kommentieren | Importiere PDF-, EPUB-, DOCX-, PPTX- oder Markdown-Dateien in den Lernbereich. Setze Lesezeichen, füge Anmerkungen hinzu und lies später an derselben Stelle weiter. |
| Zur Buchseite zurückkehren | Karten mit gespeicherter Fundstelle zeigen „Zur Quelle“ an. Die Vorschau lässt deinen Lesestand unverändert. Erst wenn du umblätterst oder das Lesen fortsetzt, aktualisiert ihn KMP. |
| Vokabeln wiederholen | Speichere Wörter im Modus „Sprachlernen“. Versuche am Wiederholungstermin, dich an die Bedeutung zu erinnern, drehe dann die Karte um und bewerte dich selbst. Wenn du ein Wort erneut speicherst, bleibt dein Fortschritt erhalten. |

Hast du den Graphen von einer Karte auf einer anderen Seite aus geöffnet, kommst du mit `Esc` zur Ausgangskarte zurück. Ist im Graphen noch eine andere Karte geöffnet, schließt du sie zuerst mit `Esc`. Beim Abfragen vergleichst du deine Antwort selbst mit der Erklärung. KMP vergibt dafür keine Note und ändert keine Wiederholungstermine für Vokabeln.

## Einblicke in die Oberfläche

| Karten | Wissensgraph |
| --- | --- |
| ![Karten nach Thema durchsehen](docs/design/kmp-ui-live/cards.png) | ![Verbindungen zwischen Karten erkunden](docs/design/kmp-ui-live/graph.png) |
| **Lernbereich** | **Leseansicht** |
| ![Bücher im Regal nach Lesefortschritt ordnen](docs/design/kmp-ui-live/study.png) | ![Von der Karte zur ursprünglichen Seite zurückkehren](docs/design/kmp-ui-live/reader.png) |

Die Bildschirmfotos zeigen Beispieldaten. Sieh dir auch den [Hauptchat](docs/design/kmp-ui-live/chat.png), das [Fenster für die Erklärung eines Ausschnitts](docs/design/kmp-ui-live/panel-answer.png) und [weitere Bildschirmfotos](docs/design/KMP-正式应用优化与验收.md) an. Die [Design-Demo](docs/design/KMP-UI-Demo.html) kannst du herunterladen und im Browser öffnen. Einige der gezeigten Funktionen sind noch in Arbeit.

## Dateien und Datenschutz

- **Deine Karten bleiben auf deinem Rechner.** Wähle in den Einstellungen den Ordner für den Tresor. Ein Wechsel wird nach dem Neustart wirksam. Jeder Tresor hat eigene Einträge. Du kannst die Karten mit Obsidian oder einem Texteditor öffnen. Kopiere für eine Sicherung den gesamten Tresorordner.
- **Beim Fragen werden Inhalte übertragen.** Bei einem Onlinedienst können deine Frage, ausgewählter Text oder ein Bildschirmfoto sowie der zugehörige Kontext an den gewählten Anbieter gehen. Lass Passwörter, Schlüssel und andere vertrauliche Daten aus. Der Dienst kann kostenpflichtig sein.
- **Bildanalyse, lokale Texterkennung und Websuche sind getrennt einstellbar.** Standardmäßig ist nur die Bildanalyse aktiv. Kann ein Programm die Position des markierten Texts nicht angeben, hilft die lokale Texterkennung. Bei aktiver Websuche erhält der Suchdienst die Suchbegriffe, bei kurzen Fragen unter Umständen die ganze Frage.

## Aus dem Quellcode starten

Empfohlen sind Windows x64, Node.js 22 oder 24, pnpm 11, die stabile Rust-Version und die MSVC-Buildtools für C++. Zum Erstellen des Hilfsprogramms für die Bildschirmauswahl brauchst du zusätzlich das .NET 8 SDK. Bei der Installation der Abhängigkeiten muss `cdn.sheetjs.com` erreichbar sein.

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp
pnpm install --frozen-lockfile
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -Tag v0.3.1
pnpm tauri dev
```

`-Tag v0.3.1` legt nur die [Downloadquelle für das Modell und die Laufzeitbibliothek](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.1) fest. Der Quellcode bleibt auf `main`. Fehlen diese beiden Dateien, sind Funktionen wie die Anzeige von Ähnlichkeiten im Graphen eingeschränkt und das Skript zum Erstellen der Installationspakete bricht ab. Bei einer Installation aus einem fertigen Paket entfällt dieser Download.

### Prüfen und Installationspakete erstellen

```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm audit:readme
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo test --manifest-path src-tauri/judge/Cargo.toml
pnpm build:bundle
```

Die Installationspakete liegen anschließend in `src-tauri/target/release/bundle/`. Weitere Informationen findest du in der [Build-Anleitung](docs/BUILD.md) und den [Hinweisen zur Mitarbeit](CONTRIBUTING.md).

### Projektstruktur

| Pfad | Inhalt |
| --- | --- |
| `src/` | Hauptfenster, Auswahlfenster, Graph und Leseansicht mit TypeScript und Vite |
| `src-tauri/` | Tauri 2, Desktopfunktionen in Rust, SQLite-Index und Lernfortschritt |
| `KmpProbe/` | Hilfsprogramm zum Erfassen von Text im ausgewählten Bildschirmbereich unter Windows |
| `test/`, `tools/`, `scripts/` | Automatisierte Tests, Prüfwerkzeuge und Build-Skripte |

Mehr dazu findest du in der [Architekturbeschreibung](docs/ARCHITECTURE.md) und der [Kartenspezifikation](docs/card-spec/). Aktuell gibt es nur eine Windows-Version. Bei sehr vielen Knoten kann der Graph langsamer reagieren. Das integrierte Modell zur Erkennung von Ähnlichkeiten kennt außerhalb des Chinesischen nur einen begrenzten Wortschatz.

## Lizenz und Kontakt

Der Quellcode ist unter [PolyForm Noncommercial 1.0.0](LICENSE) für die nichtkommerzielle Nutzung verfügbar. Für eine kommerzielle Lizenz schreibe an [moyizhongchuang@outlook.com](mailto:moyizhongchuang@outlook.com). Die Modellgewichte auf Basis von [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) stehen unter der MIT-Lizenz. Die Lizenzen für [ONNX Runtime](https://onnxruntime.ai/) und weitere Abhängigkeiten findest du in den [Hinweisen zu Drittanbietern](THIRD-PARTY-NOTICES.md).

Für Vorschläge und Fehlerberichte eröffne ein [Issue](https://github.com/Y-ian-0729/kmp/issues). Melde Sicherheitsprobleme bitte vertraulich über den in den [Sicherheitshinweisen](SECURITY.md) beschriebenen Weg.
