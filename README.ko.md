# Sorime (소리미)

"소리" + IME(입력기) · [English](README.md)

KDE Plasma Wayland용 실시간 음성 받아쓰기입니다. 말하는 동안 커서 자리에 글자가 나타나고, 이어 말하면 고쳐지다가, 잠깐 멈추면 확정됩니다. 한 문장 안에서 여러 언어를 섞어 말해도 됩니다.

쓰던 입력기는 그대로 동작합니다. Sorime가 입력기를 수정 없이 실행하고 받아쓴 글만 더하므로, 한/영 상태와 상관없이 받아쓸 수 있습니다.

> [!IMPORTANT]
> 받아쓰는 동안 마이크 소리가 설정에 적힌 서버로 전송됩니다. 기본값은 Google Gemini API입니다. API 키가 필요하고, 사용 요금이 나올 수 있습니다.

## 필요한 것

- KDE Plasma 6 (Wayland). 다른 데스크톱은 지원하지 않습니다.
- KWin이 실행할 수 있는 입력기. [kime](https://github.com/Riey/kime)와 fcitx5(한글)로 시험했습니다. 다른 입력기도 될 수 있습니다.
- 실행: PipeWire(`pw-record`), `pactl`, `notify-send`, `wl-copy`, `kde-inhibit`, Kirigami, Kirigami Addons, KDeclarative
- 빌드: Rust 1.91 이상, C++ 컴파일러, Qt 6 개발 파일, gettext

Arch Linux:

```sh
sudo pacman -S --needed base-devel rust qt6-base qt6-declarative kirigami kirigami-addons kdeclarative kde-cli-tools pipewire libpulse libnotify wl-clipboard libsecret
```

## 설치

```sh
git clone https://github.com/isac322/sorime
cd sorime
make
make install PREFIX=~/.local   # 또는: sudo make install
```

지울 때는 먼저 시스템 설정 → 가상 키보드에서 원래 입력기를 고른 뒤, 같은 `PREFIX`로 `make uninstall`을 실행하세요.

## 처음 설정

1. [Google AI Studio](https://aistudio.google.com/apikey)에서 API 키를 받아 저장합니다. 예를 들어 키링에 넣으려면:

   ```sh
   secret-tool store --label=Sorime service sorime
   ```

2. **Sorime 설정**을 엽니다. KWin에 연결되지 않았다는 경고가 보이면 **연결**을 누르세요. 그러면 Sorime가 쓰던 입력기를 대신 실행합니다.
3. 단축키를 고릅니다.
4. **음성 인식**에 키를 출력하는 명령(위 예에서는 `secret-tool lookup service sorime`)을 넣고 **연결 시험**을 누릅니다.

단축키를 누르면 받아쓰기가 시작되고, 다시 누르면 끝납니다.

## 설정

설정은 `~/.config/sorime.toml`에 저장되고 다음 받아쓰기부터 적용됩니다.

- **언어**: 말할 언어를 고릅니다. 고르지 않으면 자동으로 감지합니다.
- **자주 쓰는 단어**: 자주 틀리는 고유명사와 용어를 넣습니다.
- **바꾸기 규칙**: 그래도 틀리는 말을 입력 직전에 바꿉니다.
- **말의 시작과 끝**: 얼마나 멈추면 글을 확정할지 정합니다.

## 알려진 한계

- `GTK_IM_MODULE=fcitx`처럼 입력기와 직접 통신하는 앱은 KWin을 거치지 않아 받아쓴 글이 들어가지 않습니다. X11 앱도 마찬가지입니다.
- 글자가 아직 고쳐지는 중에 키보드를 치면, 그때까지의 글자가 틀린 채로 굳을 수 있습니다.
- 받아쓴 글의 줄바꿈과 제어 문자는 공백으로 바뀝니다. 터미널에서 명령이 저절로 실행되지 않게 하기 위해서입니다.

작동 방식과 번역 방법은 [영어 README](README.md#how-it-works)에 있습니다.

## 라이선스

[MIT](LICENSE)
