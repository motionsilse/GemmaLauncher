# Cat Loader 0.1.7 · Rust · Windows x64

[English](#english) · [한국어](#한국어)

## English

This directory contains the native Windows app. See the [user guide](../README.md#english) for downloads, model selection, API addresses and migration from 0.1.6.

### Build and test

Use Windows x64, Rust 1.95 or newer with the `x86_64-pc-windows-msvc` toolchain, Visual Studio C++ Build Tools and the Windows SDK. Run these commands from `native/`.

```powershell
cargo build --release --locked
cargo test --release --locked
cargo clippy --all-targets --locked -- -D warnings
```

The default output is `target\release\cat-loader.exe`. The executable runs without .NET or WebView. GGUF inference uses a Vulkan graphics driver. Cat Loader downloads models and runtimes separately on first use.

### Files and updates

- Settings, downloads and ChatGPT sign-in data live under `%LOCALAPPDATA%\CatLoaderNative`. Use `--data-dir <path>` to run with a separate profile. Stop the previous instance before reusing the same ports.
- Cat Loader reads existing models from older installations and WinGet folders. It leaves those files and manually linked GGUF files in place. On the first selection of a GGUF model in each session, it compares the file hashes at the registered repository paths. This check excludes renamed files, linked local files and ANIS.
- App updates and Vulkan llama.cpp updates are enabled by default. Cat Loader checks for app releases at startup and hourly, then installs pending updates on full exit. When a GGUF model starts, it checks for a stable Vulkan build at most once an hour. If the new engine fails to start the model, it retries with the previous build.
- [build.rs](build.rs) combines [native labels](labels.txt) with the [shared translations](../src/GemmaLauncher.Core/Locales) for 17 languages. Unsupported languages and missing strings fall back to English.

### Verify a build

| Option or tool | What it checks |
|---|---|
| `--licenses` | Opens the embedded notices offline without starting servers. |
| `--render <folder>` | Saves 12 PNGs covering window sizes, languages, tooltips and settings. |
| `--verify-engines <absolute-folder> [--all]` | Use a fresh test folder. This checks the router with an empty account and tests translation and streaming with Translate Gemma 4 Sub E2B and PLaMo 3 Translate 2B. Add `--all` for every built-in GGUF. Missing models can require several GB of downloads. Results go to `report.json`. |
| [measure.ps1](measure.ps1) | Compares first-window response time and idle memory for two executables using `-Baseline` and `-Candidate`. |
| [run-isolated-ui-tests.ps1](../scripts/run-isolated-ui-tests.ps1) | Runs the specified executable on a separate Windows desktop. |

In a local comparison with 0.1.6, the Rust window responded sooner and the app used less memory at idle. Other builds were running during the comparison. The measurements cover the launcher only and exclude model loading and translation speed.

### Package a release

Packaging also requires Python 3, `rustfmt`, `clippy` and `rust-docs`. After changing the compiler or dependencies, build the project, run `python ../scripts/collect-rust-notices.py` from this directory and review the updated `licenses.zip` before packaging.

```powershell
.\package.ps1
```

[package.ps1](package.ps1) checks formatting, Clippy, license notices, tests and the executable version. It writes one EXE to `../dist/<version>-win-x64/` and prints its SHA-256 digest. It stops if the output directory already exists. It does not publish a release.

For each stable tag `v<version>`, upload only `CatLoader-<version>-win-x64.exe`. Keep this exact name for 0.1.6 and all future updates. Verify that the release has one uploaded asset and that GitHub’s SHA-256 matches the build output.

Verify the release download, update, relaunch and license window. The Rust updater validates the repository, filename, size and GitHub SHA-256 digest. It keeps the previous executable as a versioned `.bak` file.

---

## 한국어

이 폴더에는 Windows 네이티브 앱 소스가 있습니다. 다운로드, 모델 선택, API 주소, 0.1.6에서 이전하는 방법은 [사용 안내](../README.md#한국어)를 참고하세요.

### 빌드와 테스트

Windows x64에서 Rust 1.95 이상과 `x86_64-pc-windows-msvc` 도구 체인, Visual Studio C++ 빌드 도구, Windows SDK를 준비하세요. 아래 명령은 `native/` 폴더에서 실행합니다.

```powershell
cargo build --release --locked
cargo test --release --locked
cargo clippy --all-targets --locked -- -D warnings
```

기본 출력 파일은 `target\release\cat-loader.exe`입니다. .NET이나 WebView를 설치할 필요가 없습니다. GGUF 모델을 실행하려면 Vulkan 그래픽 드라이버가 필요합니다. 모델과 엔진은 처음 사용할 때 별도로 받습니다.

### 파일과 업데이트

- 설정, 다운로드, ChatGPT 로그인 정보는 `%LOCALAPPDATA%\CatLoaderNative`에 저장합니다. 별도 환경에서 실행하려면 `--data-dir <경로>`를 사용하세요. 같은 포트를 쓰려면 이전에 실행한 앱을 먼저 종료하세요.
- 기존 설치 폴더와 WinGet 폴더의 모델은 읽기만 합니다. 직접 연결한 GGUF 원본도 유지합니다. 앱을 실행한 뒤 각 GGUF 모델을 처음 선택하면 등록된 저장소의 같은 경로에 있는 파일 해시를 비교합니다. 이름이 바뀐 파일, 직접 연결한 로컬 파일, ANIS는 검사 대상에서 제외합니다.
- 앱과 Vulkan llama.cpp 자동 업데이트는 기본으로 켜져 있습니다. 앱은 시작할 때와 이후 한 시간마다 새 버전을 확인하고 완전히 종료할 때 설치합니다. Vulkan 엔진은 GGUF 모델을 시작할 때 최대 한 시간에 한 번 정식 버전을 확인합니다. 새 엔진으로 모델을 시작하지 못하면 이전 버전으로 다시 시도합니다.
- [build.rs](build.rs)는 [네이티브 UI 문구](labels.txt)와 [공용 번역 파일](../src/GemmaLauncher.Core/Locales)을 합쳐 17개 언어를 지원합니다. 지원하지 않는 언어나 번역이 빠진 문구는 영어로 표시합니다.

### 빌드 확인

| 옵션 또는 도구 | 확인 내용 |
|---|---|
| `--licenses` | 서버를 실행하지 않고 내장 라이선스 고지를 오프라인으로 엽니다. |
| `--render <폴더>` | 창 크기, 언어, 툴팁, 설정 화면을 PNG 12장으로 저장합니다. |
| `--verify-engines <절대경로> [--all]` | 비어 있는 테스트 폴더를 지정하세요. 로그인하지 않은 상태로 라우터를 확인하고 Translate Gemma 4 Sub E2B와 PLaMo 3 Translate 2B로 실제 번역과 스트리밍을 검사합니다. `--all`을 붙이면 내장 GGUF 전체를 검사합니다. 설치하지 않은 모델은 수 GB를 내려받을 수 있습니다. 결과는 `report.json`에 저장합니다. |
| [measure.ps1](measure.ps1) | `-Baseline`과 `-Candidate`로 지정한 두 실행 파일의 첫 창 응답 시간과 대기 중 메모리 사용량을 비교합니다. |
| [run-isolated-ui-tests.ps1](../scripts/run-isolated-ui-tests.ps1) | 별도 Windows 데스크톱에서 지정한 실행 파일을 테스트합니다. |

0.1.6과 비교한 로컬 테스트에서 Rust 버전은 첫 창이 더 빨리 응답하고 대기 중 메모리를 덜 사용했습니다. 측정 당시 다른 빌드도 동시에 실행 중이었습니다. 측정 대상은 로더 자체이며 모델 로딩 시간과 번역 속도는 제외했습니다.

### 배포 파일 만들기

패키징에는 Python 3, `rustfmt`, `clippy`, `rust-docs`가 추가로 필요합니다. 컴파일러나 의존성을 변경했다면 빌드 후 이 폴더에서 `python ../scripts/collect-rust-notices.py`를 실행하고 갱신된 `licenses.zip`을 검토하세요.

```powershell
.\package.ps1
```

[package.ps1](package.ps1)은 코드 형식, Clippy, 라이선스 고지, 테스트, 실행 파일 버전을 확인합니다. `../dist/<버전>-win-x64/`에 EXE 하나만 만들고 SHA-256은 화면에 표시합니다. 출력 폴더가 이미 있으면 중단합니다. 릴리즈는 자동으로 게시하지 않습니다.

정식 태그 `v<버전>`에는 `CatLoader-<버전>-win-x64.exe` 하나만 올리세요. 0.1.6과 이후 버전의 업데이트를 위해 이 이름을 유지하세요. 게시 후 업로드한 파일이 하나인지, GitHub의 SHA-256이 빌드 결과와 같은지 확인하세요.

릴리즈 다운로드, 업데이트, 재실행, 라이선스 창을 확인하세요. Rust 버전은 저장소, 파일 이름, 크기, GitHub에서 제공한 SHA-256을 검증합니다. 이전 실행 파일은 버전 번호가 붙은 `.bak` 파일로 보관합니다.
