"""End-to-end tests of the approved invariants. The number in a name is that of the invariant.

Runs in the container of run.sh. Arguments select tests by a part of their name.
"""

import os
import random
import re
import signal
import sys
import time
import traceback
from concurrent.futures import ThreadPoolExecutor

from harness import (ANTHY, BACKSPACE, CTRL, END, HANGUL, HOME, KEYS, LATIN, LEFT, RIGHT, ROOT, SHIFT, SPACE, App,
                     Dictation, Session, until)

# One sentence in Hangul, Latin with accents, kana and kanji, Chinese, Arabic, Hebrew, Devanagari, Cyrillic, Thai and
# Greek, with a zero-width non-joiner, a combining accent and a surrogate pair.
MIXED = "오늘 naïve café에서 会議をします 我们明天见 مرحبا می\u200cخواهم שלום नमस्ते दुनिया Привет ёлка สวัสดีครับ Ελλάδα e\u0301 😀 끝."


# Nothing tells when the input method has followed a change of the focus. It takes a few milliseconds.
FOLLOWED = 0.2

def growing(text):
    """The interim texts of a recognizer that never changes its mind."""
    words = text.split(" ")
    return [" ".join(words[:n]) for n in range(1, len(words) + 1)]


def compact(text):
    return "".join(text.split())


def test_01_interim_text_is_visible_and_revised_in_place():
    with Session() as s:
        app, d = App(s, text="앞뒤"), Dictation(s)
        s.press(HOME)
        s.press(RIGHT)
        for interim in ("I want too", "I want two", "I want 두 잔", "I", "I want 두 杯の ビール"):
            d.interim(interim)
            app.expect("앞뒤", interim=interim)
        d.final("I want 두 杯の ビール.")
        app.expect("앞I want 두 杯の ビール.뒤")


def test_02_03_every_script_arrives_in_every_mode_of_the_input_method():
    with Session() as s:
        app, d = App(s), Dictation(s)
        done = ""
        for engine in (LATIN, HANGUL, ANTHY):
            s.engine(engine)
            for interim in growing(MIXED):
                d.interim(interim)
            app.expect(done, interim=MIXED)
            d.final(MIXED)
            app.expect(done + MIXED)
            s.type("\n")
            done += MIXED + "\n"
            app.expect(done)


def test_04_05_the_input_method_is_found_and_composes():
    # The other input method would be the first choice if nothing told which one is in use.
    with Session(methods={"a.desktop": "sh -c 'touch $HOME/wrong; exec sleep 1000'"}, env={"XMODIFIERS": "@im=fcitx"}) as s:
        app, d = App(s), Dictation(s)
        s.engine(HANGUL)
        s.type("gks")
        app.expect("", interim="한")
        s.type("rmf ")
        app.expect("한글 ")
        s.engine(ANTHY)
        s.type("nihongo")
        app.expect("한글 ", interim="にほんご")
        s.type(" \n")
        app.expect("한글 日本語")
        s.engine(HANGUL)
        s.type("gks")
        app.expect("한글 日本語", interim="한")
        d.final("dictated")
        app.expect("한글 日本語한dictated")
        assert not (s.home / "wrong").exists(), "started another input method"


def test_05_the_chosen_input_method_wins():
    # Neither the first by name nor the one that the environment names.
    with Session(config='input_method = "z.desktop"\n', methods={"z.desktop": "sh -c 'touch $HOME/chosen; exec sleep 1000'"},
                 env={"XMODIFIERS": "@im=fcitx"}) as s:
        until((s.home / "chosen").exists, "start of the chosen input method")


def test_05_a_missing_input_method_is_replaced_with_a_warning():
    s = Session(config='input_method = "gone.desktop"\n', env={"PATH": f"{ROOT}/bin:{os.environ['PATH']}"})
    (ROOT / "bin").mkdir(exist_ok=True)
    notify = ROOT / "bin/notify-send"
    notify.write_text('#!/bin/sh\necho "$@" >> ~/notifications\n')
    notify.chmod(0o755)
    with s:
        app = App(s)
        s.engine(HANGUL)
        s.type("gksrmf ")
        app.expect("한글 ")
        assert "gone.desktop" in (s.home / "notifications").read_text()
        assert "gone.desktop" in (s.dir / "kwin_wayland.log").read_text()


def random_keys(seed, count):
    pick = random.Random(seed)
    letters = [[KEYS[c]] for c in "qwertyuiopasdfghjklzxcvbnm"]
    others = [[SPACE]] * 5 + [[BACKSPACE]] * 4 + [[KEYS["\n"]], [LEFT], [RIGHT], [END], [KEYS[","]], [KEYS["1"]], [CTRL, SPACE]]
    return [pick.choice(letters if pick.random() < 0.75 else others) for _ in range(count)]


def test_09_the_proxy_does_not_change_typing():
    def typed(options):
        result = []
        with Session(**options) as s:
            app = App(s)
            for engine in (HANGUL, ANTHY):
                s.engine(engine)
                for keys in random_keys(engine, 300):
                    s.press(*keys)
                result.append(app.settled(1)[0])
        return result

    with ThreadPoolExecutor() as pool:
        direct, proxied, broken = pool.map(typed, ({"proxy": False}, {}, {"config": "input_method = [broken"}))
    assert any("가" <= c <= "힣" for c in direct[1]) and any("ぁ" <= c <= "ん" for c in direct[1]), f"nothing composed: {direct}"
    assert proxied == direct, f"\ndirect {direct}\nproxy  {proxied}"
    assert broken == direct, f"\ndirect {direct}\nbroken {broken}"


def test_09_typing_survives_a_killed_proxy():
    with Session() as s:
        app = App(s)
        s.engine(HANGUL)
        s.type("gksrmf ")
        app.expect("한글 ")
        [old] = s.processes("sorime-proxy")
        os.kill(old, signal.SIGKILL)
        until(lambda: s.processes("sorime-proxy") not in ([], [old]), "restart of the proxy")
        s.engine(HANGUL)
        s.type("gksrmf ")
        app.expect("한글 한글 ")
        d = Dictation(s)
        d.final("back")
        app.expect("한글 한글 back")


def test_09_11_typing_and_dictation_at_the_same_time():
    pick = random.Random(9)
    spoken = MIXED.replace("오늘", "today").replace("에서", "").replace("끝", "end")
    with Session() as s:
        app, d = App(s), Dictation(s)
        s.engine(HANGUL)
        for _ in range(4):
            before = app.settled()[0]
            events = [(d.interim, t) for t in growing(spoken)]
            for _ in range(8):
                events.insert(pick.randrange(1, len(events)), (s.type, "gksrmf "))
            for act, argument in events:
                act(argument)
                time.sleep(pick.choice((0, 0.01, 0.05)))
            d.final(spoken)
            now = app.settled(0.8)[0]
            assert now.startswith(before), f"{before!r} became {now!r}"
            new = compact(now[len(before):])
            assert "".join(c for c in new if "가" <= c <= "힣") == "한글" * 8, f"typing: {new}"
            assert "".join(c for c in new if not "가" <= c <= "힣") == compact(spoken), f"dictation: {new}"
            s.type("\n")


def test_10_existing_text_stays():
    before, after = "typed 글 テキスト ", " نص текст"
    with Session() as s:
        app, d = App(s, text=before + after), Dictation(s)
        s.press(HOME)
        for _ in before:
            s.press(RIGHT)
        d.interim("something long that vanishes")
        app.expect(before + after, interim="something long that vanishes")
        d.interim("")
        app.expect(before + after)
        d.final("one")
        app.expect(before + "one" + after)
        d.interim("two three")
        app.until(lambda: "three" in app.state["interim"][0], "interim")
        d.interim("two")
        # What was said stays when the listening program goes away.
        assert d.finish() == ""
        app.expect(before + "one two" + after)


def test_11_a_change_of_focus_loses_and_repeats_nothing():
    pick = random.Random(11)
    interims = growing(MIXED)
    with Session() as s:
        a, b, d = App(s, "A"), App(s, "B"), Dictation(s)
        # To another field of the window, and to another window.
        for change, app, field in ((lambda: a.focus(1), a, 1), (b.activate, b, 0)):
            for _ in range(5):
                app.activate()
                app.clear(field)
                a.activate()
                a.clear(0)
                time.sleep(FOLLOWED)
                at = pick.randrange(1, len(interims))
                for interim in interims[:at]:
                    d.interim(interim)
                a.expect("", interim=interims[at - 1])
                change()
                time.sleep(FOLLOWED)
                for interim in interims[at:]:
                    d.interim(interim)
                d.final(MIXED)
                app.until(lambda: compact(app.text(field)) == compact(MIXED[len(interims[at - 1]):]), "the rest")
                a.expect(interims[at - 1])


def words_during_the_change_of_focus(program, seed):
    """The words come while the application is busy with the click. Any of them may be final."""
    pick = random.Random(seed)
    words = MIXED.split(" ")
    with Session() as s:
        a, b, d = App(s, "A", program=program), App(s, "B", program=program), Dictation(s)
        for app, field in ((a, 1), (b, 0)):
            for _ in range(20):
                app.activate()
                app.clear(field)
                a.activate()
                a.clear(0)
                time.sleep(FOLLOWED)
                at, final = pick.randrange(1, len(words)), pick.choice((None, 0, 1, 2))
                start = 0
                for n in range(1, len(words) + 1):
                    if n - 1 == at:
                        s.click(*a.state["centers"][1]) if app is a else s.activate("B")
                    if final is not None and n == at + final or n == len(words):
                        d.final(" ".join(words[start:n]))
                        start = n
                    else:
                        d.interim(" ".join(words[start:n]))
                    time.sleep(pick.random() * 0.02)
                read = lambda: compact(a.text(0)) + compact(app.text(field))
                app.until(lambda: len(read()) >= len(compact(MIXED)), f"change before word {at}, final {final}: whole sentence", 5)
                app.settled(0.2)
                assert read() == compact(MIXED), f"change before word {at}, final {final}: {a.text(0)!r}, {app.text(field)!r}"


def test_11_words_during_the_change_of_focus_qt():
    words_during_the_change_of_focus("app.py", 1)


def test_11_words_during_the_change_of_focus_gtk():
    words_during_the_change_of_focus("app_gtk.py", 2)


def test_11_words_while_leaving_a_terminal():
    pick = random.Random(13)
    with Session() as s:
        app = App(s, "B")
        typed = s.home / "typed"
        s.run("konsole", "--separate", "-p", "tabtitle=terminal", "-p", "LocalTabTitleFormat=terminal", "-e", "sh", "-c", f"stty raw -echo; exec cat > {typed}")
        until(typed.exists, "terminal")
        app.until(lambda: app.state["focus"] is None, "focus on the terminal")
        s.engine(LATIN)
        d = Dictation(s)
        words = MIXED.split(" ")
        for _ in range(15):
            before = typed.read_text(), app.text()
            at = pick.randrange(1, len(words))
            for n, interim in enumerate(growing(MIXED)):
                if n == at:
                    s.activate("B")
                d.interim(interim)
                time.sleep(pick.random() * 0.02)
            d.final(MIXED)
            read = lambda: compact(typed.read_text()[len(before[0]):] + app.text()[len(before[1]):])
            until(lambda: len(read()) >= len(compact(MIXED)), lambda: f"change before word {at}: {read()}", 5)
            app.settled(0.2)
            assert read() == compact(MIXED), f"change before word {at}: {read()}"
            s.activate("terminal")
            app.until(lambda: app.state["focus"] is None, "focus on the terminal")
            time.sleep(FOLLOWED)


def test_11_words_between_two_views_of_a_terminal_are_not_lost():
    """Konsole does not tell what it has entered. A word may appear twice, but none may be missing."""
    pick = random.Random(14)
    words = [f"w{n}" for n in range(12)]
    with Session() as s:
        shell = s.home / "shell"
        shell.write_text("#!/bin/sh\nstty raw -echo\nexec cat > ~/view.$$\n")
        shell.chmod(0o755)
        profiles = s.home / ".local/share/konsole"
        profiles.mkdir()
        (profiles / "e2e.profile").write_text(f"[General]\nName=e2e\nParent=FALLBACK/\nCommand={shell}\n")
        (s.home / ".config/konsolerc").write_text("[Desktop Entry]\nDefaultProfile=e2e.profile\n")
        s.run("konsole", "--separate", "--fullscreen")
        views = lambda: list(s.home.glob("view.*"))
        until(lambda: len(views()) == 1, "terminal")
        s.engine(LATIN)
        s.press(CTRL, SHIFT, KEYS["9"])
        until(lambda: len(views()) == 2, "split view")
        d = Dictation(s)
        for _ in range(30):
            s.click(250, 350)
            time.sleep(FOLLOWED)
            before = {v: len(v.read_text()) for v in views()}
            at = pick.randrange(1, len(words))
            for i, interim in enumerate(growing(" ".join(words))):
                if i == at:
                    s.click(750, 350)
                d.interim(interim)
                time.sleep(pick.random() * 0.02)
            d.final(" ".join(words))
            entered = lambda: [v.read_text()[length:] for v, length in before.items()]
            until(lambda: set(words) <= set(re.findall(r"w\d+", " ".join(entered()))), lambda: f"change before word {at}: {entered()}", 5)


def test_11_a_key_in_the_middle_loses_and_repeats_nothing():
    with Session() as s:
        app, d = App(s), Dictation(s)
        s.engine(LATIN)
        done = ""
        words = MIXED.split(" ")
        for n in range(1, len(words)):
            spoken = " ".join(words[:n])
            d.interim(spoken)
            app.expect(done, interim=spoken)
            s.type("X")
            app.expect(done + spoken + "X")
            d.final(MIXED)
            app.expect(done + spoken + "X" + MIXED[len(spoken):])
            s.type("\n")
            done += spoken + "X" + MIXED[len(spoken):] + "\n"
            app.expect(done)


def test_11_without_a_field_the_text_comes_back():
    with Session() as s:
        d = Dictation(s)
        d.interim("오늘")
        d.final(MIXED)
        assert d.finish() == MIXED
        d = Dictation(s)
        d.final("waits")
        app = App(s)
        # Whether a space separates it from the text that was sent back is not the point here.
        app.until(lambda: app.text().strip() == "waits", "waiting text")
        assert d.finish() == ""
        assert app.settled()[0].strip() == "waits"


def test_11_a_final_text_is_acknowledged_once_it_is_in_a_field():
    with Session() as s:
        d = Dictation(s)
        d.ask()
        until(lambda: d.answers() == 1, "answer")
        d.final("one")
        d.final("two")
        time.sleep(0.3)
        assert d.answers() == 1, "acknowledged without a text field"
        app = App(s)
        until(lambda: d.answers() == 3, "acknowledgement")
        app.until(lambda: app.text().strip() == "one two", "text")
        d.interim("three")
        d.final("three")
        until(lambda: d.answers() == 4, "acknowledgement")
        d.interim("four")
        assert d.finish() == ""
        app.until(lambda: app.text().strip() == "one two three four", "text")


def test_11_a_killed_proxy_loses_no_final_text():
    """Acknowledged texts are there once. Texts without an answer are sent again. They may have been entered
    right before the crash and are there twice then."""
    pick = random.Random(12)
    with Session() as s:
        app = App(s)

        def deliver(texts, crash):
            """Returns the texts that were not acknowledged before the proxy was gone."""
            d = Dictation(s)
            try:
                d.ask()
                until(lambda: d.answers() == 1, "answer")
                crash and crash("before")
                for text in texts:
                    d.final(text)
                crash and crash("after")
                until(lambda: d.answers() == 1 + len(texts), "acknowledgements")
            except OSError:
                pass
            return texts[max(d.acknowledged - 1, 0):]

        said, again = [], set()
        # KWin gives up after five crashes in 20 seconds.
        for stop in (True, False, False):
            s.engine(HANGUL)
            [proxy] = s.processes("sorime-proxy")

            def crash(when):
                if when == "after":
                    time.sleep(pick.random() * 0.002)
                    os.kill(proxy, signal.SIGKILL)
                elif stop:
                    # It never reads the texts.
                    os.kill(proxy, signal.SIGSTOP)

            texts = [f"w{len(said) + n}" for n in range(20)]
            said += texts
            open_texts = deliver(texts, crash)
            assert open_texts or not stop, "acknowledged by a stopped proxy"
            # A new proxy does not know whether a space is missing behind the text before.
            entered = re.findall(r"w\d+", app.settled()[0])
            again.update(open_texts)
            wrong = [t for t in said if t not in again and entered.count(t) != 1]
            assert not wrong, f"acknowledged, but not there once: {wrong}, {entered}"
            while open_texts:
                open_texts = deliver(open_texts, None)
            app.until(lambda: set(re.findall(r"w\d+", app.text())) == set(said), "all texts")


def test_12_a_terminal_executes_nothing():
    with Session() as s:
        rc = s.home / "rc"
        rc.write_text("PS1='$ '; PROMPT_COMMAND='echo >> ~/prompts'\n")
        prompts = lambda: len((s.home / "prompts").read_text()) if (s.home / "prompts").exists() else 0
        s.run("konsole", "--separate", "-e", "bash", "--noprofile", "--rcfile", str(rc))
        until(lambda: prompts() == 1, "prompt")
        s.engine(HANGUL)
        d = Dictation(s)
        text = "touch 하나\rtouch two\x1b\rtouch \u2028三\u2029\x85четыре\x03\x04\x0f\t\x9b5\x7f\ntouch six\n"
        d.interim(text)
        d.final(text)
        d.final(" end")
        assert d.finish() == ""
        time.sleep(0.5)
        assert prompts() == 1, "a line was submitted"
        s.type("\n")
        until(lambda: prompts() == 2, "second prompt")
        time.sleep(0.3)
        assert prompts() == 2, "several lines were submitted"
        files = {p.name for p in s.home.iterdir()}
        # All in the one command that the user submitted.
        assert {"하나", "touch", "two", "三", "четыре", "end"} <= files, files


def test_password_fields_get_no_dictation():
    with Session() as s:
        app, d = App(s), Dictation(s)
        app.focus(2)
        s.engine(LATIN)
        s.type("secret")
        app.expect("secret", field=2)
        d.interim("오늘")
        d.interim("오늘 회의")
        d.final("오늘 회의 끝")
        time.sleep(0.5)
        app.expect("secret", field=2)
        s.type("x")
        app.expect("secretx", field=2)
        app.focus(0)
        app.expect("오늘 회의 끝")
        app.expect("secretx", field=2)


def main():
    tests = [(n, f) for n, f in globals().items() if n.startswith("test_") and (len(sys.argv) < 2 or any(a in n for a in sys.argv[1:]))]
    failed = 0
    for name, test in tests:
        start = time.monotonic()
        first = Session.count + 1
        try:
            test()
            result = "ok    "
        except Exception:
            failed += 1
            result = "FAILED"
            traceback.print_exc()
            for n in range(first, Session.count + 1):
                for log in sorted((ROOT / str(n)).glob("*.log")):
                    print(f"--- session {n}, {log.name}", *log.read_text(errors="replace").splitlines()[-15:], sep="\n")
        print(f"{result} {name} {time.monotonic() - start:.1f} s", flush=True)
    print(f"{len(tests) - failed} of {len(tests)} tests passed")
    sys.exit(failed > 0 or not tests)


main()
