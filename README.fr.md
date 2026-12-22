[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · **Français**

# KMP · Cliquez là où vous bloquez

Sous Windows, encadrez une formule, un extrait de code ou un passage à l’écran pour que l’IA vous l’explique. Enregistrez les réponses utiles sous forme de fiches Markdown. Vous pourrez ensuite retrouver la page d’origine du livre ou explorer les notions associées dans le graphe de connaissances.

**[Télécharger pour Windows](https://github.com/Y-ian-0729/kmp/releases/latest)** · [Nouveautés de la v0.3.4](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.4) · [Signaler un problème](https://github.com/Y-ian-0729/kmp/issues)

> **Avant la mise à jour**, vérifiez que votre coffre habituel est sélectionné. Quittez complètement KMP et sauvegardez le dossier du coffre en entier ainsi que le dossier des données de l’application (`%LOCALAPPDATA%\kmp` par défaut). Au premier lancement de la v0.3.4, KMP associe votre historique au coffre configuré à ce moment-là.

## Prise en main

1. **Installez KMP.** Sous Windows 10 (version 1809 ou ultérieure) ou Windows 11, téléchargez le fichier dont le nom se termine par `x64-setup.exe` sur la [page des versions](https://github.com/Y-ian-0729/kmp/releases/latest). Le fichier `.msi` convient au déploiement centralisé.
2. **Configurez le service d’IA.** Ouvrez « Réglages », choisissez le service et le modèle dans « Questions et images », puis saisissez la clé API correspondante dans « Clés de service ». Pour les graphiques, choisissez un modèle capable de lire les images. La recherche sur le Web est facultative.
3. **Sélectionnez un exercice.** Dans « Discussion », cliquez sur « Expliquer une zone », puis sur « Sélectionner ». Commencez à tracer un cadre dans les 10 secondes. Relâchez le bouton de la souris pour envoyer la sélection. Vous pouvez aussi maintenir le raccourci par défaut `Alt+1` pendant le tracé, puis relâcher les touches pour envoyer la sélection. Appuyez sur `Esc` pour annuler.
4. **Créez une fiche.** Enregistrez l’explication, puis cliquez sur « Enregistrée · Voir la fiche ». Pour réviser, cliquez sur « Me tester », écrivez d’abord votre réponse, puis affichez l’explication pour la comparer à la vôtre.

## De la question aux révisions

| Objectif | Marche à suivre |
| --- | --- |
| Poser une autre question | Dans la petite fenêtre, sélectionnez le passage à citer et insérez-le dans la discussion principale. Modifiez le message avant de l’envoyer. Vous pouvez interrompre une réponse et la relancer. Votre brouillon reste disponible quand vous changez de page au cours de la session. |
| Retrouver une fiche | Filtrez les fiches par titre, mot-clé ou conclusion. Avant de quitter une fiche modifiée, vous pouvez poursuivre la rédaction, enregistrer ou abandonner les modifications. |
| Explorer le graphe de connaissances | Survolez un nœud pour voir ses liens directs. Cliquez dessus pour ouvrir la fiche. Faites glisser le fond pour déplacer le graphe et utilisez la molette pour zoomer. Pour retirer la surbrillance, fermez la fiche, cliquez dans un espace vide ou appuyez sur `Esc`. |
| Lire et annoter des documents | Importez des fichiers PDF, EPUB, DOCX, PPTX ou Markdown dans votre espace d’étude. Ajoutez des signets et des annotations, puis reprenez votre lecture là où vous en étiez. |
| Revenir à la page du livre | Le bouton « Voir la source » apparaît si la fiche indique une page d’origine. Un aperçu ne modifie pas votre progression. Celle-ci change quand vous tournez la page ou reprenez la lecture. |
| Réviser le vocabulaire | Enregistrez les mots en mode « Apprendre ». À la date de révision, essayez de retrouver le sens du mot, retournez la fiche et évaluez votre réponse. Enregistrer à nouveau un mot préserve votre progression. |

Si vous ouvrez le graphe depuis une fiche sur une autre page, appuyez sur `Esc` pour revenir à cette fiche. Si une autre fiche est ouverte dans le graphe, fermez-la d’abord avec `Esc`. L’autotest sert à comparer votre réponse à l’explication. KMP ne donne pas de note et ne modifie pas les dates de révision du vocabulaire.

## Aperçu de l’interface

| Fiches | Graphe de connaissances |
| --- | --- |
| ![Parcourir les fiches par notion](docs/design/kmp-ui-live/cards.png) | ![Examiner les liens entre les fiches](docs/design/kmp-ui-live/graph.png) |
| **Espace étude** | **Lecture** |
| ![Classer les livres selon la progression de lecture](docs/design/kmp-ui-live/study.png) | ![Retrouver la page d’origine depuis une fiche](docs/design/kmp-ui-live/reader.png) |

Les captures utilisent des données fictives. Découvrez aussi la [discussion principale](docs/design/kmp-ui-live/chat.png), la [fenêtre d’explication d’une sélection](docs/design/kmp-ui-live/panel-answer.png) et [d’autres captures en situation](docs/design/KMP-正式应用优化与验收.md). Vous pouvez télécharger la [maquette interactive](docs/design/KMP-UI-Demo.html) et l’ouvrir dans un navigateur. Certaines fonctions présentées sont encore en développement.

## Fichiers et confidentialité

- **Vos fiches restent sur votre ordinateur.** Choisissez le dossier du coffre dans les réglages. Un changement de dossier prend effet au redémarrage. Chaque coffre conserve ses propres données. Ouvrez vos fiches avec Obsidian ou un éditeur de texte. Pour les sauvegarder, copiez tout le dossier du coffre.
- **Poser une question entraîne l’envoi de contenu.** Si vous utilisez un service en ligne, le fournisseur choisi peut recevoir votre question, le texte sélectionné ou une capture d’écran ainsi que des éléments de contexte. Évitez d’inclure des mots de passe, des clés ou d’autres données sensibles. Le service peut être payant.
- **La lecture des images, la reconnaissance locale de texte et la recherche sur le Web se règlent séparément.** Par défaut, seule la lecture des images est activée. Activez la reconnaissance locale si une application ne peut pas indiquer la position du texte sélectionné. Si vous activez la recherche, le moteur reçoit les termes de la requête et parfois l’intégralité des questions courtes.

## Lancer KMP à partir du code source

Nous recommandons Windows x64, Node.js 22 ou 24, pnpm 11, la version stable de Rust et les outils de compilation C++ de MSVC. La création du programme auxiliaire de sélection nécessite également le SDK .NET 8. L’installation des dépendances requiert un accès à `cdn.sheetjs.com`.

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp
pnpm install --frozen-lockfile
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -Tag v0.3.1
pnpm tauri dev
```

L’option `-Tag v0.3.1` précise uniquement [où télécharger le modèle et la bibliothèque d’exécution](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.1). Le code reste sur la branche `main`. Sans ces deux fichiers, certaines fonctions comme les liens de similarité sont limitées et le script de création des programmes d’installation s’arrête. Si vous avez utilisé un programme d’installation, ces fichiers sont déjà inclus.

### Vérifications et création des programmes d’installation

```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm audit:readme
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo test --manifest-path src-tauri/judge/Cargo.toml
pnpm build:bundle
```

Les programmes d’installation sont générés dans `src-tauri/target/release/bundle/`. Consultez le [guide de compilation](docs/BUILD.md) et le [guide de contribution](CONTRIBUTING.md).

### Organisation du projet

| Chemin | Contenu |
| --- | --- |
| `src/` | Fenêtre principale, fenêtre de sélection, graphe et lecteur avec TypeScript et Vite |
| `src-tauri/` | Tauri 2, fonctions de bureau en Rust, index SQLite et suivi des apprentissages |
| `KmpProbe/` | Outil auxiliaire pour extraire le texte de la zone sélectionnée sous Windows |
| `test/`, `tools/`, `scripts/` | Tests automatisés, outils de vérification et scripts de compilation |

Pour en savoir plus, consultez la [présentation de l’architecture](docs/ARCHITECTURE.md) et les [spécifications des fiches](docs/card-spec/). Seule la version Windows est distribuée actuellement. Un grand nombre de nœuds peut ralentir le graphe. Le modèle de similarité intégré couvre peu de vocabulaire dans les langues autres que le chinois.

## Licence et contact

Le code source est disponible sous licence [PolyForm Noncommercial 1.0.0](LICENSE) pour un usage non commercial. Pour une licence commerciale, écrivez à [moyizhongchuang@outlook.com](mailto:moyizhongchuang@outlook.com). Les poids du modèle dérivé de [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) sont distribués sous licence MIT. Pour les licences d’[ONNX Runtime](https://onnxruntime.ai/) et des autres dépendances, consultez les [mentions relatives aux composants tiers](THIRD-PARTY-NOTICES.md).

Pour suggérer une amélioration ou signaler un problème, ouvrez une [issue](https://github.com/Y-ian-0729/kmp/issues). Signalez les failles de sécurité en privé en suivant les [consignes de sécurité](SECURITY.md).
