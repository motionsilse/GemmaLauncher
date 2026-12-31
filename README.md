# Cat Loader by Drugged Cat

**0.1.7 · Windows x64** · [English](#english) · [한국어](#한국어)

## English

Run a local language model on Windows and connect it to CatBridge or another OpenAI-compatible app. You can also connect your ChatGPT account. The two servers run independently, so you can use both at once.

**[Download Cat Loader 0.1.7 for Windows x64](https://github.com/motionsilse/GemmaLauncher/releases/download/v0.1.7/CatLoader-0.1.7-win-x64.exe)** · [Release notes](docs/releases/0.1.7.md#english) · [All releases](https://github.com/motionsilse/GemmaLauncher/releases)

We rebuilt Cat Loader in Rust using native Windows controls and system fonts. Version 0.1.7 opens faster and uses less memory in the system tray than 0.1.6. You can run the EXE directly without installing .NET.

### Start your first local model

1. Download and run `CatLoader-0.1.7-win-x64.exe`.
2. Open **Local models**. For game dialogue and subtitles, start with **Translate Gemma 4 Sub · E2B**. Select a model to see its download size and estimated RAM and VRAM use.
3. Select **Download and start**. If the files are already available, select **Start server**.
4. Under **Connect an app**, copy the **API address** and **API model** into your app. For a GGUF model, you can also select **Open Web UI** to try it in your browser.

The first download requires internet access. Cat Loader verifies file sizes and SHA-256 checksums. Keep your graphics driver up to date for Vulkan.

![Cat Loader 0.1.7 showing the ten local models, download size, memory estimates and API settings](docs/assets/0.1.7/cat-loader-en.png)

### Choose a model

| Built-in model | What it’s for | Download |
|---|---|---:|
| Translate Gemma 4 Sub · E2B | Short conversations and subtitles, one line at a time | 3.26 GB |
| Translate Gemma 4 Sub · E4B | Dialogue where tone and context carry across lines | 5.20 GB |
| Unsloth Gemma 4 QAT · E2B | Everyday chat with a smaller memory footprint | 2.68 GB |
| Unsloth Gemma 4 QAT · E4B | Longer conversations and general writing | 4.28 GB |
| Gemma 4 · 12B StyleTune | Creative writing, roleplay and dialogue | 8.30 GB |
| HY-MT3 · 1.8B | Compact multilingual translation | 1.35 GB |
| HY-MT3 · 7B | Longer, more complex translation tasks | 5.15 GB |
| PLaMo 3 Translate · 0.8B | Smallest built-in GGUF translation model | 0.57 GB |
| PLaMo 3 Translate · 2B | Multilingual translation with more emphasis on quality | 1.81 GB |
| ANIS Trans | Japanese ↔ Korean translation | 0.30 GB |

Gemma 4 sizes include the matching MTP files. Runtimes download separately. Both HY-MT3 models support 102 languages and use `Q4_K_M`. [How memory estimates are calculated (Korean)](docs/model-resource-estimates.md)

- **Context** is how much text a model can process at once. Start with the recommended value.
- **MTP** speeds up text generation. It’s **on by default** for all five built-in Gemma 4 models.
- **PLaMo 3 Translate** reads the source text and target language from CatBridge. If you call the Chat Completions API directly, include `"chat_template_kwargs": {"target_lang": "ko"}` for Korean output.
- **ANIS Trans** uses its own runtime. On first use, sign in to Hugging Face and request access on the [ANIS model page](https://huggingface.co/jintigers/anis-trans). You can also link an existing ANIS folder under **Model files**. Use `anis-trans:auto` to detect the translation direction.

### Connect CatBridge or another app

| Server | API address on this PC | Copy from Cat Loader | Default runtime on first use |
|---|---|---|---|
| Local model | `http://127.0.0.1:8080/v1` | API model, for example `Translate-Gemma-4-Sub-E2B` | llama.cpp · Vulkan b13368 for GGUF (30.7 MB) |
| ChatGPT | `http://127.0.0.1:8319/v1` | API model and local API key | CLIProxyAPI v8.1.41 (31.0 MB) |

For ChatGPT, open **ChatGPT connection → Sign in to ChatGPT**, finish signing in through your browser, then select **Start server**. ChatGPT uses your internet connection and account limits.

- **Check usage** shows your remaining allowance and when it resets.
- **Connection diagnostics** lists available models. **Test with a real request** sends one request after confirmation and may count toward your usage.

### Manage files and updates

- **Add a model** links a local GGUF file or lets you choose a file from a public Hugging Face repository. Use **Installed** and **Favorites** to filter the list.
- **Model files → Download only** saves a model without starting the server. Interrupted downloads can resume. The same menu opens the model folder and shows model details and licenses.
- **Delete model files** moves files managed by Cat Loader to the Recycle Bin. Removing a linked GGUF from the list leaves the original file on disk.
- **Update model** appears when new files are available. Cat Loader checks built-in and Hugging Face GGUF files, including MTP files, the first time you select each model after launching the app. Review the download size and confirm to update. Cat Loader moves the old files it manages to the Recycle Bin.
- **Automatic updates are on by default for both Cat Loader and Vulkan llama.cpp.** Click the version number in the lower-right corner to open **Settings** and control each one separately. App updates install when you fully exit. The Vulkan runtime updates when you start a GGUF model and retries with the previous version if startup fails.

By default, closing the window leaves Cat Loader in the system tray. Select **Quit completely** from the tray to stop both servers and install a pending app update. You can also start Cat Loader in the tray when Windows starts.

### Language and upgrades

Cat Loader follows your Windows display language. Unsupported languages and missing translations fall back to English. Use the globe menu in the upper-right corner to choose one of 17 languages. Cat Loader remembers your choice. Set the translation target language in the connected app.

**Upgrading from 0.1.6?** Select **Update to 0.1.7 and restart** in Cat Loader. If you prefer to download the EXE yourself, quit the old version from the system tray first.

- Cat Loader recognizes existing files for the same models. It stores new settings and downloads in `%LOCALAPPDATA%\CatLoaderNative`. Sign in to ChatGPT again the first time you use it.
- HY-MT3 replaces HY-MT2. Download the size you want and set your client to `HY-MT3-1.8B` or `HY-MT3-7B`. Your old files stay on disk.
- Send translation instructions and glossary terms from your connected app. Cat Loader 0.1.7 does not apply presets or glossaries from the previous version.

### Build and licenses

To build from the repository root, use Windows x64, the Rust MSVC toolchain, Visual Studio C++ Build Tools and the Windows SDK. Packaging also uses Python 3 and `rust-docs`.

```powershell
cargo build --release --locked --manifest-path native/Cargo.toml
```

Cat Loader is released under the [MIT License](LICENSE). Models and runtimes have their own terms. Open **Settings → License** or run the EXE with `--licenses` to read the bundled notices offline.

**Built with PLaMo** · Preferred Networks. Commercial use of ANIS Trans requires a separate agreement under the [ANIS license](https://github.com/jintigers/anis-trans/blob/1165f0cda25a9afdd0c8e0491038e949d9446e6e/LICENSE-ko.md).

[Build and packaging guide](native/README.md#english) · [Third-party notices](THIRD-PARTY-NOTICES.md) · [Report an issue](https://github.com/motionsilse/GemmaLauncher/issues)

---

## 한국어

캣로더는 PC에서 로컬 모델을 실행하고 캣브릿지나 OpenAI 호환 앱에 연결하는 Windows 프로그램입니다. ChatGPT 계정도 연결할 수 있습니다. 로컬 모델과 ChatGPT 서버는 따로 켜고 끌 수 있고, 동시에 사용할 수도 있습니다.

**[캣로더 0.1.7 다운로드 · Windows x64](https://github.com/motionsilse/GemmaLauncher/releases/download/v0.1.7/CatLoader-0.1.7-win-x64.exe)** · [릴리즈 노트](docs/releases/0.1.7.md#한국어) · [전체 버전](https://github.com/motionsilse/GemmaLauncher/releases)

0.1.7은 Rust와 Windows 기본 UI로 다시 만들었습니다. 0.1.6보다 앱이 더 빨리 열리고 트레이에서 대기할 때 메모리를 덜 사용합니다. Windows 기본 글꼴을 사용하며 .NET을 따로 설치할 필요 없이 실행 파일 하나로 시작합니다.

### 로컬 모델 처음 실행하기

1. `CatLoader-0.1.7-win-x64.exe`를 내려받아 실행하세요.
2. **로컬 모델**에서 모델을 선택하세요. 게임 대사와 자막 번역이 목적이라면 **Translate Gemma 4 Sub · E2B**부터 써 보세요. 모델을 선택하면 다운로드 용량과 예상 RAM·VRAM 사용량이 표시됩니다.
3. **다운로드하고 시작**을 누르세요. 이미 파일이 준비된 모델은 **서버 켜기**를 누르면 됩니다.
4. **앱 연결**에서 **API 주소**와 **API 모델**을 복사해 사용할 앱에 입력하세요. GGUF 모델은 **Web UI 열기**로 브라우저에서 바로 써 볼 수도 있습니다.

첫 다운로드에는 인터넷 연결이 필요합니다. 캣로더는 내려받은 파일의 크기와 SHA-256을 확인합니다. Vulkan을 사용하려면 그래픽 드라이버를 최신 상태로 유지하세요.

![캣로더 0.1.7에서 내장 모델 10종과 다운로드 용량, 예상 메모리 사용량, API 연결 정보를 보여 주는 첫 화면](docs/assets/0.1.7/cat-loader-ko.png)

### 용도에 맞는 모델 고르기

| 내장 모델 | 추천 용도 | 다운로드 |
|---|---|---:|
| Translate Gemma 4 Sub · E2B | 짧은 대화와 한 줄씩 나오는 자막 번역 | 3.26 GB |
| Translate Gemma 4 Sub · E4B | 여러 줄에 걸쳐 말투와 문맥을 살려야 하는 대사 번역 | 5.20 GB |
| Unsloth Gemma 4 QAT · E2B | 메모리 부담이 적은 일상 대화 | 2.68 GB |
| Unsloth Gemma 4 QAT · E4B | 긴 대화와 일반 글쓰기 | 4.28 GB |
| Gemma 4 · 12B StyleTune | 창작, 롤플레잉, 대화 | 8.30 GB |
| HY-MT3 · 1.8B | 가벼운 다국어 번역 | 1.35 GB |
| HY-MT3 · 7B | 길고 복잡한 문장 번역 | 5.15 GB |
| PLaMo 3 Translate · 0.8B | 내장 GGUF 번역 모델 중 가장 작은 용량 | 0.57 GB |
| PLaMo 3 Translate · 2B | 번역 품질을 중시하는 다국어 번역 | 1.81 GB |
| ANIS Trans | 일본어 ↔ 한국어 전용 번역 | 0.30 GB |

Gemma 4의 다운로드 용량에는 각 모델에 맞는 MTP 파일이 포함됩니다. 실행 엔진은 별도로 받습니다. HY-MT3 두 모델은 102개 언어를 지원하며 `Q4_K_M`을 사용합니다. [메모리 사용량 추정 기준](docs/model-resource-estimates.md)

- **컨텍스트**는 모델이 한 번에 처리할 수 있는 글의 양입니다. 처음에는 권장값을 사용하세요.
- **MTP**는 출력 가속 기능입니다. 내장 Gemma 4 모델 5종에서 **기본값은 ON**입니다.
- **PLaMo 3 Translate**는 캣브릿지가 보내는 원문과 번역할 언어를 인식합니다. Chat Completions API를 직접 쓸 때는 요청에 `"chat_template_kwargs": {"target_lang": "ko"}`를 넣으면 한국어로 번역합니다.
- **ANIS Trans**는 전용 엔진을 사용합니다. 처음 설치할 때 Hugging Face에 로그인하고 [ANIS 모델 페이지](https://huggingface.co/jintigers/anis-trans)에서 접근 승인을 받으세요. 기존 ANIS 폴더는 **모델 파일**에서 연결할 수 있습니다. API 모델 이름을 `anis-trans:auto`로 지정하면 번역 방향을 자동으로 감지합니다.

### 캣브릿지와 다른 앱에 연결하기

| 서버 | 이 PC의 API 주소 | 캣로더에서 복사할 값 | 처음 사용할 때 받는 기본 엔진 |
|---|---|---|---|
| 로컬 모델 | `http://127.0.0.1:8080/v1` | 화면에 표시된 API 모델 이름(`Translate-Gemma-4-Sub-E2B` 등) | GGUF용 llama.cpp · Vulkan b13368 (30.7 MB) |
| ChatGPT | `http://127.0.0.1:8319/v1` | API 모델 이름과 로컬 API 키 | CLIProxyAPI v8.1.41 (31.0 MB) |

ChatGPT를 사용하려면 **ChatGPT 연결 → ChatGPT 로그인**을 누르세요. 브라우저에서 로그인을 마친 뒤 **서버 켜기**를 누르면 됩니다. ChatGPT는 인터넷 연결이 필요하며 계정의 사용 한도가 적용됩니다.

- **사용량 조회**에서 남은 사용량과 한도 초기화 시각을 확인할 수 있습니다.
- **연결 진단**에서 사용 가능한 모델 목록을 확인할 수 있습니다. **실제 요청으로 연결 테스트**를 선택하고 확인하면 요청 한 건을 보냅니다. 이 요청은 계정 사용량에 반영될 수 있습니다.

### 모델 파일과 업데이트 관리하기

- **모델 추가**에서 PC에 있는 GGUF 파일을 연결하거나 Hugging Face 공개 저장소의 파일을 고를 수 있습니다. **설치됨**과 **즐겨찾기**로 원하는 모델만 모아 보세요.
- **모델 파일 → 다운로드만**을 선택하면 서버를 켜지 않고 파일만 받습니다. 중단한 다운로드는 이어받을 수 있습니다. 같은 메뉴에서 모델 폴더를 열거나 모델 정보와 라이선스를 확인할 수 있습니다.
- **모델 파일 삭제**를 누르면 캣로더가 관리하는 파일을 휴지통으로 보냅니다. 직접 연결한 GGUF는 목록에서 제거해도 원본이 남습니다.
- **모델 업데이트**는 새 파일이 있을 때 나타납니다. 앱을 실행한 뒤 각 모델을 처음 선택하면 내장 GGUF와 Hugging Face에서 추가한 GGUF, MTP 파일을 확인합니다. 다운로드 용량을 확인하고 업데이트를 진행하면 캣로더가 관리하는 구버전 파일은 휴지통으로 이동합니다.
- **캣로더 앱과 Vulkan llama.cpp 자동 업데이트는 모두 기본 ON입니다.** 오른쪽 아래 버전 번호를 누르면 **설정**에서 각각 켜고 끌 수 있습니다. 앱 업데이트는 완전히 종료할 때 설치합니다. Vulkan 엔진은 GGUF 모델을 시작할 때 업데이트하며, 새 엔진으로 실행에 실패하면 이전 버전으로 다시 시도합니다.

기본 설정에서는 창을 닫아도 트레이에서 계속 실행됩니다. 트레이 메뉴에서 **완전 종료**를 선택하면 두 서버가 멈추고 대기 중인 앱 업데이트가 설치됩니다. Windows 시작 시 트레이에서 자동으로 실행하도록 설정할 수도 있습니다.

### 표시 언어와 이전 버전 사용자 안내

캣로더는 Windows 표시 언어를 따릅니다. 지원하지 않는 언어나 번역이 빠진 문구는 영어로 표시합니다. 오른쪽 위 지구본 메뉴에서 17개 언어 중 하나를 선택하면 다음 실행에도 유지됩니다. 번역할 언어는 연결한 앱에서 지정하세요.

**0.1.6에서는** 캣로더의 **0.1.7 업데이트 및 재시작**을 누르세요. 직접 내려받아 실행할 때는 트레이에서 기존 캣로더를 먼저 완전히 종료하세요.

- 같은 모델의 기존 파일은 자동으로 인식합니다. 새 설정과 다운로드는 `%LOCALAPPDATA%\CatLoaderNative`에 저장합니다. ChatGPT는 처음 한 번 다시 로그인하세요.
- HY-MT2는 HY-MT3로 교체했습니다. 원하는 크기의 모델을 새로 받고 연결한 앱의 모델 이름을 `HY-MT3-1.8B` 또는 `HY-MT3-7B`로 바꾸세요. 기존 파일은 그대로 남습니다.
- 번역 지시문과 용어는 연결한 앱에서 보내세요. 0.1.7에서는 이전 버전의 프리셋과 용어집이 적용되지 않습니다.

### 빌드와 라이선스

Windows x64에서 Rust MSVC 도구 체인, Visual Studio C++ 빌드 도구, Windows SDK를 준비하고 저장소 루트에서 실행하세요. 배포 파일을 만들 때는 Python 3와 `rust-docs`도 필요합니다.

```powershell
cargo build --release --locked --manifest-path native/Cargo.toml
```

캣로더는 [MIT 라이선스](LICENSE)로 배포합니다. 모델과 실행 엔진에는 각각의 이용 조건이 적용됩니다. **설정 → 라이선스**에서 내장 고지를 오프라인으로 읽을 수 있습니다. 실행 파일에 `--licenses`를 붙여도 고지 창이 열립니다.

**Built with PLaMo** · Preferred Networks. ANIS Trans를 영리 목적으로 사용하려면 [ANIS 라이선스](https://github.com/jintigers/anis-trans/blob/1165f0cda25a9afdd0c8e0491038e949d9446e6e/LICENSE-ko.md)에 따라 별도 계약이 필요합니다.

[빌드 및 배포 가이드](native/README.md#한국어) · [타사 라이선스 고지](THIRD-PARTY-NOTICES.md) · [문제 신고](https://github.com/motionsilse/GemmaLauncher/issues)
