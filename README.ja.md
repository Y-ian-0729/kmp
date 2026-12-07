[中文](README.md) · [English](README.en.md) · **日本語** · [한국어](README.ko.md) · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Français](README.fr.md)

# KMP · わからないところをクリック

> 画面上でわからない部分を範囲選択すると、代わりに読み解き、その知識をあなた自身のカードとして蓄積します。

KMP は **Windows デスクトップ向けの個人学習アシスタント**です。画面上の任意の領域 —— スライド、PDF、IDE 内のコード、英語の一文、図表 —— を範囲選択すると、
その領域の中身（スクリーンショット OCR / アクセシビリティツリー / クリップボード）を取得し、大規模モデルによるストリーミング解説に渡します。
さらに解説結果を構造化した「カード」として Obsidian の保管庫（Vault）に書き込み、カード同士の関連グラフを自動で構築します。

**これは高速な検索ボックスではありません。** この製品の核心は、**学んだ知識は他人のサーバーではなく、自分のファイルに残るべきだ**という考え方にあります。
カードはプレーンな Markdown、Vault はあなた自身のフォルダです。いつでも任意のエディタで開け、任意のツールでバックアップできます。

> ⚠️ **ライセンスについて**：本プロジェクトは **source-available（ソース公開）** であり、
> [PolyForm Noncommercial 1.0.0](LICENSE) を採用しています —— 個人利用・改変・配布は許可されますが、**商用利用は一切禁止**です。
> OSI の定義する「オープンソースソフトウェア」ではありません。詳しくは [ライセンス](#ライセンス) の節を参照してください。

---

## インターフェース

| メイン画面 · チャット | メイン画面 · 空の状態 |
|---|---|
| ![メイン画面](docs/screenshots/chat.png) | ![空の状態](docs/screenshots/empty.png) |

| リーダー · ダーク | リーダー · 画像への注釈 |
|---|---|
| ![リーダー（ダーク）](docs/screenshots/reader-dark.png) | ![画像への注釈](docs/screenshots/reader-img-handles.png) |

---

## 具体的に何をするのか

```
範囲選択  →  コンテキスト取得  →  LLM ストリーミング解説  →  カード化  →  Vault  →  グラフ
   ↑                                                                                     ↓
   └─────────────────────────  カードが次回の解説検索を助ける  ←─────────────────────────┘
```

1. **範囲選択**：グローバルホットキーで呼び出し、ドラッグで枠を引くだけです。3 つのモード（矩形 / 段落 / 要素）があり、蛍光ペンとドラッグ中のリアルタイムプレビューに対応します。
2. **コンテキスト取得**：まず UI オートメーションツリーを読んで**実際のテキスト**を取得します（OCR より正確で、コストもかかりません）。取得できない場合のみスクリーンショット + PaddleOCR にフォールバックし、
   それも駄目ならクリップボードを使います。3 つの取得元は信頼性の高い順に切り替わり、**どれを使ったかは毎回表示されます**。
3. **解説**：SSE によるストリーミング出力で、1 文字ずつ表示され、いつでも中断できます。
4. **カード**：解説の終了後、カード仕様に沿って構造化します —— タイトル / 一文での結論 / 箇条書きの展開 / コードブロック / 関連語。
   なぜこの構造なのか、各節を何文字書くべきかは [`docs/card-spec/`](docs/card-spec/) を参照してください。
5. **保存**：指定した Obsidian Vault に直接書き込みます（プレーンな Markdown + frontmatter）。ファイル名が衝突した場合は自動で重複を回避します。
6. **グラフ**：カードのキーワードと科目タグからノードとエッジを生成し、ノードをクリックすればそのカード自体に戻れます。

そのほか、内蔵リーダー（PDF / EPUB / DOCX / PPTX / Markdown。注釈・見開き・ズームに対応）、
学習エリア（間隔反復・進捗・ブックマーク）、エクスポート（Anki / Markdown / 画像）も備えています。

---

## ライセンス

**コード**：PolyForm Noncommercial 1.0.0（[LICENSE](LICENSE) を参照）

- ✅ 個人の学習・研究・実験・趣味のプロジェクト —— 自由に使え、自由に改変でき、自由に配布できます
- ✅ 学校・非営利団体・政府機関などの非営利利用
- ❌ **あらゆる商用利用**（社内の本番環境での利用、SaaS 化、商用製品への同梱、有償サポートの提供を含む）
- ❌ 商用利用には個別の許諾が必要です —— issue で作者に連絡してください

**データとモデル**：埋め込みモデルは **MIT** で配布され、コードのライセンスとは**互いにカバーしません**。
完全な一覧は [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) を参照してください。

---

## クイックスタート

### 動作環境

| 依存関係 | バージョン | 説明 |
|---|---|---|
| Windows | 10 1809+ / 11 | 現時点では Windows のみ対応（UI Automation、画面キャプチャ、グローバルホットキーに依存） |
| Node.js | ≥ 20 | 依存関係は pnpm で管理 |
| pnpm | 11.x | `corepack enable` で導入できます |
| Rust | ≥ 1.77 | `rustup` で stable ツールチェーンを導入。MSVC build tools が必要 |
| .NET SDK | 8.0 | 「範囲選択プローブ」のパッケージング時のみ必要（`KmpProbe`）。日常の開発では省略できます |

### ビルド

```powershell
git clone <this-repo> kmp
cd kmp

# 1) フロントエンドの依存関係（注意：xlsx は SheetJS 公式 CDN からインストールするため、cdn.sheetjs.com へのアクセスが必要）
pnpm install

# 2) ランタイムリソースの取得（埋め込みモデル / ONNX ランタイム、合計約 40 MB）
#    これらのファイルは git に含まれないため、Release の添付ファイルからダウンロードします
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

# 3) 開発実行
pnpm tauri dev

# 4) インストーラのビルド（msi / nsis、成果物は src-tauri/target/release/bundle/ に出力）
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

> **リソースファイルが欠けているとどうなるか？** 意味的類似度などの機能は**通知なく無効化**され、それ以外の機能は通常どおり動作します。
> アプリはクラッシュしませんが、一部の機能は失われます —— そのため手順 2 を飛ばさないでください。
> `scripts/build-release.ps1` はパッケージング前にこの 2 つのファイルを検証し、欠けていればビルドを拒否します。

`start-kmp.cmd` を直接使うこともできます。依存関係のインストール、フロントエンドのビルド、Rust のインクリメンタルコンパイル、今回のビルドの commit の表示を行い、そのあとビルドされたバイナリを起動します。

### API キーの設定

初回起動後に **設定 → 判定モデル / 検索サービス** を開きます：

- **判定モデル**（範囲選択後に画像を読んで解説するモデル）：DeepSeek、OpenAI 互換エンドポイントなど
- **検索サービス**（Web 検索でコンテキストを補完）：Bocha など

キーはローカルに保存され、Windows では DPAPI で暗号化してからディスクに書き込まれます。ログや設定ファイルに平文で書き出されることは**ありません**。

---

## 技術スタック

| 層 | 採用技術 | 理由 |
|---|---|---|
| シェル | Tauri 2 | インストーラは約 10 MB で、Chromium を同梱せずに済む |
| バックエンド | Rust | Win32（UI Automation / ホットキー / 画面キャプチャ）を直接呼ぶ必要があり、低遅延なストリーミングも求められる |
| フロントエンド | 素の TypeScript + Vite | フレームワークなし。画面の状態は複雑だが描画経路は単純で、フレームワークの利点がデバッグコストに見合わない |
| データ | SQLite | カードのインデックスと学習進捗。単一ファイルで、バックアップでき、サーバー不要 |
| カード保存 | プレーンな Markdown ファイル | ユーザーはいつでも離れられる。これは実装の詳細ではなく製品の約束 |

アーキテクチャの詳細は [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) を参照してください。

---

## ディレクトリ構成

```
src/                 フロントエンド（素の TS）
  app/               メイン画面、リーダー、グラフ、学習エリア
  lab/               コンポーネントの試作環境（ビルド成果物には含まれない）
  selftest/          フロントエンドの自己診断スクリプト
  styles.css         グローバルスタイルとデザイントークン
  assets/            アイコンと静的リソース
src-tauri/           Rust バックエンド
  src/               コマンド層（#[tauri::command]）と各機能モジュール
  judge/             独立した crate：採点 / 品質評価ツール
  vendor/wry/        wry の Android マルチ webview パッチ（[patch.crates-io]）
  android-keystore/  Android 側の DPAPI 相当の実装（保持のみ、配布なし）
  resources/         ランタイムリソース（大きなファイルはリポジトリに含めない。上記参照）
KmpProbe/            C# 製の範囲選択プローブ（UI オートメーションツリーを取得）
docs/                アーキテクチャ、カード仕様、スクリーンショット
  ARCHITECTURE.md    現状の記述。コードを変更する前に読むこと
  BUILD.md           ソースからのビルド手順と注意点
  card-spec/         カードの構造仕様
tools/               監査とビルドのスクリプト
scripts/             リソースのダウンロード、パッケージング、インストールのスクリプト
test/                フロントエンドのユニットテスト（vitest）
```

---

## 開発

```powershell
pnpm dev            # フロントエンドのみ（vite、ポート 1420）
pnpm tauri dev      # フロントエンドと Rust を同時に実行
pnpm test           # vitest
pnpm lint           # eslint
npx tsc --noEmit    # 型チェック

cd src-tauri; cargo test --lib    # Rust のユニットテスト
```

変更を加える前に [`CONTRIBUTING.md`](CONTRIBUTING.md) を読むことをおすすめします。

---

## 既知の制限

- **Windows のみです。** Android タブレット向けのコードの一部はリポジトリに残っています（`src-tauri/android-keystore/` と `vendor/wry/` のパッチ）が、
  インストーラは提供せず、ビルドできることも保証しません。
- 範囲選択によるテキスト取得は UI Automation に依存するため、**Electron アプリと一部のゲームでは機能しません**（OCR にフォールバックします）。
- グラフのレイアウトはノードが約 800 個を超えると明らかに重くなります。

---

## 謝辞

- [TAURI](https://tauri.app/) —— シェルと IPC
- [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) —— 埋め込みモデルの基盤
- [ONNX Runtime](https://onnxruntime.ai/) —— ローカル推論

---

## 連絡先

- バグ / 機能提案：[Issue](https://github.com/Y-ian-0729/kmp/issues) を作成してください
- セキュリティ問題：公開 issue を**作成しないでください**。[SECURITY.md](SECURITY.md) を参照
- 商用ライセンス：moyizhongchuang@outlook.com
