# Sorime (소리미)

"소리" + IME(입력기) · [English](README.md)

KDE Plasma Wayland용 실시간 음성 받아쓰기입니다. 말하는 동안 커서 자리에 글자가 나타나고, 이어 말하면 고쳐지다가, 잠깐 멈추면 확정됩니다. 말하는 언어를 고르면 한 문장 안에서도 섞어 말할 수 있습니다.

쓰던 입력기는 그대로 동작합니다. Sorime가 입력기를 수정 없이 실행하고 받아쓴 글만 더하므로, 어떤 언어를 입력하는 상태든 상관없이 받아쓸 수 있습니다.

> [!IMPORTANT]
> 온라인 서비스를 쓰면 받아쓰는 동안 마이크 소리가 그 서비스로 전송됩니다. API 키가 필요하고, 사용 요금이 나올 수 있습니다. 이 컴퓨터에서 돌리는 모델은 아무것도 전송하지 않습니다.

## 음성 인식

설정에서 온라인 서비스나 로컬 모델을 고릅니다. 고른 모델이 지원하는 설정만 보이고, 다른 것을 써 보는 동안에도 각각의 설정은 그대로 남습니다.

| | 모델 | 언어와 쉼 말고 바꿀 수 있는 것 |
|---|---|---|
| Google Gemini | `gemini-3.5-transcribe-live`, `gemini-transcribe-live-1` | 자주 쓰는 단어 |
| OpenAI | `gpt-live-transcribe`, `gpt-transcribe`, `gpt-realtime-whisper` | 자주 쓰는 단어, 내용 설명, 지연 시간, 소음 줄이기 |
| xAI Grok | `grok-voice-transcribe-2.0` | 자주 쓰는 단어, 소음 거르기, 군말, 숫자 표기 |
| Deepgram | `nova-3`, `flux-general-multi-v1.5`, `flux-general-multi` | 자주 쓰는 단어, 글 다듬기, 군말, 욕설 가리기 |
| ElevenLabs | `scribe_v3_live`, `scribe_v2_realtime` | 자주 쓰는 단어, 주변 말소리, 군말 |
| Soniox | `stt-rt-v6`, `stt-rt-v5` | 자주 쓰는 단어, 내용 설명, 고른 언어만 쓰기 |
| Mistral | `voxtral-mini-transcribe-realtime-3-1`, `-3` | 자주 쓰는 단어, 지연 시간 |
| 이 컴퓨터 | `qwen3-asr-1.7b`(2.2GB), `cohere-transcribe-2.0`(2.4GB), `cohere-transcribe-2.0-nano`(0.5GB), `whisper-large-v3-turbo`(0.9GB) | 그래픽 카드나 프로세서. Cohere: 군말. Qwen: 자주 쓰는 단어, 내용 설명 |

프록시나 호환 서버를 쓰려면 base URL을 바꾸면 됩니다. 목록에 없는 모델 이름이나 [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp)용 GGUF 파일 경로도 넣을 수 있습니다.

Gemini, OpenAI, 로컬 모델은 실제 음성으로 시험했습니다. 나머지는 각 서비스의 문서대로 만들었고 로그인 단계까지만 시험했습니다.

### 언어

설정에서 100개가 넘는 언어를 고를 수 있고, 목록에 없는 언어는 코드로 넣을 수 있습니다. 모델마다 아는 언어가 다릅니다. 고른 언어를 모델이 다 알지 못하거나 섞어서 인식하지 못하면 설정 창이 알려 줍니다.

| 이 컴퓨터 | 언어 | |
|---|---|---|
| `qwen3-asr-1.7b` | 30개 | 기본 모델 |
| `cohere-transcribe-2.0` | 14개: 그리스어, 네덜란드어, 독일어, 베트남어, 스페인어, 아랍어, 영어, 이탈리아어, 일본어, 중국어, 포르투갈어, 폴란드어, 프랑스어, 한국어 | 한국어와 영어를 섞은 시험에서 기본 모델보다 정확했음 |
| `cohere-transcribe-2.0-nano` | 위와 같음 | 그래픽 카드가 없을 때 |
| `whisper-large-v3-turbo` | 약 100개 | 다른 모델이 모르는 언어 |

두세 언어의 문장이 이어지는 녹음 18개로 시험했을 때 틀린 글자는 `qwen3-asr-1.7b`가 2.3%, `whisper-large-v3-turbo`가 4.3%였습니다. 조합은 9가지, 언어는 12개였습니다. 한 문장 안에서 언어를 바꾸는 경우는 이 시험에 없었습니다.

큰 모델은 그래픽 카드 메모리가 3GB쯤 필요합니다.

## 필요한 것

- KDE Plasma 6 (Wayland). 다른 데스크톱은 지원하지 않습니다.
- KWin이 실행할 수 있는 입력기. [kime](https://github.com/Riey/kime)와 fcitx5(한글, 일본어)로 시험했습니다. 다른 입력기도 될 수 있습니다.
- 실행: PipeWire(`pw-record`), `pactl`, `notify-send`, `wl-copy`, `kde-inhibit`, Kirigami, Kirigami Addons, KDeclarative
- 빌드: Rust 1.91 이상, C++ 컴파일러, Qt 6 개발 파일, gettext
- 로컬 모델까지 빌드: CMake, 그래픽 카드를 쓰려면 Vulkan 헤더와 `glslc`

Arch Linux:

```sh
sudo pacman -S --needed base-devel rust qt6-base qt6-declarative kirigami kirigami-addons kdeclarative kde-cli-tools pipewire libpulse libnotify wl-clipboard libsecret cmake vulkan-headers spirv-headers shaderc vulkan-icd-loader
```

## 설치

```sh
git clone https://github.com/isac322/sorime
cd sorime
make
make install PREFIX=~/.local   # 또는: sudo make install
```

로컬 모델은 Vulkan으로 계산합니다. 다른 방식을 쓰려면 두 `make` 명령에 `LOCAL=cuda`, `LOCAL=rocm`, `LOCAL=cpu` 중 하나를 붙이세요. `LOCAL=none`이면 로컬 모델을 뺍니다.

지울 때는 먼저 시스템 설정 → 가상 키보드에서 원래 입력기를 고른 뒤, 같은 `PREFIX`로 `make uninstall`을 실행하세요.

## 처음 설정

1. **Sorime 설정**을 엽니다. KWin에 연결되지 않았다는 경고가 보이면 **연결**을 누르세요. 그러면 Sorime가 쓰던 입력기를 대신 실행합니다.
2. 단축키를 고릅니다.
3. **음성 인식**에서 서비스를 고르고 API 키를 붙여 넣습니다. 로컬 모델을 쓰려면 **이 컴퓨터**를 고르고 모델을 내려받습니다. 키는 설정 파일이 아니라 키링(KWallet)에 저장됩니다.
4. **연결 시험**을 누른 뒤, 아래 칸에서 받아써 봅니다.

단축키를 누르면 받아쓰기가 시작되고, 다시 누르면 끝납니다.

## 설정

설정은 `~/.config/sorime.toml`에 저장되고 다음 받아쓰기부터 적용됩니다. 내려받은 모델은 `~/.local/share/sorime/models`에 있습니다.

- **언어**: 말하는 언어를 모두 넣습니다. 고르지 않으면 자동으로 감지합니다.
- **자주 쓰는 단어**: 자주 틀리는 고유명사와 용어를 넣습니다.
- **바꾸기 규칙**: 그래도 틀리는 말을 입력 직전에 바꿉니다.

## 알려진 한계

- `GTK_IM_MODULE=fcitx`처럼 입력기와 직접 통신하는 앱은 KWin을 거치지 않아 받아쓴 글이 들어가지 않습니다. X11 앱도 마찬가지입니다.
- 글자가 아직 고쳐지는 중에 키보드를 치면, 그때까지의 글자가 틀린 채로 굳을 수 있습니다. 굳은 단어를 인식기가 나중에 바꾸면 단어가 빠지거나 겹칠 수 있습니다.
- 말하는 도중 Konsole의 나뉜 화면에서 다른 쪽을 클릭하면 마지막 단어가 두 번 나올 수 있습니다.
- 비밀번호 칸에는 받아쓴 글을 넣지 않습니다. 다음 입력칸까지 기다립니다.
- 받아쓴 글의 줄바꿈과 제어 문자는 공백으로 바뀝니다. 터미널에서 명령이 저절로 실행되지 않게 하기 위해서입니다.

작동 방식과 번역 방법은 [영어 README](README.md#how-it-works)에 있습니다.

## 기여

바뀌면 안 되는 것은 [INVARIANTS.md](INVARIANTS.md)에, 작업 방법은 [AGENTS.md](AGENTS.md)에 있습니다. 사람과 코딩 에이전트 모두에게 해당합니다. `make check`와 `make e2e`로 시험합니다.

## 라이선스

[MIT](LICENSE)
