# Working on Sorime

**Read [INVARIANTS.md](INVARIANTS.md) first.** It is the approved concept and the limits of this product, and it outranks a convenient solution. Only the owner changes it.

Before you change something, answer: which of the 17 invariants does this touch, and which test would fail if I got it wrong? If there is none, write it first, and see it fail.

## Check your work

| Command | What it does |
|---|---|
| `make check` | Lints, unit tests, translations and the static rules in `tests/check.sh`. Always. |
| `make e2e` | Types and dictates into real applications under a real KWin, in a container. After changes in `proxy/` or `dictate/src/delivery.rs`. |

CI runs both. Tests are named after the invariant they protect: `inv11_...` in Rust, `test_11_...` in `tests/e2e/tests.py`. Do not delete, weaken or skip one to get a green run. If an invariant needs a better test, replace it by a stricter one.

No test can judge these. Look at them yourself:

- The settings window: open it, in English and in another language.
- Recognition: speak, or play a recording at the speed of speech, in at least two languages that are not your first idea. Passing unit tests and an accepted login do not show that a service works. The README says which services were tried with speech; keep that true.

## Release

1. Raise `version` in `Cargo.toml`, let `cargo check` update `Cargo.lock`, and merge that.
2. The owner pushes the tag `v` + version on `main`. `release.yml` runs all checks, builds the Arch package for each kind of processor, installs them in clean containers (`tests/package.sh`) and publishes them. `packaging/release-notes.md` tells users which one to download. A wrong tag publishes nothing.

## Where things are

| Path | Part |
|---|---|
| `proxy/` | `sorime-proxy`. KWin starts it as the input method. It runs the real one behind it and merges dictated text into the preedit. Every key of the user passes through it. |
| `dictate/` | `sorime`, started by the shortcut: microphone, recognition, delivery to the proxy. Also the library for all programs. |
| `dictate/src/catalog.rs` | Services, models and their settings. The settings window is built from it. |
| `dictate/src/languages.rs` | Which model knows and mixes which languages. |
| `dictate/src/text.rs` | Words and spaces in all scripts. |
| `local/` | `sorime-local`, recognition on this computer. |
| `settings/` | `sorime-settings`, Kirigami. |
| `packaging/arch/` | The package of a release. A program that Sorime starts belongs into its `depends`. |

## Contracts inside

These may change without asking as long as the invariants in brackets hold. Change both sides and the tests together.

- **Recognizer events** (`protocol::Event`): `Interim` is the whole text since the last `Final`. `Final` replaces it, once, in the order of speech. A failed utterance is `Lost` or `Refused`, never an empty `Final`. [1, 11]
- **Socket** (top of `proxy/src/main.rs`): one line is one message. After an update an old proxy keeps running until the next login, so new programs have to work with an old proxy. [11, 12]
- **Keys before dictation** in the event loop of the proxy, and the displayed text is committed before a key passes. [9, 11]
- **End of the proxy**: KWin restarts an input method only if a signal ended it, and gives up after several quick crashes. Hence `die`, and a normal exit where a restart is useless. [9]
- **Message size**: a Wayland message has at most 4096 bytes. A longer one ends the connection, and with it typing. [9]
- **Settings file**: a new format moves the old one (`config::migrate`). Unknown services stay as they are. [6, 8]

## What surprises newcomers

- KWin gives the rights of an input method to one program that it started itself. There is no second place, and that is why the proxy exists.
- KWin itself commits the third argument of `preedit_string` when the focus leaves. Sending the same text again doubles it.
- `sorime` stops a running dictation when it is started again. Do not run it to look whether it works while somebody dictates.
- `setForeignShortcut` of KGlobalAccel stores a shortcut that does not work until the next login. See `settings/src/shortcut.rs`.
- Recognizers invent words for silence and for very short audio, and detect languages that nobody spoke.
- Services differ from their documentation and from each other in how they spell language codes. An unknown code can end the session.
- Scripts without spaces, combining marks and joiners: use `text.rs` and never `is_ascii`, a range of one script or `split(' ')` for words.

## Style

Simple code, few comments that say why, no dependency without need. Messages for users go through `tr`; run `make po` and translate the new ones. Commit messages follow Conventional Commits and carry no advertising or co-author lines of tools.
