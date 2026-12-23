# Sorime

*so-REE-mee*, from Korean *sori* (소리, "sound") + IME · [한국어](README.ko.md)

Live voice dictation for KDE Plasma on Wayland. Text appears at the cursor while you speak, is corrected as you go on, and becomes final when you pause. You can switch languages in the middle of a sentence.

Your input method keeps working. Sorime runs it unchanged and adds the dictated text next to it, so Korean, Japanese or Chinese typing does not get in the way of dictation, and dictation does not depend on the current typing mode.

> [!IMPORTANT]
> While a dictation runs, the sound of your microphone is sent to the server in the settings, by default the Google Gemini API. You need an API key, and Google may charge for its use.

## Requirements

- KDE Plasma 6 on Wayland. Other desktops are not supported.
- An input method that KWin can start. Tested with [kime](https://github.com/Riey/kime) and fcitx5 (Hangul). Others may work.
- At run time: PipeWire (`pw-record`), `pactl`, `notify-send`, `wl-copy`, `kde-inhibit`, Kirigami, Kirigami Addons and KDeclarative
- To build: Rust 1.91 or later, a C++ compiler, Qt 6 with its development files, and gettext

On Arch Linux:

```sh
sudo pacman -S --needed base-devel rust qt6-base qt6-declarative kirigami kirigami-addons kdeclarative kde-cli-tools pipewire libpulse libnotify wl-clipboard libsecret
```

## Installation

```sh
git clone https://github.com/isac322/sorime
cd sorime
make
make install PREFIX=~/.local   # or: sudo make install
```

Remove it with `make uninstall` and the same `PREFIX`. Before that, choose your input method again in System Settings → Virtual Keyboard.

## Setup

1. Get an API key from [Google AI Studio](https://aistudio.google.com/apikey) and store it, for example in the keyring:

   ```sh
   secret-tool store --label=Sorime service sorime
   ```

2. Open **Sorime Settings**. If a warning about KWin is shown, press **Connect**. Sorime then starts the input method you used before.
3. Choose a shortcut.
4. Under **Recognition**, enter the command that prints the key, here `secret-tool lookup service sorime`, and press **Test connection**.

Press the shortcut to start a dictation and again to stop it.

## Settings

The window writes `~/.config/sorime.toml`. Every change applies to the next dictation.

- **Languages**: choose the ones you speak. With none chosen, the language is detected.
- **Your words**: names and terms that are often recognized wrong.
- **Replacements**: corrects text that is still wrong, right before it is entered.
- **Start and end of speech**: how long a pause has to be until text is final.

## Known limits

- Applications that talk to their input method directly, for example with `GTK_IM_MODULE=fcitx`, bypass KWin and get no dictated text. The same goes for X11 applications.
- If you type while text is still being corrected, that text stays as it is, including mistakes.
- Line breaks and other control characters in the transcript become spaces, so dictation never runs a command in a terminal.

## How it works

```mermaid
flowchart LR
  KWin <-->|input-method-v1| P[sorime-proxy] <-->|input-method-v1| IM[your input method]
  Mic[microphone] --> D[sorime] <--> G[Gemini Live API]
  D -->|text| P
```

KWin gives a single program the right to act as the input method. `sorime-proxy` takes that place, starts your input method on a private Wayland socket, and merges dictated text into its preedit, the underlined text that can still change.

## Translations

`make po` updates the template and all catalogs in `po/`. To add a language, run `msginit -i po/sorime.pot -o po/<language>.po`, translate the file, and add `Name[<language>]` to the files in `data/`.

## License

[MIT](LICENSE)
