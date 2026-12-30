# 캣로더에 가져올 만한 기능

2026-12-30 · Windows에서 게임을 실행하면서 짧은 문장을 번역하는 사용자를 기준으로 조사했다. 아래 기능은 각 프로젝트의 공개 문서에서 확인했다. 다른 앱을 직접 설치하거나 속도 순위를 매기지는 않았다. 비교 기준은 Cat Loader 0.1.7이다.

## 먼저 바꿀 세 가지

1. **게임으로 돌아가는 시간을 줄인다.** 트레이에서 모델 이름과 상태를 확인하고 바로 시작하거나 멈춘다. 설치한 모델과 즐겨찾기를 분리해 첫 화면에서 찾기 쉽게 만든다.
2. **게임에 남겨 둘 메모리를 직접 정한다.** 기본값은 기존 동작을 유지한다. 게임용 설정에서는 Vulkan 자동 배치에 여유 메모리 목표를 전달하고, CPU 전용도 선택하게 한다. 목표값은 상한이나 보장이 아니다. 자동으로 모델이나 번역 품질을 바꾸지 않는다.
3. **느린 원인을 구분한다.** 앱이 뜨는 시간, 엔진과 모델이 준비되는 시간, 요청에 첫 응답이 오는 시간을 따로 측정한다. 예열에 소요된 시간을 번역 속도에 섞지 않는다.

## 커뮤니티 런처에서 찾은 차이

| 프로젝트와 근거 | 참고할 동작 | 캣로더의 현재 상태와 적용 판단 |
|---|---|---|
| [SimonMedy · Qwen Local Launcher](https://github.com/SimonMedy/qwen-local-launcher) | 트레이에서 프로필 변경, 재시작, 로그 및 Web UI 열기. GPU 여유값 예시 제공 | 기존 트레이 동작에 로컬 서버 제어를 추가한다. 설정값을 이해하지 않아도 한 번에 게임용으로 선택할 수 있게 한다. |
| [r0bledas · eLlama](https://github.com/r0bledas/eLlama) | 설치 모델 필터, 즐겨찾기, 키보드 선택, 이어받기 | 이어받기는 이미 있다. 즐겨찾기와 준비된 모델 필터를 우선한다. 모델 목록을 열 때 전 파일을 다시 해싱하면 실행이 느려지므로 실제 사용 전에 검증한다. |
| [ByronLeeeee · LlamaDeck](https://github.com/ByronLeeeee/LlamaDeck) | 빌드별 지원 플래그 검사, 프로필 비교 측정, 엔진 병렬 설치와 복구, 원문 없는 속도 기록 | 버전별 설치와 해시 검증은 이미 있다. 업데이트 전에 MTP와 PLaMo 옵션을 검사하고, 직전 검증판으로 돌아가는 동작을 추가하는 편이 유용하다. 자동 벤치는 게임 중 실행하지 않는다. |
| [BlindingWulf · llama-launcher](https://github.com/BlindingWulf/llama-launcher/blob/main/docs/DETAILS.md) | 모델별 RAM·VRAM 여유 기준, 경고·확인·차단 선택, 실제 적용된 컨텍스트 검증 | 지금은 기본 설정의 예상치와 실행 중 사용량을 보여 준다. 사용 가능량과 기본 예상치를 구분하고 컨텍스트 변경 시 예상치의 한계를 표시한다. |
| [Fictiverse · llama.cpp Windows Launcher](https://github.com/Fictiverse/llama.cpp-Windows-Launcher) | 모델 메타데이터와 그래픽 메모리를 참고한 설정 도우미, 벤치마크 | GGUF 읽기는 이미 지원한다. 추천값, 기존값, 예상 영향을 먼저 비교한 후에만 적용한다. |
| [alekk89 · llama.cpp Windows Manager](https://github.com/alekk89/llama-cpp-windows-manager/blob/main/README.md) | 활성 슬롯과 처리량, 로딩 시간, MTP 통계 | RAM·VRAM만으로는 원인을 알기 어렵다. 진단에서만 첫 토큰 지연과 요청 대기 수를 보여 주고 기본 화면은 간결하게 유지한다. |
| [brt16 · llama-server-launcher](https://github.com/brt16/llama-server-launcher) | 자주 쓰는 설정과 전체 옵션을 분리하고 명령을 미리 보여 준다 | 고급 설정을 따로 둔 구조를 유지한다. 문제 보고에는 빌드, 컨텍스트, 캐시, MTP, 오류 종류만 복사한다. 계정, 키, 경로와 원문은 제외한다. |
| [mostlygeek · llama-swap](https://github.com/mostlygeek/llama-swap/blob/main/docs/kb/guides/model-runtime/ttl-and-unloading.md) | 요청이 없을 때 모델별로 메모리를 반환 | 지금은 직접 정지한다. 자동 반환은 선택 사항으로 두고 처음에는 끈다. 스트리밍과 대기 요청이 모두 끝난 뒤 시간을 잰다. 고정 주소에서 다음 요청을 받아 재시작할 수 있어야 한다. |

### 공식 앱과 비교한 기준

[LM Studio](https://lmstudio.ai/docs/cli/local-models/load)는 로드 전 메모리 추정에 컨텍스트와 Flash Attention 등을 반영한다. [자동 반환](https://lmstudio.ai/docs/developer/core/ttl-and-auto-evict)과 함께 참고할 만하다. [Jan](https://docs.jan.ai/desktop/api-server)은 로컬 API 연결 절차를 따로 안내한다. 캣로더도 API 주소와 모델 ID를 상시 복사할 수 있으므로 긴 설명을 추가하기보다 실제 요청 가능 상태를 표시하는 쪽이 낫다.

## 후속 작업의 합격 기준

| 순서 | 실험 | 판단 방법 |
|---|---|---|
| 1 | 메모리 여유와 첫 실행 | 게임 실행 전후에 같은 모델·컨텍스트로 기본값과 게임용을 비교한다. 전용 VRAM, 공유 메모리, 게임 프레임 시간과 번역 지연을 함께 기록한다. |
| 2 | 짧은 대화 전용 벤치마크 | 개인 대화 대신 고정된 짧은 문장으로 첫 요청과 이후 20건의 중앙값·95백분위를 분리한다. 번역 누락과 용어집 적용도 검사한다. |
| 3 | 엔진 업데이트 복구 | 후보 빌드에서 모델 ID, 실제 컨텍스트, 번역과 스트리밍을 확인한다. 실패 시 이전 설치를 지우지 않고 사용자가 선택해 복귀한다. |
| 4 | 유휴 반환 후 자동 복귀 | 진행 중인 요청이 끊기지 않고 첫 요청이 중복되지 않으며 원래 API 주소와 모델 ID가 유지되어야 한다. |

동시 다중 모델, 원격 접속과 플러그인 장터는 우선순위가 낮다. 게임과 그래픽 메모리를 공유하는 환경에서는 여러 모델의 동시 상주 비용이 크다. 로컬 모델 응답이 늦어도 대화가 외부에 전달될 수 있는 자동 ChatGPT 전환은 기본 동작으로 두지 않는다.
