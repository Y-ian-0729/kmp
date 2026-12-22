[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · **한국어** · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Français](README.fr.md)

# KMP · 막히는 곳을 클릭하세요

Windows 화면에서 이해하기 어려운 수식이나 코드, 문단을 드래그해 선택하면 AI가 화면 내용을 바탕으로 설명해 줍니다. 다시 보고 싶은 답변은 Markdown 카드로 저장하세요. 나중에 카드에서 책의 해당 페이지로 돌아가거나 지식 그래프에서 관련 개념을 살펴볼 수 있습니다.

**[Windows 버전 다운로드](https://github.com/Y-ian-0729/kmp/releases/latest)** · [v0.3.4 업데이트 안내](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.4) · [문제 신고](https://github.com/Y-ian-0729/kmp/issues)

> **업데이트하기 전에** 기존에 사용하던 보관함이 선택되어 있는지 확인하세요. KMP를 완전히 종료한 다음 보관함 폴더 전체와 앱 데이터 폴더(기본 경로 `%LOCALAPPDATA%\kmp`)를 백업하세요. v0.3.4를 처음 실행할 때 기존 기록이 당시 설정된 보관함에 연결됩니다.

## 시작하기

1. **설치하기.** Windows 10 버전 1809 이상 또는 Windows 11에서 [릴리스 페이지](https://github.com/Y-ian-0729/kmp/releases/latest)를 열고 이름이 `x64-setup.exe`로 끝나는 설치 파일을 받으세요. 여러 PC에 일괄 배포할 때는 `.msi` 파일을 선택할 수 있습니다.
2. **질문 서비스 설정하기.** ‘설정’을 열고 ‘질문과 이미지’에서 서비스와 모델을 선택한 뒤 ‘서비스 키’에 해당 API 키를 입력하세요. 도표에 대한 설명을 들으려면 이미지를 지원하는 모델을 선택하세요. 웹 검색은 선택 사항입니다.
3. **문제 하나를 선택해 보기.** ‘대화’에서 ‘영역 설명’과 ‘선택 시작’을 차례로 누르고 10초 안에 드래그를 시작하세요. 마우스 버튼을 놓으면 선택 영역이 전송됩니다. 기본 단축키 `Alt+1`을 누른 채 드래그해도 됩니다. 이때는 단축키에서 손을 떼면 전송됩니다. `Esc` 키로 취소할 수 있습니다.
4. **카드로 남기기.** 설명을 저장한 뒤 ‘저장됨 · 카드 보기’를 누르세요. 복습할 때는 ‘자가 테스트’를 눌러 먼저 자신의 답을 적고, 원래 설명을 펼쳐 비교해 보세요.

## 질문부터 복습까지

| 하고 싶은 일 | 사용 방법 |
| --- | --- |
| 이어서 질문하기 | 작은 창에서 인용할 내용을 선택해 대화창으로 가져온 뒤 편집해서 전송하세요. 답변 생성을 중지하거나 다시 시도할 수 있습니다. 다른 화면으로 이동해도 현재 세션의 초안은 유지됩니다. |
| 카드 찾기 | 제목, 키워드, 결론으로 원하는 카드를 찾아보세요. 수정한 카드를 닫을 때는 ‘계속 편집’, ‘저장하고 나가기’, ‘변경 취소’ 중에서 선택할 수 있습니다. |
| 지식 그래프 살펴보기 | 점에 마우스를 올리면 직접 연결된 점이 강조되고, 클릭하면 카드가 열립니다. 빈 곳을 드래그해 화면을 이동하고 휠로 확대하거나 축소하세요. 카드를 닫거나 빈 곳을 클릭하거나 `Esc` 키를 누르면 강조 표시가 사라집니다. |
| 학습 자료 읽고 메모하기 | 학습 공간에 PDF, EPUB, DOCX, PPTX 또는 Markdown 파일을 가져오세요. 읽으면서 책갈피와 주석을 추가하고 다음에 읽던 곳부터 이어서 볼 수 있습니다. |
| 책의 원래 페이지로 돌아가기 | 출처가 기록된 카드에는 ‘원문으로’가 표시됩니다. 해당 페이지를 잠시 확인해도 독서 진도는 그대로입니다. 직접 페이지를 넘기거나 그곳에서 이어 읽을 때만 진도가 바뀝니다. |
| 단어 복습하기 | 언어 학습 모드에서 단어를 저장하세요. 복습일이 되면 뜻을 떠올리고 카드를 뒤집은 뒤 스스로 점수를 매기세요. 같은 단어를 다시 저장해도 학습 진도는 유지됩니다. |

다른 화면의 카드에서 그래프로 이동했다면 `Esc` 키로 원래 카드에 돌아갈 수 있습니다. 그래프에서 다른 카드를 열어 둔 경우에는 먼저 `Esc` 키를 한 번 눌러 그 카드를 닫으세요. 카드 자가 테스트는 자신의 답을 원래 설명과 비교하는 기능입니다. 자동으로 점수를 매기거나 단어 복습일을 변경하지 않습니다.

## 화면 미리 보기

| 카드 | 지식 그래프 |
| --- | --- |
| ![학습 주제별로 카드 살펴보기](docs/design/kmp-ui-live/cards.png) | ![카드 간 연결 확인하기](docs/design/kmp-ui-live/graph.png) |
| **학습 공간** | **리더** |
| ![독서 진도에 따라 책장 정리하기](docs/design/kmp-ui-live/study.png) | ![카드에서 원본 자료의 해당 페이지로 돌아가기](docs/design/kmp-ui-live/reader.png) |

화면에는 예시 자료를 사용했습니다. [대화창](docs/design/kmp-ui-live/chat.png), [영역 설명 창](docs/design/kmp-ui-live/panel-answer.png), [그 밖의 사용 화면](docs/design/KMP-正式应用优化与验收.md)도 살펴보세요. [디자인 데모](docs/design/KMP-UI-Demo.html)는 다운로드한 뒤 브라우저에서 열 수 있습니다. 데모에 나온 기능 중 일부는 아직 개발 중입니다.

## 파일과 개인정보

- **카드는 내 PC에 저장됩니다.** 설정에서 보관함 폴더를 선택하세요. 저장 위치를 변경하면 앱을 다시 시작할 때 적용되며, 각 폴더의 기록은 별도로 관리됩니다. 카드는 Obsidian이나 일반 텍스트 편집기로 열 수 있습니다. 백업할 때는 보관함 폴더 전체를 복사하세요.
- **질문할 때 내용이 전송됩니다.** 온라인 서비스를 사용하면 질문, 선택한 텍스트 또는 화면 캡처, 관련 맥락이 선택한 서비스 제공업체에 전송될 수 있습니다. 비밀번호, API 키 등 민감한 정보는 포함하지 마세요. 서비스에 따라 요금이 부과될 수 있습니다.
- **이미지 판독, 로컬 문자 인식, 웹 검색은 각각 설정할 수 있습니다.** 기본적으로 이미지 판독은 켜져 있고 로컬 문자 인식과 웹 검색은 꺼져 있습니다. 앱에서 선택한 텍스트의 위치를 확인할 수 없다면 로컬 문자 인식을 켜 보세요. 웹 검색을 켜면 검색어가 검색 서비스 제공업체에 전송됩니다. 짧은 질문은 문장 전체가 전송될 수 있습니다.

## 소스 코드에서 실행하기

Windows x64, Node.js 22 또는 24, pnpm 11, Rust 안정 버전과 MSVC C++ 빌드 도구를 권장합니다. 영역 선택 도우미를 패키지에 포함하려면 .NET 8 SDK도 필요합니다. 의존성을 설치하려면 `cdn.sheetjs.com`에 접속할 수 있어야 합니다.

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp
pnpm install --frozen-lockfile
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1 -Tag v0.3.1
pnpm tauri dev
```

`-Tag v0.3.1`은 [모델과 런타임을 다운로드할 위치](https://github.com/Y-ian-0729/kmp/releases/tag/v0.3.1)만 지정합니다. 소스 코드는 `main` 브랜치에 그대로 있습니다. 두 파일 중 하나라도 없으면 ‘유사 연결선’ 등의 기능이 제한되고 패키지 생성 스크립트가 중단됩니다. 설치 파일을 사용하는 경우에는 따로 다운로드할 필요가 없습니다.

### 검사 및 설치 파일 만들기

```powershell
pnpm typecheck
pnpm lint
pnpm test
pnpm audit:readme
cargo test --manifest-path src-tauri/Cargo.toml --lib
cargo test --manifest-path src-tauri/judge/Cargo.toml
pnpm build:bundle
```

설치 파일은 `src-tauri/target/release/bundle/`에 생성됩니다. 자세한 내용은 [빌드 안내](docs/BUILD.md)와 [기여 가이드](CONTRIBUTING.md)를 참고하세요.

### 프로젝트 구조

| 경로 | 내용 |
| --- | --- |
| `src/` | TypeScript와 Vite로 만든 기본 창, 영역 설명 창, 그래프, 리더 |
| `src-tauri/` | Tauri 2와 Rust로 구현한 데스크톱 기능, SQLite 색인 및 학습 기록 |
| `KmpProbe/` | Windows에서 선택 영역의 텍스트를 가져오는 도우미 |
| `test/`, `tools/`, `scripts/` | 자동 테스트, 검사 도구, 빌드 스크립트 |

자세한 내용은 [아키텍처 문서](docs/ARCHITECTURE.md)와 [카드 작성 규격](docs/card-spec/)을 참고하세요. 현재는 Windows 버전만 배포합니다. 그래프에 점이 많으면 동작이 느려질 수 있습니다. 내장 유사도 모델이 지원하는 중국어 이외의 어휘는 제한적입니다.

## 라이선스 및 문의

소스 코드는 [PolyForm Noncommercial 1.0.0](LICENSE)에 따라 공개하며 비상업적 용도로만 사용할 수 있습니다. 상업용 라이선스는 [moyizhongchuang@outlook.com](mailto:moyizhongchuang@outlook.com)으로 문의하세요. [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) 기반 모델의 가중치는 MIT 라이선스로 배포합니다. [ONNX Runtime](https://onnxruntime.ai/) 등 의존성의 라이선스는 [제3자 고지 사항](THIRD-PARTY-NOTICES.md)을 참고하세요.

기능 제안이나 오류 신고는 [Issue](https://github.com/Y-ian-0729/kmp/issues)에 남겨 주세요. 보안 문제는 [보안 신고 안내](SECURITY.md)에 따라 비공개로 알려 주세요.
