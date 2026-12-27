#!/usr/bin/env bash
# Rules of INVARIANTS.md that the sources show without running. Prints every breach.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
failed=0

breach() { # invariant, explanation, places
    printf 'invariant %s: %s\n%s\n\n' "$1" "$2" "$3" >&2
    failed=1
}

# Fails if a pattern is found: invariant, explanation, Perl pattern, paths...
never() {
    local number=$1 why=$2 pattern=$3 found
    shift 3
    found=$(git grep --untracked -nIP -e "$pattern" -- "$@" ':!tests/check.sh') && breach "$number" "$why" "$found"
}

never 2 'words of one script only; use text.rs' 'is_ascii_alpha|is_ascii_punct|eq_ignore_ascii_case' 'dictate/src/*.rs' 'local/src/*.rs' 'proxy/src/*.rs' ':!dictate/src/secret.rs'
never 2 'a language in the code; languages belong into languages.rs' '"[a-z]{2}-[A-Z]{2}"' 'dictate/src/main.rs' 'dictate/src/catalog.rs' 'local/src' 'proxy/src' 'settings/src' 'settings/qml'
never 3 'synthetic keys depend on the typing mode' 'ydotool|wtype|xdotool|virtual_keyboard|fake_input|uinput' '*.rs' '*.toml'
never 10 'deletes text of the user' 'send_delete_surrounding_text|send_keysym' 'proxy/src'
never 13 'the proxy sees every key and must not reach a network or record text' 'tokio|ureq|tungstenite|TcpStream|UdpSocket|connection::|fs::write|log::\w+!\(.*\btext\b' 'proxy/src' 'proxy/Cargo.toml'
never 13 'recognition on this computer must not reach a network' 'ureq|tungstenite|TcpStream|UdpSocket|connection::' 'local/src' 'local/Cargo.toml'
never 13 'what always listens must not reach a network or store sound' 'ureq|tungstenite|TcpStream|UdpSocket|connection::|\.download\(|fs::write|File::create' 'wake/src' 'wake/Cargo.toml'
never 13 'secrets and words in process arguments are visible to others' 'args?\(.*(api_key|&key|serde_json)' '*.rs'
never 17 'the home directory of a person' '/home/(?!e2e\b)\w+|/Users/\w+' .
never 17 'looks like a secret' 'sk-[A-Za-z0-9_-]{16,}|AIza[0-9A-Za-z_-]{30,}|xai-[A-Za-z0-9]{20,}|BEGIN [A-Z ]*PRIVATE KEY' .

# Names that must not be published, one per line. The list itself stays out of the repository.
private=$(git rev-parse --git-path info/private-words)
if [ -s "$private" ]; then
    found=$(git grep --untracked -nIiF -f "$private" -- .) && breach 17 'a private name' "$found"
    found=$(git log --format='%h %B' | grep -iF -f "$private") && breach 17 'a private name in a commit message' "$found"
fi

# Whatever talks to a service is in one of these.
found=$(git grep --untracked -lP 'ureq::|connect_async|TcpStream::connect' -- '*.rs' | grep -vxE 'dictate/src/(connection|models)\.rs')
[ -z "$found" ] || breach 13 'a new way into the network' "$found"

found=$(git ls-files --cached --others --exclude-standard | grep -vE '^tests/' | grep -E '\.(py|js|ts|cpp|cc|c|go|java|sh)$')
[ -z "$found" ] || breach 15 'the programs are written in Rust' "$found"
grep -q '^MIT License' LICENSE || breach 15 'the license is MIT' LICENSE

# Each invariant that a test can check has one.
tests=$(git grep --untracked -hoE 'fn inv[0-9_inv]+_|def test_[0-9_]+' -- '*.rs' 'tests/*.py' | grep -oE '[0-9]{2}')
for number in 01 02 03 04 05 06 07 08 09 10 11 12 13; do
    grep -qx "$number" <<<"$tests" || breach "$number" 'no test is named after it' "inv${number}_..."
done

# Translations: up to date and complete.
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
make -s pot POT="$work/new.pot"
strings() { msgcat --no-location --sort-output "$1" | grep -v '^"POT-Creation-Date'; }
diff <(strings po/sorime.pot) <(strings "$work/new.pot") >"$work/diff" || breach 16 'run `make po`' "$(cat "$work/diff")"
for catalog in po/*.po; do
    missing=$(msgattrib --untranslated "$catalog"; msgattrib --only-fuzzy "$catalog")
    [ -z "$missing" ] || breach 16 "untranslated in $catalog" "$missing"
    msgfmt --check-format -o /dev/null "$catalog" || failed=1
done

[ $failed = 0 ] && echo 'The static rules hold.'
exit $failed
