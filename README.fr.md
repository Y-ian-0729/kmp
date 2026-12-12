[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · **Français**

# KMP · Cliquez là où vous bloquez

> Capturez sur l'écran un passage que vous ne comprenez pas : KMP le lit à votre place et dépose ce savoir dans votre propre coffre de fiches.

KMP est un **assistant d'apprentissage personnel pour le bureau Windows**. Vous capturez n'importe quelle zone de l'écran — un support de cours, un PDF, du code dans l'IDE, un texte en anglais, un graphique —
il en extrait le contenu (OCR de capture d'écran / arbre d'accessibilité / presse-papiers), le confie à un grand modèle qui l'explique en flux,
puis range l'explication sous forme de « fiches cognitives » structurées dans votre coffre Obsidian, en construisant automatiquement le graphe des liens entre les fiches.

**Ce n'est pas une barre de recherche plus rapide.** Son pari central : **le savoir appris doit rester dans vos propres fichiers, pas sur les serveurs de quelqu'un d'autre.**
Les fiches sont du Markdown pur, le coffre est votre propre dossier : vous pouvez l'ouvrir à tout moment avec n'importe quel éditeur et le sauvegarder avec n'importe quel outil.

> ⚠️ **Licence** : ce projet est **source-available (sources publiques)**, distribué sous
> [PolyForm Noncommercial 1.0.0](LICENSE) — l'usage personnel, la modification et la redistribution sont autorisés, **tout usage commercial est interdit**.
> Ce n'est pas un « logiciel libre » au sens de l'OSI. Voir la section [Licence](#licence).

---

## Interface

| Écran principal · Discussion | Écran principal · État vide |
|---|---|
| ![Écran principal](docs/screenshots/chat.png) | ![État vide](docs/screenshots/empty.png) |

| Lecteur · Thème sombre | Lecteur · Annotations d'image |
|---|---|
| ![Lecteur en thème sombre](docs/screenshots/reader-dark.png) | ![Annotations d'image](docs/screenshots/reader-img-handles.png) |

---

## Ce qu'il fait concrètement

```
Capture d'écran  →  Récupération du contexte  →  Explication LLM en flux  →  Écriture des fiches  →  Dépôt dans le coffre  →  Graphe
   ↑                                                                                                                               ↓
   └───────────────────────────────  les fiches alimentent la recherche de l'explication suivante  ←───────────────────────────────┘
```

1. **Capture** : appelée par un raccourci global, il suffit de tracer un rectangle. Trois modes (rectangle / paragraphe / élément), avec surligneur et aperçu en temps réel pendant le tracé.
2. **Récupération du contexte** : lecture prioritaire de l'arbre UI Automation pour obtenir le **texte réel** (plus précis que l'OCR et gratuit) ; à défaut, repli sur une capture d'écran + PaddleOCR,
   et en dernier recours le presse-papiers. Les trois sources se dégradent par ordre de fiabilité, et **l'application vous indique chaque fois laquelle a été utilisée**.
3. **Explication** : sortie en flux SSE, affichage caractère par caractère, interruption possible à tout moment.
4. **Fiches** : une fois l'explication terminée, structuration selon la spécification des fiches — titre / conclusion en une phrase / développement en points / blocs de code / termes associés.
   Pour savoir pourquoi cette structure et combien de mots par section, voir [`docs/card-spec/`](docs/card-spec/).
5. **Enregistrement** : écriture directe dans le coffre Obsidian que vous avez indiqué (Markdown pur + frontmatter), avec déduplication automatique en cas de conflit de nom de fichier.
6. **Graphe** : des nœuds et des arêtes poussent à partir des mots-clés et des étiquettes de discipline des fiches ; un clic sur un nœud ramène à la fiche elle-même.

S'y ajoutent : un lecteur intégré (PDF / EPUB / DOCX / PPTX / Markdown, avec annotations, double page et zoom),
l'espace étude (révision espacée, progression, signets) et l'export (Anki / Markdown / image).

---

## Licence

**Code** : PolyForm Noncommercial 1.0.0 (voir [LICENSE](LICENSE))

- ✅ Apprentissage personnel, recherche, expérimentation, projets de loisir — usage, modification et redistribution libres
- ✅ Usage par des établissements scolaires, des organisations à but non lucratif, des administrations et autres organismes non commerciaux
- ❌ **Tout usage commercial** (y compris l'usage en production interne à une entreprise, la mise en SaaS, la distribution avec un produit commercial, la fourniture de support payant)
- ❌ L'usage commercial exige une licence séparée — ouvrez une issue pour contacter l'auteur

**Données et modèles** : le modèle d'embedding est distribué sous **MIT**, licence qui s'applique indépendamment de celle du code.
La liste complète figure dans [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

---

## Démarrage rapide

### Téléchargement direct

Pas envie d'installer une chaîne de compilation ? Prenez un installeur sur **[Releases → dernière version](https://github.com/Y-ian-0729/kmp/releases/latest)**.

| Fichier | Remarque |
|---|---|
| `KMP_0.3.2_x64-setup.exe` | Recommandé. Double-clic ; s'installe dans le profil utilisateur, sans droits administrateur |
| `KMP_0.3.2_x64_en-US.msi` | Pour un déploiement MSI / stratégie de groupe / installation silencieuse |

La compilation depuis les sources est décrite plus bas.

### Prérequis

| Dépendance | Version | Remarques |
|---|---|---|
| Windows | 10 1809+ / 11 | Windows uniquement pour l'instant (repose sur UI Automation, la capture d'écran et les raccourcis globaux) |
| Node.js | ≥ 20 | Dépendances gérées avec pnpm |
| pnpm | 11.x | `corepack enable` suffit |
| Rust | ≥ 1.77 | Installez la toolchain stable avec `rustup` ; MSVC build tools requis |
| .NET SDK | 8.0 | Nécessaire uniquement pour empaqueter la « sonde de capture » (`KmpProbe`), inutile au développement courant |

### Compilation

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp

# 1) dépendances du front-end (attention : xlsx s'installe depuis le CDN officiel de SheetJS, l'accès à cdn.sheetjs.com est requis)
pnpm install

# 2) récupération des ressources d'exécution (modèle d'embedding / bibliothèque ONNX, environ 40 Mo au total)
#    ces fichiers ne sont pas versionnés dans git, ils se téléchargent depuis les pièces jointes de la Release
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

# 3) lancement en développement
pnpm tauri dev

# 4) génération de l'installeur (msi / nsis, artefacts dans src-tauri/target/release/bundle/)
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

> **Que se passe-t-il si les fichiers de ressources manquent ?** Les fonctions de similarité sémantique sont **désactivées silencieusement**, le reste continue de fonctionner.
> L'application ne plante pas, mais perd une partie de ses capacités — ne sautez donc pas l'étape 2.
> `scripts/build-release.ps1` vérifie la présence de ces deux fichiers avant l'empaquetage et refuse de produire le paquet s'ils manquent.

Vous pouvez aussi utiliser directement `start-kmp.cmd` : il installe les dépendances, compile le front-end, recompile Rust de façon incrémentale, affiche le commit de la compilation en cours, puis lance le binaire qui vient d'être produit.

### Configuration de la clé d'API

Au premier démarrage, ouvrez **Réglages → Modèle d'analyse / Service de recherche** :

- **Modèle d'analyse** (qui regarde l'image et parle après une capture) : DeepSeek, points de terminaison compatibles OpenAI, etc.
- **Service de recherche** (recherche en ligne pour compléter le contexte) : Bocha, etc.

La clé reste en local ; sous Windows, elle n'est écrite sur le disque qu'après chiffrement par DPAPI, et **n'apparaît jamais en clair** dans un journal ou un fichier de configuration.

---

## Pile technique

| Couche | Choix | Raison |
|---|---|---|
| Enveloppe | Tauri 2 | Installeur d'environ 10 Mo, pas besoin d'embarquer un Chromium |
| Back-end | Rust | Nécessité d'appeler directement Win32 (UI Automation / raccourcis / capture d'écran) et d'obtenir un flux à faible latence |
| Front-end | TypeScript natif + Vite | Aucun framework. L'état de l'interface est complexe mais le chemin de rendu est simple ; le gain d'un framework ne compense pas son coût de débogage |
| Données | SQLite | Index des fiches et progression d'apprentissage ; fichier unique, sauvegardable, sans service à installer |
| Stockage des fiches | Fichiers Markdown purs | L'utilisateur peut partir à tout moment. C'est une promesse du produit, pas un détail d'implémentation |

Les détails de l'architecture sont dans [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

---

## Arborescence

```
src/                 front-end (TS natif)
  app/               écran principal, lecteur, graphe, espace étude
  lab/               banc d'essai des composants (non publié dans le paquet)
  selftest/          scripts d'auto-test du front-end
  styles.css         styles globaux et jetons de design
  assets/            icônes et ressources statiques
src-tauri/           back-end Rust
  src/               couche de commandes (#[tauri::command]) et modules fonctionnels
  judge/             crate indépendante : outils de notation / d'évaluation de qualité
  vendor/wry/        patch Android multi-webview pour wry ([patch.crates-io])
  android-keystore/  équivalent DPAPI côté Android (conservé, non publié)
  resources/         ressources d'exécution (gros fichiers non versionnés, voir ci-dessus)
KmpProbe/            sonde de capture en C# (récupère l'arbre UI Automation)
docs/                architecture, spécification des fiches, captures d'écran
  ARCHITECTURE.md    description de l'état actuel, à lire avant de modifier le code
  BUILD.md           étapes complètes de compilation depuis les sources et pièges à éviter
  card-spec/         spécification de structure des fiches cognitives
tools/               scripts d'audit et de compilation
scripts/             téléchargement des ressources, empaquetage, installation
test/                tests unitaires du front-end (vitest)
```

---

## Développement

```powershell
pnpm dev            # front-end seul (vite, port 1420)
pnpm tauri dev      # front-end + Rust ensemble
pnpm test           # vitest
pnpm lint           # eslint
npx tsc --noEmit    # vérification des types

cd src-tauri; cargo test --lib    # tests unitaires Rust
```

Il est conseillé de lire [`CONTRIBUTING.md`](CONTRIBUTING.md) avant toute modification.

---

## Limites connues

- **Windows uniquement.** Une partie du code de la version tablette Android reste dans le dépôt (`src-tauri/android-keystore/` et le patch `vendor/wry/`),
  mais aucun installeur n'est produit et la compilation n'est pas garantie.
- L'extraction du texte lors de la capture repose sur UI Automation : **cela ne fonctionne pas avec les applications Electron ni avec certains jeux** (repli sur l'OCR).
- La disposition du graphe ralentit nettement au-delà d'environ 800 nœuds.

---

## Remerciements

- [TAURI](https://tauri.app/) — l'enveloppe et l'IPC
- [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) — base du modèle d'embedding
- [ONNX Runtime](https://onnxruntime.ai/) — inférence locale

---

## Contact

- Bogues / suggestions de fonctionnalités : ouvrez une [issue](https://github.com/Y-ian-0729/kmp/issues)
- Failles de sécurité : **n'ouvrez pas** d'issue publique, voir [SECURITY.md](SECURITY.md)
- Licence commerciale : moyizhongchuang@outlook.com
