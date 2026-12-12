[中文](README.md) · [English](README.en.md) · [日本語](README.ja.md) · **한국어** · [ไทย](README.th.md) · [Deutsch](README.de.md) · [Español](README.es.md) · [Français](README.fr.md)

# KMP · 막히는 곳을 클릭하세요

> 화면에서 이해되지 않는 부분을 캡처하면, 대신 읽어 주고 그 지식을 당신만의 카드 보관함으로 쌓아 둡니다.

KMP는 **Windows 데스크톱 개인 학습 도우미**입니다. 화면에서 원하는 영역 —— 강의 자료, PDF, IDE의 코드, 영어 문단, 도표 —— 을 캡처하면,
그 영역의 내용(스크린샷 OCR / 접근성 트리 / 클립보드)을 가져와 대규모 언어 모델이 스트리밍으로 설명하고,
그 설명을 구조화된 “인지 카드”로 정리해 당신의 Obsidian 보관함에 기록하며, 카드 사이의 연관 그래프를 자동으로 만듭니다.

**더 빠른 검색창이 아닙니다.** 이 제품의 핵심 가설은 이것입니다. **배운 지식은 남의 서버가 아니라 자기 파일에 남아야 한다.**
카드는 순수 Markdown이고, Vault는 당신의 폴더입니다. 언제든 어떤 편집기로도 열고, 어떤 도구로도 백업할 수 있습니다.

> ⚠️ **라이선스 안내**: 이 프로젝트는 **source-available(소스 공개)** 이며
> [PolyForm Noncommercial 1.0.0](LICENSE) 을 따릅니다. 개인 사용·수정·배포는 허용되지만 **상업적 이용은 금지**됩니다.
> OSI가 정의하는 “오픈 소스 소프트웨어”는 아닙니다. 자세한 내용은 [라이선스](#라이선스) 절을 참고하세요.

---

## 화면

| 메인 화면 · 대화 | 메인 화면 · 빈 상태 |
|---|---|
| ![메인 화면](docs/screenshots/chat.png) | ![빈 상태](docs/screenshots/empty.png) |

| 리더 · 다크 | 리더 · 이미지 주석 |
|---|---|
| ![리더 다크](docs/screenshots/reader-dark.png) | ![이미지 주석](docs/screenshots/reader-img-handles.png) |

---

## 실제로 하는 일

```
 화면 캡처  →  컨텍스트 수집  →  LLM 스트리밍 설명  →  카드 작성  →  Vault  →  그래프
   ↑                                                                                ↓
   └───────────────────────  카드가 다음 설명의 검색을 보강  ←──────────────────────┘
```

1. **캡처**: 전역 단축키로 호출하고, 상자만 끌면 됩니다. 세 가지 모드(사각형 / 문단 / 요소)를 지원하며, 형광펜과 드래그 중 실시간 미리보기를 제공합니다.
2. **컨텍스트 수집**: UI 자동화 트리를 먼저 읽어 **실제 텍스트**를 얻고(OCR보다 정확하고 무료), 얻지 못할 때만 스크린샷 + PaddleOCR로 물러나며,
   그마저 안 되면 클립보드를 씁니다. 세 가지 출처를 신뢰도 순으로 낮춰 가며, **매번 어느 출처를 썼는지 알려 줍니다**.
3. **설명**: SSE 스트리밍 출력으로 글자 단위로 표시되며, 언제든 중단할 수 있습니다.
4. **카드**: 설명이 끝나면 카드 규격에 따라 구조화합니다 —— 제목 / 한 줄 결론 / 항목별 전개 / 코드 블록 / 연관어.
   이 구조를 왜 쓰는지, 각 절에 몇 자를 써야 하는지는 [`docs/card-spec/`](docs/card-spec/)을 참고하세요.
5. **보관함 저장**: 지정한 Obsidian Vault에 그대로 기록하며(순수 Markdown + frontmatter), 파일 이름이 겹치면 자동으로 중복을 제거합니다.
6. **그래프**: 카드의 키워드와 과목 태그에서 노드와 간선이 만들어지고, 노드를 클릭하면 카드 자체로 돌아갑니다.

이 밖에도 내장 리더(PDF / EPUB / DOCX / PPTX / Markdown, 주석·양면 보기·확대 지원),
학습 구역(간격 반복, 진행률, 북마크), 내보내기(Anki / Markdown / 이미지)가 있습니다.

---

## 라이선스

**코드**: PolyForm Noncommercial 1.0.0 ([LICENSE](LICENSE) 참고)

- ✅ 개인 학습, 연구, 실험, 취미 프로젝트 —— 자유롭게 쓰고, 고치고, 배포할 수 있습니다
- ✅ 학교, 비영리 단체, 정부 기관 등 비상업 기관에서의 사용
- ❌ **모든 상업적 용도** (기업 내부 운영 환경 사용, SaaS화, 상업 제품과 함께 배포, 유료 지원 제공 포함)
- ❌ 상업적 이용에는 별도 라이선스가 필요합니다 —— issue를 열어 작성자에게 문의하세요

**데이터와 모델**: 임베딩 모델은 **MIT** 로 배포되며, 코드 라이선스와 **서로를 덮지 않습니다**.
전체 목록은 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)를 참고하세요.

---

## 빠른 시작

### 설치 파일 바로 받기

빌드 환경을 꾸리지 않고 쓰려면 **[Releases → 최신 버전](https://github.com/Y-ian-0729/kmp/releases/latest)** 에서 설치 파일을 받으세요.

| 파일 | 설명 |
|---|---|
| `KMP_0.3.2_x64-setup.exe` | 권장. 더블클릭으로 설치되며 사용자 단위로 들어가 관리자 권한이 필요 없습니다 |
| `KMP_0.3.2_x64_en-US.msi` | MSI 배포 / 그룹 정책 / 자동 설치용 |

소스에서 빌드하는 방법은 아래에 있습니다.

### 환경 요구 사항

| 의존성 | 버전 | 설명 |
|---|---|---|
| Windows | 10 1809+ / 11 | 현재 Windows만 지원합니다 (UI Automation, 화면 캡처, 전역 단축키에 의존) |
| Node.js | ≥ 20 | pnpm으로 의존성 관리 |
| pnpm | 11.x | `corepack enable` 이면 충분합니다 |
| Rust | ≥ 1.77 | `rustup`으로 stable 툴체인 설치, MSVC build tools 필요 |
| .NET SDK | 8.0 | “캡처 프로브” 패키징에만 필요하며(`KmpProbe`), 일상 개발에서는 건너뛰어도 됩니다 |

### 빌드

```powershell
git clone https://github.com/Y-ian-0729/kmp.git
cd kmp

# 1) 프런트엔드 의존성 (참고: xlsx는 SheetJS 공식 CDN에서 설치하므로 cdn.sheetjs.com에 접근할 수 있어야 합니다)
pnpm install

# 2) 런타임 리소스 내려받기 (임베딩 모델 / ONNX 런타임, 합계 약 40 MB)
#    이 파일들은 git에 들어가지 않으며 Release 첨부에서 내려받습니다
powershell -ExecutionPolicy Bypass -File scripts/fetch-resources.ps1

# 3) 개발 실행
pnpm tauri dev

# 4) 설치 패키지 빌드 (msi / nsis, 산출물은 src-tauri/target/release/bundle/)
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

> **리소스 파일이 없으면 어떻게 되나요?** 의미 유사도 같은 기능이 **조용히 꺼지고**, 나머지 기능은 평소대로 동작합니다.
> 앱이 죽지는 않지만 일부 기능이 빠집니다 —— 그러니 2단계를 건너뛰지 마세요.
> `scripts/build-release.ps1` 은 패키징 전에 이 두 파일을 검사하고, 없으면 빌드를 거부합니다.

바로 `start-kmp.cmd` 를 써도 됩니다. 의존성을 설치하고, 프런트엔드를 빌드하고, Rust를 증분 컴파일하고, 이번 빌드의 commit을 출력한 뒤, 방금 빌드된 바이너리를 실행합니다.

### API Key 설정

처음 실행한 뒤 **설정 → 판독 모델 / 검색 서비스** 로 들어갑니다:

- **판독 모델** (캡처 후 누가 이미지를 보고 설명하는가): DeepSeek, OpenAI 호환 엔드포인트 등
- **검색 서비스** (웹 검색으로 컨텍스트 보강): Bocha 등

Key는 로컬에 저장되며, Windows에서는 DPAPI로 암호화한 뒤에 디스크에 기록됩니다. 어떤 로그나 설정 파일에도 평문으로 **기록되지 않습니다**.

---

## 기술 스택

| 계층 | 선택 | 이유 |
|---|---|---|
| 셸 | Tauri 2 | 설치 패키지 ~10 MB, Chromium을 통째로 안고 가지 않아도 됩니다 |
| 백엔드 | Rust | Win32를 직접 호출해야 하고(UI Automation / 단축키 / 화면 캡처), 저지연 스트리밍이 필요합니다 |
| 프런트엔드 | 순수 TypeScript + Vite | 프레임워크 없음. 화면 상태는 복잡하지만 렌더링 경로는 단순해서, 프레임워크의 이득이 디버깅 비용을 넘지 않습니다 |
| 데이터 | SQLite | 카드 색인, 학습 진행률. 단일 파일이고 백업이 쉬우며 서버가 필요 없습니다 |
| 카드 저장 | 순수 Markdown 파일 | 사용자는 언제든 떠날 수 있습니다. 이는 제품의 약속이지 구현 세부 사항이 아닙니다 |

아키텍처 세부 사항은 [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md)를 참고하세요.

---

## 디렉터리 구조

```
src/                 프런트엔드(순수 TS)
  app/               메인 화면, 리더, 그래프, 학습 구역
  lab/               컴포넌트 실험대(패키지 산출물에 포함되지 않음)
  selftest/          프런트엔드 자체 점검 스크립트
  styles.css         전역 스타일과 디자인 토큰
  assets/            아이콘과 정적 리소스
src-tauri/           Rust 백엔드
  src/               명령 계층(#[tauri::command])과 기능 모듈
  judge/             독립 crate: 채점 / 품질 평가 도구
  vendor/wry/        wry의 Android 다중 webview 패치([patch.crates-io])
  android-keystore/  Android 측 DPAPI 대응 구현(보존, 미배포)
  resources/         런타임 리소스(대용량 파일은 저장소에 없음, 위 참고)
KmpProbe/            C# 캡처 프로브(UI 자동화 트리 수집)
docs/                아키텍처, 카드 규격, 스크린샷
  ARCHITECTURE.md    현재 상태 설명, 코드를 고치기 전에 먼저 읽기
  BUILD.md           소스에서 빌드하는 전체 절차와 함정
  card-spec/         인지 카드의 구조 규격
tools/               감사 및 빌드 스크립트
scripts/             리소스 다운로드, 패키징, 설치 스크립트
test/                프런트엔드 단위 테스트(vitest)
```

---

## 개발

```powershell
pnpm dev            # 프런트엔드만 실행(vite, 포트 1420)
pnpm tauri dev      # 프런트엔드 + Rust 함께 실행
pnpm test           # vitest
pnpm lint           # eslint
npx tsc --noEmit    # 타입 검사

cd src-tauri; cargo test --lib    # Rust 단위 테스트
```

코드를 고치기 전에 [`CONTRIBUTING.md`](CONTRIBUTING.md)를 먼저 읽어 보시길 권합니다.

---

## 알려진 제한

- **Windows 전용입니다.** Android 태블릿 쪽 코드 일부가 저장소에 남아 있지만(`src-tauri/android-keystore/` 와 `vendor/wry/` 패치),
  설치 패키지를 내지 않고 빌드 가능성도 보장하지 않습니다.
- 캡처의 텍스트 추출은 UI Automation에 의존하므로 **Electron 앱과 일부 게임에서는 동작하지 않습니다** (OCR로 대체됩니다).
- 그래프 레이아웃은 노드가 ~800개를 넘으면 눈에 띄게 느려집니다.

---

## 감사의 말

- [TAURI](https://tauri.app/) —— 셸과 IPC
- [BAAI/bge-small-zh-v1.5](https://huggingface.co/BAAI/bge-small-zh-v1.5) —— 임베딩 모델 기반
- [ONNX Runtime](https://onnxruntime.ai/) —— 로컬 추론

---

## 연락처

- 버그 / 기능 제안: [Issue](https://github.com/Y-ian-0729/kmp/issues)를 열어 주세요
- 보안 문제: 공개 issue를 **열지 마세요**. [SECURITY.md](SECURITY.md)를 참고하세요
- 상업적 라이선스: moyizhongchuang@outlook.com
