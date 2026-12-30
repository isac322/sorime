# Sorime (소리미)

"소리" + IME(입력기) · [English](README.md)

KDE Plasma Wayland용 실시간 음성 받아쓰기입니다. 말하는 동안 커서 자리에 글자가 나타나고, 이어 말하면 고쳐지다가, 잠깐 멈추면 확정됩니다. 말하는 언어를 고르면 한 문장 안에서도 섞어 말할 수 있습니다.

쓰던 입력기는 그대로 동작합니다. Sorime가 입력기를 수정 없이 실행하고 받아쓴 글만 더하므로, 어떤 언어를 입력하는 상태든 상관없이 받아쓸 수 있습니다.

> [!IMPORTANT]
> 온라인 서비스를 쓰면 받아쓰는 동안 마이크 소리가 그 서비스로 전송됩니다. API 키가 필요하고, 사용 요금이 나올 수 있습니다. 이 컴퓨터에서 돌리는 모델은 아무것도 전송하지 않습니다.

## 시작하는 두 가지 방법

| | 단축키로 | 나만의 호출어로 |
|---|---|---|
| 시작과 끝 | 단축키를 누르고, 다시 눌러 끝냄 | 호출어를 말하고 이어서 말함. 말을 멈추면 끝나고, 단축키도 쓸 수 있음 |
| 마이크 | 받아쓰는 동안에만 켜짐 | **항상 켜져 있음** |
| 처음 쓰기 전에 | 준비할 것 없음 | 그래픽 카드로 호출어를 학습 |
| 단점 | 키보드에 손이 닿아야 함 | 비슷한 말에 잘못 시작될 수 있음 |

어떤 인식 서비스를 쓰든 호출어는 이 컴퓨터에서만 찾습니다. 그 전까지는 마지막 1초쯤의 소리만 메모리에 두고, 아무것도 저장하거나 보내지 않습니다. 듣고 있을 때는 시스템 트레이에 아이콘이 보이고, 누르면 마이크를 끄고 잠시 멈춥니다. 받아쓰는 동안에는 호출어로 시작했으면 마이크, 단축키로 시작했으면 키보드 모양이 보이고 그 위에서 빨간 점이 깜빡입니다. 깜빡임은 **일반**에서 끌 수 있습니다. 이때 아이콘을 누르면 받아쓰기가 끝납니다. 받아쓰기가 끝나면 마지막 말을 적는 중이라도 빨간 점은 바로 사라집니다.

### 나만의 호출어

**받아쓰기 -> 호출어 만들기**에서 말을 정하고, 호출어를 30번, 비슷한 단어와 다른 문장을 30개, 평소에 하는 한두 문장짜리 말을 20개 읽으면 모델을 학습합니다. 녹음은 이 컴퓨터에만 남습니다. 호출어를 여러 개 만들어 두고 바꿔 쓸 수 있습니다.

내 목소리로만 학습하므로 다른 사람이 불러도 거의 시작되지 않습니다. 여럿이 쓰려면 각자 호출어를 만들어야 합니다.

- 학습에는 Vulkan을 지원하는 그래픽 카드가 필요하고, 처음 한 번 약 0.8GB를 내려받습니다. RTX 3070에서 다른 작업과 함께 12~28분 걸렸고, 다른 그래픽 카드로는 시험하지 않았습니다.
- 언어: 독일어, 러시아어, 스페인어, 영어, 이탈리아어, 일본어, 중국어, 포르투갈어, 프랑스어, 한국어. 이 중 한국어만 한 사람의 목소리와 호출어 하나로 시험했습니다.
- 호출어 40개, 비슷한 말과 다른 문장 40개, 평소 말 20개를 녹음해 학습한 뒤, 작은 소리, 울림, 소음, 옆 사람의 말소리까지 넣은 50번 중 47번 호출어를 알아들었습니다. 비슷한 말과 다른 문장 50번, 같은 목소리로 한 평소 말 92번, 다른 사람의 말과 소음 0.6시간에는 한 번도 시작되지 않았습니다. 학습에 쓰지 않은 녹음 4분의 1로 시험했고, 모두 학습용 녹음과 같은 때 녹음한 것입니다.
- 실제로 말할 때처럼 크게도 작게도 녹음하세요. 작은 녹음 없이 학습한 첫 모델은 약 20dB 작은 10개를 모두 놓쳤습니다. **개선하기**를 누르면 녹음을 더할 수 있습니다. 평소 말 녹음이 생기기 전에 학습한 호출어라면 그것부터 녹음합니다. 이 녹음이 없으면 내 목소리로 한 상관없는 말에도 받아쓰기가 시작될 수 있습니다.
- 학습이 끝나면 내 호출어의 결과가 창에 나옵니다.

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
| 이 컴퓨터 | `cohere-transcribe-2.0`(2.4GB), `whisper-large-v3-turbo`(0.9GB), `qwen3-asr-1.7b`(2.2GB), `cohere-transcribe-2.0-nano`(0.5GB) | 그래픽 카드나 프로세서. Cohere: 군말. Qwen: 자주 쓰는 단어, 내용 설명 |

프록시나 호환 서버를 쓰려면 base URL을 바꾸면 됩니다. 목록에 없는 모델 이름이나 [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp)용 GGUF 파일 경로도 넣을 수 있습니다.

Gemini, OpenAI, 로컬 모델은 실제 음성으로 시험했습니다. 나머지는 각 서비스의 문서대로 만들었고 로그인 단계까지만 시험했습니다.

### 언어

설정에서 100개가 넘는 언어를 고를 수 있고, 목록에 없는 언어는 코드로 넣을 수 있습니다. 모델마다 아는 언어가 다릅니다. 고른 언어를 모델이 다 알지 못하거나 섞어서 인식하지 못하면 설정 창이 알려 줍니다.

| 이 컴퓨터 | 언어 | |
|---|---|---|
| `cohere-transcribe-2.0` | 14개: 그리스어, 네덜란드어, 독일어, 베트남어, 스페인어, 아랍어, 영어, 이탈리아어, 일본어, 중국어, 포르투갈어, 폴란드어, 프랑스어, 한국어 | 고른 언어를 모두 알면 기본 모델 |
| `whisper-large-v3-turbo` | 약 100개 | 그 밖의 언어가 있으면 기본 모델 |
| `qwen3-asr-1.7b` | 30개 | 문장 단위로만 언어를 바꾸는 사람에게 |
| `cohere-transcribe-2.0-nano` | `cohere-transcribe-2.0`과 같음 | 그래픽 카드가 없을 때 |

모델을 직접 고르거나 내려받기 전까지는 고른 언어에 맞춰 기본 모델이 바뀝니다.

### 언어를 섞어 말할 때의 정확도

두 언어를 섞어 말한 사람 목소리 녹음 150개에서 틀린 글자의 비율입니다. 대부분 한 문장 안에서 언어가 바뀝니다. 낮을수록 좋습니다. 모든 모델에 같은 녹음을 실제 말하는 속도로 Sorime를 거쳐 넣었습니다.

| 녹음 | 개수 | `gemini-transcribe-live-1` | `cohere-transcribe-2.0` | `whisper-large-v3-turbo` | `qwen3-asr-1.7b` |
|---|---|---|---|---|---|
| 한국어와 영어 ([HiKE](https://huggingface.co/datasets/thetaone-ai/HiKE)) | 60 | 7.9% | 11.8% | 17.5% | 16.9% |
| 한국어와 일본어 ([thetaone-ai](https://huggingface.co/datasets/thetaone-ai/Korean-Japanese-Code-Switching-Speech)) | 20 | 24.2% | 30.5% | 44.5% | 42.4% |
| 14개 언어와 각각 영어 ([CS-FLEURS](https://huggingface.co/datasets/byan/cs-fleurs), 낭독) | 70 | 9.2% | 23.4% | 18.3% | 28.2% |
| 전체 | 150 | 9.5% | 20.4% | 19.2% | 25.6% |
| Cohere가 아는 언어만 | 125 | 7.0% | 10.5% | 16.5% | 18.5% |
| Cohere가 모르는 언어 포함 | 25 | 17.9% | 53.3% | 28.4% | 49.4% |

- 영어 단어를 상대 언어의 글자로 적은 것도 틀린 것으로 셌습니다. HiKE에 표시된 외래어만 예외입니다. 그래서 힌디어, 텔루구어, 일본어처럼 글자가 다른 언어는 수치가 실제보다 높습니다.
- CS-FLEURS는 언어마다 녹음이 5개뿐이라 언어별로 비교하기에는 부족합니다.
- 모든 모델이 가끔 한 언어의 말을 다른 언어로 번역하거나 소리 나는 대로 적습니다.
- 문장 단위로만 언어를 바꿀 때는 `qwen3-asr-1.7b`가 더 정확했습니다. 12개 언어의 녹음 18개에서 2.3%였고 `whisper-large-v3-turbo`는 4.3%였습니다.
- 다른 서비스는 재지 않았습니다.

큰 모델은 그래픽 카드 메모리가 3GB쯤 필요합니다.

## 필요한 것

- KDE Plasma 6 (Wayland). 다른 데스크톱은 지원하지 않습니다.
- KWin이 실행할 수 있는 입력기. [kime](https://github.com/Riey/kime)와 fcitx5(한글, 일본어)로 시험했습니다. 다른 입력기도 될 수 있습니다.
- 실행: PipeWire(`pw-record`, `pw-dump`), `notify-send`, `secret-tool`, `wl-copy`, `kde-inhibit`, `kreadconfig6`, `kwriteconfig6`, Kirigami, Kirigami Addons, KDeclarative, QQC2 Desktop Style
- 빌드: Rust 1.91 이상, C++ 컴파일러, Qt 6 개발 파일, gettext
- 로컬 모델까지 빌드: CMake, 그래픽 카드를 쓰려면 Vulkan 헤더와 `glslc`

Arch Linux:

```sh
sudo pacman -S --needed base-devel rust qt6-base qt6-declarative kirigami kirigami-addons kdeclarative qqc2-desktop-style kde-cli-tools pipewire-audio libnotify wl-clipboard libsecret cmake vulkan-headers spirv-headers shaderc vulkan-icd-loader
```

호출어 학습 기능은 기본값인 `LOCAL=vulkan`일 때만 빌드됩니다. 빌드할 때 ONNX Runtime을 내려받습니다.

## 설치

### 만들어 둔 프로그램

Debian 13, Ubuntu 26.04, Fedora, openSUSE Tumbleweed, Arch Linux와, Plasma 6이 있고 라이브러리가 이만큼 새로운 배포판에서 쓸 수 있습니다. Ubuntu 24.04는 Plasma 5라서 쓸 수 없습니다.

1. Sorime가 쓰는 프로그램을 설치합니다. 대부분은 Plasma에 들어 있습니다.

```sh
sudo apt install qml6-module-org-kde-desktop qml6-module-org-kde-kirigami qml6-module-org-kde-kirigamiaddons-formcard qml6-module-org-kde-kquickcontrols libqt6widgets6 libvulkan1 kde-cli-tools libkf6config-bin libnotify-bin libsecret-tools pipewire-bin wl-clipboard   # Debian 13, Ubuntu 26.04
sudo dnf install kf6-qqc2-desktop-style kf6-kirigami kf6-kirigami-addons kf6-kdeclarative qt6-qtdeclarative vulkan-loader kde-cli-tools kf6-kconfig libnotify libsecret pipewire-utils wl-clipboard   # Fedora
sudo zypper install kf6-qqc2-desktop-style kf6-kirigami-imports kirigami-addons6 kf6-kdeclarative-imports libQt6Widgets6 libvulkan1 kde-cli-tools6 kf6-kconfig libnotify-tools secret-tool pipewire-tools wl-clipboard   # openSUSE Tumbleweed
sudo pacman -S --needed qqc2-desktop-style kirigami kirigami-addons kdeclarative vulkan-icd-loader kde-cli-tools kconfig libnotify libsecret pipewire-audio wl-clipboard   # Arch Linux
```

2. 최신 [릴리즈](https://github.com/isac322/sorime/releases/latest)에서 프로세서에 맞는 파일을 내려받습니다. AMD와 Intel은 `x86_64`, 64비트 ARM은 `aarch64`입니다. `uname -m`으로 알 수 있습니다.
3. 압축을 풉니다. 이전 버전을 업데이트할 때도 같습니다. 업데이트한 뒤에는 로그아웃했다가 다시 로그인하세요.

```sh
sudo tar -xzf sorime-*.tar.gz -C /usr/local --strip-components=1
```

전에 다른 방법으로 설치했다면 먼저 그것을 지우세요. 이 프로그램을 지울 때는 시스템 설정 → 가상 키보드에서 원래 입력기를 고른 뒤 실행합니다.

```sh
sudo rm -r /usr/local/bin/sorime{,-local,-proxy,-settings,-train,-wake} /usr/local/lib/sorime /usr/local/share/applications/sorime{,-proxy,-settings}.desktop /usr/local/share/sorime /usr/local/share/locale/*/LC_MESSAGES/sorime.mo /usr/local/share/licenses/sorime
```

### Arch Linux (AUR)

[`sorime-bin`](https://aur.archlinux.org/packages/sorime-bin) 패키지가 같은 프로그램과 필요한 것을 모두 설치합니다.

```sh
yay -S sorime-bin
```

### Nix

이 저장소는 flake이고, 패키지가 두 개 있습니다. 하나를 고르세요.

| 패키지 | 설치되는 것 |
|---|---|
| `github:isac322/sorime/release#prebuilt` | 최신 릴리즈의 프로그램을 GitHub에서 내려받습니다 |
| `github:isac322/sorime` | 최신 소스를 내 컴퓨터에서 빌드합니다. Ryzen 7 9700X에서 9분 걸렸습니다 |

설치하지 않고 설정 창만 열어 보려면:

```sh
nix run github:isac322/sorime/release#prebuilt   # 빌드하려면: nix run github:isac322/sorime
```

NixOS에 설치하려면 flake의 입력에 `sorime.url = "github:isac322/sorime/release";`를 넣고, 시스템 설정에 다음을 넣습니다. 그 릴리즈를 직접 빌드하려면 `prebuilt` 대신 `default`를 쓰세요.

```nix
environment.systemPackages = [ inputs.sorime.packages.${pkgs.stdenv.hostPlatform.system}.prebuilt ];
```

다른 배포판에서 Nix를 쓴다면 `nix profile install github:isac322/sorime/release#prebuilt`로 설치합니다. 이때 로컬 모델은 그래픽 카드를 찾지 못해 프로세서로 계산하고, 호출어는 학습할 수 없습니다.

### 소스로 설치

```sh
git clone https://github.com/isac322/sorime
cd sorime
make
make install PREFIX=~/.local   # 또는: sudo make install
```

로컬 모델은 Vulkan으로 계산합니다. 다른 방식을 쓰려면 두 `make` 명령에 `LOCAL=cuda`, `LOCAL=rocm`, `LOCAL=cpu` 중 하나를 붙이세요. `LOCAL=none`이면 로컬 모델을 뺍니다.

지울 때는 먼저 시스템 설정 → 가상 키보드에서 원래 입력기를 고른 뒤, 같은 `PREFIX`로 `make uninstall`을 실행하세요.

## 처음 설정

어떤 방법으로 설치해도 입력기가 저절로 바뀌지는 않습니다. 설정 창에서 한 번 연결해야 합니다.

1. **Sorime 설정**을 엽니다. KWin에 연결되지 않았다는 경고가 보이면 **연결**을 누르세요. 그러면 Sorime가 쓰던 입력기를 대신 실행합니다.
2. 단축키로 시작할지, 나만의 호출어로 시작할지 고릅니다.
3. **음성 인식**에서 서비스를 고르고 API 키를 붙여 넣습니다. 로컬 모델을 쓰려면 **이 컴퓨터**를 고르고 모델을 내려받습니다. 키는 설정 파일이 아니라 키링(KWallet)에 저장됩니다.
4. **연결 시험**을 누른 뒤, 아래 칸에서 받아써 봅니다.

단축키를 누르면 받아쓰기가 시작되고, 다시 누르면 끝납니다.

어떤 방법으로 설치했든, Sorime를 지우기 전에 시스템 설정 → 가상 키보드에서 원래 입력기를 고르세요. 그러지 않으면 KWin이 없어진 프로그램을 찾게 되어 입력기 없이 타이핑하게 됩니다.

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

학습할 때 내려받는 파일에는 각각의 라이선스가 있습니다. LiveKit 호출어 인코더와 Omnilingual ASR은 Apache 2.0, Common Voice 음성은 CC0, DNS Challenge 소음은 CC BY 4.0입니다.
