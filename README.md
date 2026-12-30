# Sorime

*so-REE-mee*, from Korean *sori* (소리, "sound") + IME · [한국어](README.ko.md)

Live voice dictation for KDE Plasma on Wayland. Text appears at the cursor while you speak, is corrected as you go on, and becomes final when you pause. Choose the languages you speak and mix them, also in the middle of a sentence.

Your input method keeps working. Sorime runs it unchanged and adds the dictated text next to it, so you go on typing in any language, and dictation does not depend on the current typing mode.

> [!IMPORTANT]
> With an online service, the sound of your microphone is sent to that service while a dictation runs. You need an API key, and the service may charge for its use. A model on your computer sends nothing.

## Two ways to start

| | With a key | With your own word |
|---|---|---|
| Start and end | press the shortcut, press it again | say your wake word and go on speaking; a pause ends it, and the shortcut works too |
| Microphone | on only while you dictate | **always on** |
| Before the first use | nothing | train the word on your graphics card |
| Weak point | needs a hand on the keyboard | a similar word can start it by mistake |

The wake word is found on your computer only, whichever recognition service you use. Until it is heard, about the last second of sound stays in memory, and nothing is stored or sent. An icon in the system tray shows that Sorime listens, and a click on it pauses it and switches the microphone off. During a dictation it shows a microphone after the wake word and a keyboard after the shortcut, with a red dot that blinks; **General** can turn the blinking off. A click then ends the dictation instead. The dot is gone as soon as nothing more is recorded, also while the last words are still being written.

### Your own wake word

**Dictation -> Create a wake word** asks for the word, lets you read it 30 times, then 30 similar words and other sentences, then 20 lines of everyday talk, each one or two sentences long, and trains a model. Your recordings stay on your computer. You can keep several words and switch between them.

The model learns the word from your voice alone, so other people rarely start it. Each of them needs a word of their own.

- Training needs a graphics card with Vulkan and downloads about 0.8 GB once. It took 12 to 28 minutes on an RTX 3070 next to other work, the only card on which it was tried.
- Languages: Chinese, English, French, German, Italian, Japanese, Korean, Portuguese, Russian, Spanish. Only Korean was tried, with one word and one voice.
- There, after 40 recordings of the word, 40 of similar words and other sentences and 20 of everyday talk, the word was found in 47 of 50 tests, also quiet, in a room, with noise and next to somebody else who talks. Similar words and other sentences started nothing in 50 tests, everyday talk of the same voice nothing in 92, and neither did 0.6 hours of other people and noise. The tests used a quarter of the recordings, which the training did not hear, made at the same times as the others.
- Record the word as loudly and as quietly as you will say it. A first model, without quiet recordings, missed all ten that were about 20 dB quieter. **Improve it** adds recordings to a word. If you trained it before Sorime asked for everyday talk, it asks for that first: without it, unrelated words in your own voice can start a dictation.
- The window shows the numbers of your own word after the training.

## Speech recognition

Choose a service or a local model in the settings. Each one shows only the settings that it supports, and keeps them when you try another one.

| | Models | Settings besides languages and pauses |
|---|---|---|
| Google Gemini | `gemini-3.5-transcribe-live`, `gemini-transcribe-live-1` | your words |
| OpenAI | `gpt-live-transcribe`, `gpt-transcribe`, `gpt-realtime-whisper` | your words, context, delay, noise reduction |
| xAI Grok | `grok-voice-transcribe-2.0` | your words, noise filter, filler words, number format |
| Deepgram | `nova-3`, `flux-general-multi-v1.5`, `flux-general-multi` | your words, text format, filler words, profanity filter |
| ElevenLabs | `scribe_v3_live`, `scribe_v2_realtime` | your words, background voices, filler words |
| Soniox | `stt-rt-v6`, `stt-rt-v5` | your words, context, only the chosen languages |
| Mistral | `voxtral-mini-transcribe-realtime-3-1`, `-3` | your words, delay |
| This computer | `cohere-transcribe-2.0` (2.4 GB), `whisper-large-v3-turbo` (0.9 GB), `qwen3-asr-1.7b` (2.2 GB), `cohere-transcribe-2.0-nano` (0.5 GB) | graphics card or processor; Cohere: filler words; Qwen: your words, context |

The base URL can be changed, for a proxy or a server that is compatible with one of these services. You can also enter the name of another model of the service, or the path of another GGUF file for [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp).

Gemini, OpenAI and the local models were tested with speech. The others follow the documentation of the services and were tested only up to the login.

### Languages

The settings offer more than 100 languages, and you can enter the code of any other. Each model knows only some of them. If yours does not know all of the languages you chose, or cannot mix them, the settings say so.

| On this computer | Languages | |
|---|---|---|
| `cohere-transcribe-2.0` | 14: Arabic, Chinese, Dutch, English, French, German, Greek, Italian, Japanese, Korean, Polish, Portuguese, Spanish, Vietnamese | The default if it knows all of your languages |
| `whisper-large-v3-turbo` | about 100 | The default for all other languages |
| `qwen3-asr-1.7b` | 30 | For people who change the language only between sentences |
| `cohere-transcribe-2.0-nano` | the same as `cohere-transcribe-2.0` | For computers without a graphics card |

The default follows your languages until you choose or download a model.

### Accuracy with mixed languages

Wrong letters in 150 recordings of people who mix two languages, mostly within a sentence. Lower is better. All models got the same recordings through Sorime, at the speed of speech.

| Recordings | | `gemini-transcribe-live-1` | `cohere-transcribe-2.0` | `whisper-large-v3-turbo` | `qwen3-asr-1.7b` |
|---|---|---|---|---|---|
| Korean and English ([HiKE](https://huggingface.co/datasets/thetaone-ai/HiKE)) | 60 | 7.9 % | 11.8 % | 17.5 % | 16.9 % |
| Korean and Japanese ([thetaone-ai](https://huggingface.co/datasets/thetaone-ai/Korean-Japanese-Code-Switching-Speech)) | 20 | 24.2 % | 30.5 % | 44.5 % | 42.4 % |
| 14 languages, each with English ([CS-FLEURS](https://huggingface.co/datasets/byan/cs-fleurs), read) | 70 | 9.2 % | 23.4 % | 18.3 % | 28.2 % |
| All | 150 | 9.5 % | 20.4 % | 19.2 % | 25.6 % |
| Only languages that Cohere knows | 125 | 7.0 % | 10.5 % | 16.5 % | 18.5 % |
| With a language that Cohere does not know | 25 | 17.9 % | 53.3 % | 28.4 % | 49.4 % |

- An English word in the letters of the other language counts as wrong, except for the loanwords that HiKE lists. So the numbers are too high for languages with other letters, such as Hindi, Telugu and Japanese.
- There are only five recordings for each language of CS-FLEURS. That is too few to compare single languages.
- All models sometimes translate the words of one language into the other, or write them by their sound.
- When the language changes only between sentences, `qwen3-asr-1.7b` was better: 2.3 % against 4.3 % of `whisper-large-v3-turbo`, in 18 recordings with 12 languages.
- The other services were not measured.

The larger models need about 3 GB of memory on the graphics card.

## Requirements

- KDE Plasma 6 on Wayland. Other desktops are not supported.
- An input method that KWin can start. Tested with [kime](https://github.com/Riey/kime) and fcitx5 (Hangul, Anthy). Others may work.
- At run time: PipeWire (`pw-record`, `pw-dump`), `notify-send`, `secret-tool`, `wl-copy`, `kde-inhibit`, `kreadconfig6`, `kwriteconfig6`, Kirigami, Kirigami Addons, KDeclarative and QQC2 Desktop Style
- To build: Rust 1.91 or later, a C++ compiler, Qt 6 with its development files, and gettext
- To build with local models: CMake, and the Vulkan headers with `glslc` for the graphics card

On Arch Linux:

```sh
sudo pacman -S --needed base-devel rust qt6-base qt6-declarative kirigami kirigami-addons kdeclarative qqc2-desktop-style kde-cli-tools pipewire-audio libnotify wl-clipboard libsecret cmake vulkan-headers spirv-headers shaderc vulkan-icd-loader
```

The training of wake words is built only with `LOCAL=vulkan`, the default. The build downloads ONNX Runtime.

## Installation

### Ready-made programs

For Debian 13, Ubuntu 26.04, Fedora, openSUSE Tumbleweed, Arch Linux and others with Plasma 6 and at least as new libraries. Ubuntu 24.04 has Plasma 5 and is too old.

1. Install what Sorime uses. Most of it comes with Plasma.

```sh
sudo apt install qml6-module-org-kde-desktop qml6-module-org-kde-kirigami qml6-module-org-kde-kirigamiaddons-formcard qml6-module-org-kde-kquickcontrols libqt6widgets6 libvulkan1 kde-cli-tools libkf6config-bin libnotify-bin libsecret-tools pipewire-bin wl-clipboard   # Debian 13, Ubuntu 26.04
sudo dnf install kf6-qqc2-desktop-style kf6-kirigami kf6-kirigami-addons kf6-kdeclarative qt6-qtdeclarative vulkan-loader kde-cli-tools kf6-kconfig libnotify libsecret pipewire-utils wl-clipboard   # Fedora
sudo zypper install kf6-qqc2-desktop-style kf6-kirigami-imports kirigami-addons6 kf6-kdeclarative-imports libQt6Widgets6 libvulkan1 kde-cli-tools6 kf6-kconfig libnotify-tools secret-tool pipewire-tools wl-clipboard   # openSUSE Tumbleweed
sudo pacman -S --needed qqc2-desktop-style kirigami kirigami-addons kdeclarative vulkan-icd-loader kde-cli-tools kconfig libnotify libsecret pipewire-audio wl-clipboard   # Arch Linux
```

2. Download the file for your processor from the newest [release](https://github.com/isac322/sorime/releases/latest): `x86_64` for AMD and Intel, `aarch64` for 64-bit ARM. `uname -m` prints which one you have.
3. Unpack it. This also updates an older version; then log out and in again.

```sh
sudo tar -xzf sorime-*.tar.gz -C /usr/local --strip-components=1
```

If you installed Sorime in another way before, remove that first. To remove these programs, choose your input method again in System Settings → Virtual Keyboard, and then:

```sh
sudo rm -r /usr/local/bin/sorime{,-local,-proxy,-settings,-train,-wake} /usr/local/lib/sorime /usr/local/share/applications/sorime{,-proxy,-settings}.desktop /usr/local/share/sorime /usr/local/share/locale/*/LC_MESSAGES/sorime.mo /usr/local/share/licenses/sorime
```

### Arch Linux (AUR)

The package [`sorime-bin`](https://aur.archlinux.org/packages/sorime-bin) installs the same programs and everything they use:

```sh
yay -S sorime-bin
```

### Nix

This repository is a flake with two packages. Choose one:

| Package | What you get |
|---|---|
| `github:isac322/sorime/release#prebuilt` | The programs of the newest release, downloaded from GitHub |
| `github:isac322/sorime` | The newest sources, built on your computer. That took 9 minutes with a Ryzen 7 9700X |

To try the settings without installing:

```sh
nix run github:isac322/sorime/release#prebuilt   # or, to build: nix run github:isac322/sorime
```

To install it on NixOS, add the input `sorime.url = "github:isac322/sorime/release";` to your flake, and this to the configuration of the system, with `default` instead of `prebuilt` to build that release:

```nix
environment.systemPackages = [ inputs.sorime.packages.${pkgs.stdenv.hostPlatform.system}.prebuilt ];
```

With Nix on another distribution, `nix profile install github:isac322/sorime/release#prebuilt` installs it. Local models then find no graphics card and use the processor, and wake words cannot be trained.

### From the sources

```sh
git clone https://github.com/isac322/sorime
cd sorime
make
make install PREFIX=~/.local   # or: sudo make install
```

Local models use Vulkan. For another way of computing, add `LOCAL=cuda`, `LOCAL=rocm` or `LOCAL=cpu` to both `make` commands. `LOCAL=none` leaves them out.

Remove it with `make uninstall` and the same `PREFIX`. Before that, choose your input method again in System Settings → Virtual Keyboard.

## Setup

No way of installing changes your input method. You connect Sorime once, in its settings:

1. Open **Sorime Settings**. If a warning about KWin is shown, press **Connect**. Sorime then starts the input method you used before.
2. Choose how to start: with a key, or with your own word.
3. Under **Recognition**, choose a service and paste its API key, or choose **This computer** and download a model. The key is stored in the keyring (KWallet), not in the settings file.
4. Press **Test connection**, then try it in the field below.

Press the shortcut to start a dictation and again to stop it.

Before you remove Sorime, whichever way you installed it, choose your input method again in System Settings → Virtual Keyboard. Otherwise KWin looks for a program that is gone, and you type without an input method.

## Settings

The window writes `~/.config/sorime.toml`. Every change applies to the next dictation. Downloaded models are in `~/.local/share/sorime/models`.

- **Languages**: add all that you speak. With none chosen, the language is detected.
- **Your words**: names and terms that are often recognized wrong.
- **Replacements**: corrects text that is still wrong, right before it is entered.

## Known limits

- Applications that talk to their input method directly, for example with `GTK_IM_MODULE=fcitx`, bypass KWin and get no dictated text. The same goes for X11 applications.
- If you type while text is still being corrected, that text stays as it is, including mistakes. If the recognizer changes such words later, one of them can be missing or doubled.
- If you click into another view of a split Konsole window while you speak, the last word can appear twice.
- Password fields get no dictated text. It waits for the next text field.
- Line breaks and other control characters in the transcript become spaces, so dictation never runs a command in a terminal.

## How it works

```mermaid
flowchart LR
  KWin <-->|input-method-v1| P[sorime-proxy] <-->|input-method-v1| IM[your input method]
  Mic[microphone] --> D[sorime] <--> G[online service]
  D <--> L[sorime-local]
  D -->|text| P
```

KWin gives a single program the right to act as the input method. `sorime-proxy` takes that place, starts your input method on a private Wayland socket, and merges dictated text into its preedit, the underlined text that can still change.

The local models recognize whole recordings. `sorime-local` finds the pauses, recognizes the current sentence again and again while it grows, and a last time after the pause.

## Contributing

[INVARIANTS.md](INVARIANTS.md) says what has to stay true of Sorime, and [AGENTS.md](AGENTS.md) how to work on it, for people and for coding agents. `make check` and `make e2e` test it.

## Translations

`make po` updates the template and all catalogs in `po/`. To add a language, run `msginit -i po/sorime.pot -o po/<language>.po`, translate the file, and add `Name[<language>]` to the files in `data/`.

## License

[MIT](LICENSE)

What the training downloads has its own licenses: the LiveKit wake word encoder and Omnilingual ASR (Apache 2.0), voices of Common Voice (CC0) and noise of the DNS Challenge (CC BY 4.0).
