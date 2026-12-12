[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · **Deutsch** · [Español](README.es.md) · [Français](README.fr.md)

# KMP · Wo es hakt, einfach klicken

> Einen Bereich auf dem Bildschirm, den Sie nicht verstehen, einfach auswählen – KMP liest ihn für Sie und sammelt das Wissen als Ihre eigene Kartensammlung.

KMP ist ein **persönlicher Lernassistent für den Windows-Desktop**. Sie wählen auf dem Bildschirm einen beliebigen Bereich aus – Lehrmaterial, ein PDF, Code in der IDE, ein englisches Zitat, ein Diagramm.
KMP erfasst den Inhalt dieses Bereichs (Screenshot mit OCR / UI-Automation-Baum / Zwischenablage), übergibt ihn an ein großes Sprachmodell, das ihn im Stream erklärt,
und schreibt die Erklärung als strukturierte „kognitive Karten“ in Ihren Obsidian-Tresor. Zwischen den Karten wird dabei automatisch ein Graph aufgebaut.

**Das ist kein schnelleres Suchfeld.** Die zentrale Annahme lautet: **Gelerntes Wissen gehört in die eigenen Dateien, nicht auf fremde Server.**
Karten sind reines Markdown, der Tresor ist Ihr eigener Ordner – jederzeit mit jedem Editor zu öffnen und mit jedem Werkzeug zu sichern.

> ⚠️ **Hinweis zur Lizenz**: Dieses Projekt ist **source-available (Quellcode offen)** und steht unter
> [PolyForm Noncommercial 1.0.0](LICENSE) – erlaubt sind private Nutzung, Änderung und Weitergabe, **jede kommerzielle Nutzung ist untersagt**.
> Es handelt sich damit nicht um „Open-Source-Software“ im Sinne der OSI. Siehe Abschnitt [Lizenz](#lizenz).

---

## Oberfläche

| Hauptfenster · Chat | Hauptfenster · Leerzustand |
|---|---|
| ![Hauptfenster](docs/screenshots/chat.png) | ![Leerzustand](docs/screenshots/empty.png) |

| Reader · Dunkel | Reader · Bildannotation |
|---|---|
| ![Reader dunkel](docs/screenshots/reader-dark.png) | ![Bildannotation](docs/screenshots/reader-img-handles.png) |

---

## Was KMP tatsächlich macht

```
Auswahl am Bildschirm → Kontext holen → LLM-Erklärung (Stream) → als Karte → in den Tresor → Graph
   ↑                                                                                             ↓
   └───────────────────  Karten liefern die Suche für die nächste Erklärung  ←───────────────────┘
```

1. **Auswahl**: Das globale Tastenkürzel ruft das Werkzeug auf, ein aufgezogener Rahmen genügt. Drei Modi (Rechteck / Absatz / Element), mit Textmarker und Live-Vorschau während des Ziehens.
2. **Kontext holen**: Bevorzugt wird der UI-Automation-Baum gelesen, um **echten Text** zu erhalten (genauer als OCR und kostenlos); erst wenn das nicht gelingt, folgt Screenshot + PaddleOCR,
   und zuletzt die Zwischenablage. Die drei Quellen werden nach Zuverlässigkeit gestaffelt, und **es wird jedes Mal angezeigt, welche davon verwendet wurde**.
3. **Erklärung**: SSE-Streaming, zeichenweise Ausgabe, jederzeit abbrechbar.
4. **Karte**: Nach dem Ende der Erklärung wird das Ergebnis strukturiert – Titel / Fazit in einem Satz / punktweise Ausführung / Codeblöcke / verknüpfte Begriffe.
   Warum diese Struktur gewählt wurde und wie lang die einzelnen Abschnitte sein sollen, steht in [`docs/card-spec/`](docs/card-spec/).
5. **Ablage**: direkte Ausgabe in den angegebenen Obsidian-Tresor (reines Markdown + Frontmatter), Namenskonflikte werden automatisch aufgelöst.
6. **Graph**: Aus den Schlüsselwörtern und Fach-Tags der Karten entstehen Knoten und Kanten; ein Klick auf einen Knoten führt zurück zur Karte selbst.

Darüber hinaus gibt es: einen integrierten Reader (PDF / EPUB / DOCX / PPTX / Markdown, mit Annotationen, Doppelseiten und Zoom),
den Lernbereich (verteilte Wiederholung, Fortschritt, Lesezeichen) und Export (Anki / Markdown / Bilder).

---

## Lizenz

**Code**: PolyForm Noncommercial 1.0.0 (siehe [LICENSE](LICENSE))

- ✅ Privates Lernen, Forschung, Experimente, Hobbyprojekte – frei nutzbar, frei änderbar, frei weitergebbar
- ✅ Nutzung durch nichtkommerzielle Einrichtungen wie Schulen, gemeinnützige Organisationen oder Behörden
- ❌ **Jede kommerzielle Nutzung** (einschließlich Produktivbetrieb im Unternehmen, SaaS-Angebote, Auslieferung mit kommerziellen Produkten, kostenpflichtiger Support)
- ❌ Kommerzielle Nutzung erfordert eine gesonderte Lizenz – bitte ein Issue eröffnen und den Autor kontaktieren

**Daten und Modelle**: Das Embedding-Modell wird unter **MIT** verteilt und **überlagert** die Code-Lizenz nicht.
Die vollständige Liste steht in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

## Schnellstart

### Direkt herunterladen

Keine Lust, eine Toolchain aufzusetzen? Nimm einen Installer von **[Releases → neueste](https://github.com/Y-ian-0729/kmp/releases/latest)**.

| Datei | Hinweis |
|---|---|
| `KMP_0.3.3_x64-setup.exe` | Empfohlen. Doppelklick; installiert pro Benutzer, keine Admin-Rechte nötig |
| `KMP_0.3.3_x64_en-US.msi` | Für MSI-Deployment / Gruppenrichtlinie / stille Installation |

Der Build aus dem Quellcode steht unten.

### Systemvoraussetzungen

| Abhängigkeit | Version | Hinweis |
|---|---|---|
| Windows | 10 1809+ / 11 | derzeit ausschließlich Windows (benötigt UI Automation, Bildschirmaufnahme, globale Tastenkürzel) |
| Node.js | ≥ 20 | Abhängigkeiten werden mit pnpm verwaltet |
| pnpm | 11.x | `corepack enable` genügt |
| Rust | ≥ 1.77 | `rustup` mit der stable-Toolchain installieren, MSVC Build Tools erforderlich |
| .NET SDK | 8.0 | nur zum Packen der „Auswahlsonde“ nötig (`KmpProbe`), für die tägliche Entwicklung überspringbar |

### Build

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp

# 1) Frontend-Abhängigkeiten (Achtung: xlsx kommt vom offiziellen SheetJS-CDN, cdn.sheetjs.com muss erreichbar sein)
pnpm install

# 2) Laufzeit-Ressourcen holen (Embedding-Modell / ONNX-Laufzeit, zusammen ca. 40 MB)
#    Diese Dateien liegen nicht in git, sondern als Release-Anhang
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

# 3) Entwicklungsstart
pnpm tauri dev

# 4) Installationspaket bauen (msi / nsis, Ergebnis unter src-tauri/target/release/bundle/)
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

> **Was passiert, wenn die Ressourcen fehlen?** Funktionen wie die semantische Ähnlichkeit werden **stillschweigend deaktiviert**, alles andere läuft weiter.
> Die Anwendung stürzt nicht ab, verliert aber einen Teil ihrer Fähigkeiten – überspringen Sie Schritt 2 also nicht.
> `scripts/build-release.ps1` prüft die beiden Dateien vor dem Packen und verweigert den Build, wenn sie fehlen.

Alternativ lässt sich `start-kmp.cmd` direkt verwenden: Es installiert die Abhängigkeiten, baut das Frontend, kompiliert Rust inkrementell, gibt den Commit dieses Builds aus und startet anschließend die frisch kompilierte Binärdatei.

### API-Key konfigurieren

Nach dem ersten Start: **Einstellungen → Modell zum Auswerten / Suchdienst**:

- **Modell zum Auswerten** (wer nach der Auswahl das Bild deutet): DeepSeek, OpenAI-kompatible Endpunkte und weitere
- **Suchdienst** (Websuche zur Ergänzung des Kontexts): Bocha und weitere

Der Key bleibt lokal; unter Windows wird er mit DPAPI verschlüsselt, bevor er auf die Platte geschrieben wird, und landet **niemals** im Klartext in Logs oder Konfigurationsdateien.

---

## Technologie-Stack

| Schicht | Wahl | Begründung |
|---|---|---|
| Hülle | Tauri 2 | Installationspaket ~10 MB, kein mitgeschlepptes Chromium |
| Backend | Rust | direkter Win32-Zugriff nötig (UI Automation / Tastenkürzel / Bildschirmaufnahme), dazu Streaming mit geringer Latenz |
| Frontend | natives TypeScript + Vite | kein Framework. Der UI-Zustand ist komplex, der Renderpfad aber einfach – der Nutzen eines Frameworks wiegt die Debug-Kosten nicht auf |
| Daten | SQLite | Kartenindex, Lernfortschritt; eine Datei, sicherbar, ohne Dienst |
| Kartenablage | reine Markdown-Dateien | Nutzer können jederzeit aussteigen. Das ist ein Produktversprechen, kein Implementierungsdetail |

Architekturdetails stehen in [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

---

## Verzeichnisstruktur

```
src/                 Frontend (natives TS)
  app/               Hauptfenster, Reader, Graph, Lernbereich
  lab/               Spielwiese für Komponenten (wird nicht mitgeliefert)
  selftest/          Selbsttest-Skripte des Frontends
  styles.css         globale Styles und Design-Tokens
  assets/            Icons und statische Ressourcen
src-tauri/           Rust-Backend
  src/               Befehlsschicht (#[tauri::command]) und Funktionsmodule
  judge/             eigenständiges crate: Bewertungs- / Qualitätswerkzeuge
  vendor/wry/        Patch für mehrere Android-Webviews in wry ([patch.crates-io])
  android-keystore/  DPAPI-Äquivalent für Android (bleibt erhalten, wird nicht veröffentlicht)
  resources/         Laufzeit-Ressourcen (große Dateien nicht im Repo, siehe oben)
KmpProbe/            C#-Auswahlsonde (liest den UI-Automation-Baum)
docs/                Architektur, Karten-Spezifikation, Screenshots
  ARCHITECTURE.md    Beschreibung des Ist-Stands, vor Codeänderungen lesen
  BUILD.md           vollständige Schritte und Stolperfallen beim Bau aus dem Quellcode
  card-spec/         Struktur-Spezifikation der kognitiven Karten
tools/               Audit- und Build-Skripte
scripts/             Skripte zum Herunterladen, Packen und Installieren
test/                Frontend-Unit-Tests (vitest)
```

---

## Entwicklung

```powershell
pnpm dev            # nur Frontend (vite, Port 1420)
pnpm tauri dev      # Frontend + Rust zusammen
pnpm test           # vitest
pnpm lint           # eslint
npx tsc --noEmit    # Typprüfung

cd src-tauri; cargo test --lib    # Rust-Unit-Tests
```

Vor Änderungen empfiehlt es sich, [`CONTRIBUTING.md`](CONTRIBUTING.md) zu lesen.

---

## Bekannte Einschränkungen

- **Nur Windows.** Teile des Codes für Android-Tablets bleiben im Repository (`src-tauri/android-keystore/` und der Patch in `vendor/wry/`),
  es werden jedoch keine Installationspakete erzeugt und kein Build garantiert.
- Die Textaufnahme bei der Auswahl hängt von UI Automation ab und **funktioniert bei Electron-Anwendungen und manchen Spielen nicht** (dann wird auf OCR zurückgegriffen).
- Das Graph-Layout wird ab etwa 800 Knoten deutlich träge.

---

## Danksagung

- [TAURI](https://tauri.app/) – Hülle und IPC
- [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) – Basis des Embedding-Modells
- [ONNX Runtime](https://onnxruntime.ai/) – lokale Inferenz

---

## Kontakt

- Fehler / Funktionswünsche: [Issue](https://github.com/Y-ian-0729/kmp/issues) eröffnen
- Sicherheitsprobleme: **bitte kein** öffentliches Issue eröffnen, siehe [SECURITY.md](SECURITY.md)
- Kommerzielle Lizenzierung: moyizhongchuang@outlook.com
