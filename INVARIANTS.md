# Invariants

What must stay true of Sorime, whoever changes it. The owner approved this list. **Only the owner changes it.** An agent may propose a change, but does not edit this file to make its own work pass.

The list says what users get, not how. Every mechanism behind it may be replaced: the proxy, the Wayland protocol, the services, the models, the toolkit.

> Sorime is dictation for KDE Plasma on Wayland. While you speak, text appears at the cursor and is corrected in place. You speak any language, and mix all the languages you have chosen. Your input method stays as it is. You choose who recognizes your speech: one of several online services, or a model on your computer. By default Sorime writes what you say. It does not summarize, translate or rephrase, and it keeps filler words unless you turn that off.

## Identity: without these it is another product

1. **Live.** Text appears at the cursor while the user speaks, and text that is not final is corrected in place. Entering everything after the end never becomes the default. A model that cannot show text while the user speaks may be offered, but not as the default of a service, and the settings say so.
2. **Any language, mixed.** No language is special, in code, defaults, tests or documentation. The user lists the languages he speaks, and can mix all of them within a sentence without switching anything. If a model cannot do that with his languages, the settings say so, and no language is dropped silently. Default and recommended models are chosen by measuring mixed speech in several languages, for accuracy and for speed.
3. **Independent of the typing mode.** Dictated text arrives the same whatever mode the input method is in.
4. **The input method stays as it is.** It is not patched, rebuilt or replaced. This includes kime, as distributions ship it.
5. **No particular input method.** The one the user chose is used, or else the one he used before is found. If the chosen one is missing, he is told. It is never swapped silently.
6. **A choice of recognizers.** Several online services and local models, with a base URL that can be changed. Sorime never depends on one company. The chosen service and model are never swapped silently.
7. **Settings in a window.** Everyday settings (model, shortcut, words, API key, address, languages) can be changed and tried there. A model shows the features that it has. What it lacks, or what is unknown, is not presented as working.
8. **Your words.** Users improve the recognition with their own words and replacements. Updates keep words and settings. A file that cannot be read is reported and not overwritten.

## Guarantees: without these users lose text, typing or privacy

9. **Typing is untouched.** Keys typed during a dictation are neither lost nor reordered. When dictation breaks, typing goes on or can be brought back. This includes X11 and Wine applications, which get no dictation.
10. **Only text that is not final changes.** Final text and text the user typed are not deleted or rewritten unless he asks for it.
11. **Nothing said is lost silently, and nothing is entered twice.** After a change of window, a key press, a lost connection, a crash of the proxy or the end of the dictation, the text goes on or can be recovered. A change of window never stops the dictation. A failure is reported, not shown as success. Password fields get no dictated text: it waits for the next field.
12. **Text is only text.** Dictation works in terminals. Line breaks and control characters from a transcript or a replacement never run a command or submit anything.
13. **Private.** Sorime listens only during a dictation that the user started, or while the wake word mode is on, which is off until he turns it on. In that mode the wake word is found on this computer only. Sound from before the wake word stays in memory for a few seconds, is never stored and never sent. The window and the desktop show that Sorime is listening, and he can pause it at any time. Voice, text and words go only to the service he chose, and he is told that they do. With a local model nothing leaves the computer. Keys are never recorded or sent, and neither is text that was already in a field, unless he allows it. API keys are not stored or passed in plain text: not in the settings file, in logs or in process arguments.

## Decisions of the owner

14. KDE Plasma on Wayland is the reference. Other environments are welcome if nothing gets worse here.
15. The name is Sorime (*so-REE-mee*), the license is MIT, the repository is public, and the programs are written in Rust. QML for the windows, small glue code, tests and external libraries are exceptions.
16. Text that Sorime shows can be translated and follows the language of the system. Without a translation it is English.
17. Code, documentation, defaults and history contain no secrets, no private or company data, and nothing that works only on one person's computer. The name and e-mail address of the author are allowed.

## How to work here

- **W1.** Say that something works only if it was tried on the real path, and say what was not tried. Measure speed at the speed of speech, and name the start and the end of the measured time.
- **W2.** Do not stop or change the input method, the dictation or the applications that somebody is using. Test in isolation unless he asks for a test on his desktop.
- **W3.** If a task seems to need a breach of this list, look for a way that keeps it. If there is none, ask the owner.

## Known gaps

Not a licence for more of them. Remove a line when its gap is closed.

- 11: if a recognizer rewrites words that were already fixed by a key press or a change of window, a word can be missing or doubled.
- 11: Konsole does not tell what it has entered. After a click into another view of a split window during speech, the last word can appear twice.
- 11: if the proxy crashes in the moment between entering a text and confirming it, that text is entered again.
