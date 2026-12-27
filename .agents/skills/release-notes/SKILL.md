---
name: release-notes
description: Write or revise the release notes of Sorime (docs/releases/v<version>.md, the text of the GitHub release). Use when preparing a release, raising the version, or when somebody asks for release notes, a changelog or a better text for a release.
---

# Release notes of Sorime

The reader uses Sorime, or wonders whether to try it. He wants to know what is different for him, whether he has to do something, and what to download. He does not know the code.

The owner chose this style after comparing the notes of ripgrep, jj, bat, Alacritty, Zed, uv, Neovim, Handy and others. Keep to it, and change it only when he asks:

- A short story first, then a list by kind, as ripgrep and jj do.
- Plain: facts, no praise, no emoji, no exclamation marks.
- English, and below it the whole text in Korean, folded.
- One sentence for each change, about its effect.
- A picture for a big feature.
- What to do when updating, what is known to be wrong, and a short download part at the end.
- No list of commits, pull requests or contributors, and no link to a comparison. So never `gh release create --generate-notes`.

## 1. Find out what changed

```sh
last=$(git describe --tags --abbrev=0 origin/main)
git log --format='%h %s%n%b' "$last"..origin/main
git diff "$last"..origin/main -- README.md INVARIANTS.md dictate/src/catalog.rs dictate/src/languages.rs settings/qml
```

Read the diff behind each commit and the text of its pull request. A commit message says what the author did, not what the user notices. Sort each change:

| Change | Goes to |
|---|---|
| The user sees, hears or can do something else | the notes |
| A default is different, or something was removed | the notes, and `Updating` if he has to act |
| Something that was broken for users of the last release works | `Fixed` |
| A bug that came and went between two releases | nowhere |
| Tests, CI, refactoring, documentation for developers | nowhere |

## 2. Check every sentence

Each statement needs a source that you have looked at: the code at the release commit, a test, or a measurement in the README. For a number, name what was measured. "Works on", "tested with" and "faster" need somebody who tried it. What nobody tried is a known problem or is left out (W1 in `INVARIANTS.md`).

## 3. Write

Copy [template.md](template.md) to `docs/releases/v<version>.md`. Remove parts that have nothing to say.

- **Introduction**: one or two sentences on what Sorime is, then one on what kind of release this is. A release with only fixes says so and needs no highlights.
- **Highlights**: three to five, the most important for users first. Begin with what he can do now.
- **Added, Changed, Fixed, Removed**: in this order, without repeating the highlights. For a fix, name what went wrong, so that somebody who had the problem recognizes it.
- **Updating**: only what the user has to do or will be surprised by.
- **Known problems**: those that can cost him text, time or money, and what was not tried. See `Known gaps` in `INVARIANTS.md`.
- **Download**: the two files with their full names. CI compares the names with the files. The commands stay in the README.
- **Korean**: a translation of everything, in the polite form (합니다), written as a Korean would write it and not word for word. The names of buttons and pages are those of `po/ko.po`. Sorime is read 소리메, so it takes 는, 가 and 를.

Use the words of the settings window. Do not use the names of files, functions, crates or protocols. Link a pull request only where the reader finds more there that helps him.

| Not like this | But like this |
|---|---|
| fix: repeat only text that a restarted proxy has not entered | Text could be entered twice after the input method had crashed. |
| Improved language support | More than 100 languages can be chosen, and mixed within a sentence. |
| Blazing-fast local models! 🚀 | Local models choose the fastest code for your processor. |
| Refactored VAD gain handling | Quiet speech was taken for silence and left out. |

## 4. Pictures

One for a feature that is easier to see than to describe, not for each. Put it into `docs/releases/images/v<version>-<what>.png` and link it as `https://raw.githubusercontent.com/isac322/sorime/main/docs/releases/images/...`, since a release shows no relative links. Later releases never change or remove it.

Take it from the real programs of this version, in English, in a container or a test session, never from somebody's desktop. It shows no key, name, home directory or address of a private server. Give it an `alt` text that says what can be seen.

## 5. Before the pull request

- Read the notes as somebody who has never seen the code. Remove each sentence that he would not miss.
- The Korean part says the same as the English one, with the same numbers and files.
- `tests/check.sh` passes.
- The job `notes` of `release.yml` shows the notes in its summary. Look at them there: tables, picture and the folded part.

The notes are published when the owner pushes the tag. To correct them afterwards, change the file in a pull request, and then:

```sh
gh release edit v<version> --notes-file docs/releases/v<version>.md
```
