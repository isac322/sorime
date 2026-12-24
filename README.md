# Sorime

*so-REE-mee*, from Korean *sori* (소리, "sound") + IME · [한국어](README.ko.md)

Live voice dictation for KDE Plasma on Wayland. Text appears at the cursor while you speak, is corrected as you go on, and becomes final when you pause. You can switch languages in the middle of a sentence.

Your input method keeps working. Sorime runs it unchanged and adds the dictated text next to it, so Korean, Japanese or Chinese typing does not get in the way of dictation, and dictation does not depend on the current typing mode.

> [!IMPORTANT]
> With an online service, the sound of your microphone is sent to that service while a dictation runs. You need an API key, and the service may charge for its use. A model on your computer sends nothing.

## Speech recognition

Choose a service or a local model in the settings. Each one shows only the settings that it supports, and keeps them when you try another one.

| | Models | Settings besides languages and pauses |
|---|---|---|
| Google Gemini | `gemini-3.5-transcribe-live`, `gemini-transcribe-live-1` | your words |
| OpenAI | `gpt-live-transcribe`, `gpt-transcribe`, `gpt-realtime-whisper` | your words, context, delay, noise reduction |
| xAI Grok | `grok-voice-transcribe-2.0` | your words, noise filter, filler words, number format |
| Deepgram | `nova-3`, `flux-general-multi` | your words, text format, profanity filter |
| ElevenLabs | `scribe_v3_live`, `scribe_v2_realtime` | your words, background voices, filler words |
| Soniox | `stt-rt-v6`, `stt-rt-v5` | your words, context, only the chosen languages |
| Mistral | `voxtral-mini-transcribe-realtime-3-1`, `-3` | your words, delay |
| This computer | `cohere-transcribe-2.0` (2.4 GB), `cohere-transcribe-2.0-nano` (0.5 GB), `qwen3-asr-1.7b` (2.2 GB) | graphics card or processor; Cohere: filler words; Qwen: your words, context |

The base URL can be changed, for a proxy or a server that is compatible with one of these services. You can also enter the name of another model of the service, or the path of another GGUF file for [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp).

Gemini, OpenAI and the local models were tested with speech. The others follow the documentation of the services and were tested only up to the login.

`cohere-transcribe-2.0` handles mixed Korean and English best of the local models that were tried. It needs about 3 GB of memory on the graphics card. Without a graphics card, use the nano model.

## Requirements

- KDE Plasma 6 on Wayland. Other desktops are not supported.
- An input method that KWin can start. Tested with [kime](https://github.com/Riey/kime) and fcitx5 (Hangul). Others may work.
- At run time: PipeWire (`pw-record`), `pactl`, `notify-send`, `wl-copy`, `kde-inhibit`, Kirigami, Kirigami Addons and KDeclarative
- To build: Rust 1.91 or later, a C++ compiler, Qt 6 with its development files, and gettext
- To build with local models: CMake, and the Vulkan headers with `glslc` for the graphics card

On Arch Linux:

```sh
sudo pacman -S --needed base-devel rust qt6-base qt6-declarative kirigami kirigami-addons kdeclarative kde-cli-tools pipewire libpulse libnotify wl-clipboard libsecret cmake vulkan-headers spirv-headers shaderc vulkan-icd-loader
```

## Installation

```sh
git clone https://github.com/isac322/sorime
cd sorime
make
make install PREFIX=~/.local   # or: sudo make install
```

Local models use Vulkan. For another way of computing, add `LOCAL=cuda`, `LOCAL=rocm` or `LOCAL=cpu` to both `make` commands. `LOCAL=none` leaves them out.

Remove it with `make uninstall` and the same `PREFIX`. Before that, choose your input method again in System Settings → Virtual Keyboard.

## Setup

1. Open **Sorime Settings**. If a warning about KWin is shown, press **Connect**. Sorime then starts the input method you used before.
2. Choose a shortcut.
3. Under **Recognition**, choose a service and paste its API key, or choose **This computer** and download a model. The key is stored in the keyring (KWallet), not in the settings file.
4. Press **Test connection**, then try it in the field below.

Press the shortcut to start a dictation and again to stop it.

## Settings

The window writes `~/.config/sorime.toml`. Every change applies to the next dictation. Downloaded models are in `~/.local/share/sorime/models`.

- **Languages**: choose the ones you speak. With none chosen, the language is detected.
- **Your words**: names and terms that are often recognized wrong.
- **Replacements**: corrects text that is still wrong, right before it is entered.

## Known limits

- Applications that talk to their input method directly, for example with `GTK_IM_MODULE=fcitx`, bypass KWin and get no dictated text. The same goes for X11 applications.
- If you type while text is still being corrected, that text stays as it is, including mistakes.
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

## Translations

`make po` updates the template and all catalogs in `po/`. To add a language, run `msginit -i po/sorime.pot -o po/<language>.po`, translate the file, and add `Name[<language>]` to the files in `data/`.

## License

[MIT](LICENSE)
