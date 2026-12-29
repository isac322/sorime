#!/usr/bin/env bash
# Installs the archive of a release as the README says and starts its programs. Changes the system, so
# run it in a container of a distribution that the README names:
#
#   docker run --rm -v "$PWD:/src:ro" debian:trixie /src/tests/dist.sh /src/dist/sorime-*.tar.gz
#
# With --processors after the file, on Debian, it also tries local models on emulated processors.
set -euo pipefail

fail() {
    echo "FAILED: $*" >&2
    exit 1
}

readme="$(dirname "$0")/../README.md"
command_of() { # start of a line in the README
    local line
    line=$(grep "^sudo $1" "$readme" | tail -n 1) || fail "the README has no: sudo $1"
    line=${line%%  #*}
    echo "${line#sudo }"
}

export DEBIAN_FRONTEND=noninteractive
. /etc/os-release
case "$ID ${ID_LIKE:-}" in
    *debian*) apt-get update -qq; install=$(command_of 'apt install'); install=${install/install/install -qq --yes} ;;
    *fedora*) install=$(command_of 'dnf install'); install=${install/install/install --quiet --assumeyes} ;;
    *suse*) install=$(command_of 'zypper install'); install=${install/install/--quiet --non-interactive install}; install+=' tar gzip' ;;
    *arch*) pacman -Syu --noconfirm >/dev/null; install=$(command_of 'pacman -S'); install+=' --noconfirm' ;;
    *) fail "unknown distribution: $ID" ;;
esac
$install >/tmp/log 2>&1 || fail "$install: $(tail -n 5 /tmp/log)"

before=$(find /usr/local ! -type d | sort)
rights=$(stat -c '%a %U %n' /usr/local /usr/local/*)
unpack=$(command_of 'tar')
cd "$(dirname "$1")"
eval "${unpack/sorime-*.tar.gz/$(basename "$1")}"
[ "$rights" = "$(stat -c '%a %U %n' /usr/local /usr/local/* | grep -Fx "$rights")" ] || fail 'rights of directories changed'
cd /
PATH=/usr/local/bin:$PATH

for program in sorime sorime-proxy sorime-settings sorime-local sorime-wake sorime-train; do
    libraries=$(ldd "/usr/local/bin/$program")
    ! grep 'not found' <<<"$libraries" || fail "$program lacks a library"
done
for library in /usr/local/lib/sorime/*; do
    libraries=$(ldd "$library" 2>/dev/null)
    ! grep 'not found' <<<"$libraries" || fail "$library lacks a library"
done
for program in sorime sorime-proxy sorime-settings; do
    grep -q "^Exec=/usr/local/bin/$program\$" "/usr/local/share/applications/$program.desktop" || fail "$program.desktop"
done
[ -f /usr/local/share/locale/ko/LC_MESSAGES/sorime.mo ] || fail 'no translations'
[ -f /usr/local/share/icons/hicolor/scalable/status/sorime-microphone.svg ] || fail 'no icons'
for program in kde-inhibit kreadconfig6 kwriteconfig6 notify-send pw-dump pw-record secret-tool wl-copy; do
    command -v "$program" >/dev/null || fail "$program is not a dependency"
done

export XDG_RUNTIME_DIR HOME QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1
XDG_RUNTIME_DIR=$(mktemp -d)
HOME=$(mktemp -d)
[ -s /etc/machine-id ] || echo 0123456789abcdef0123456789abcdef >/etc/machine-id
# Asks for no API key.
install -Dm644 /dev/stdin "$HOME/.config/sorime.toml" <<<'provider = "local"'

# Only for this test: a desktop already has a session bus.
command -v dbus-run-session >/dev/null ||
    case $ID in
        fedora) dnf install --quiet --assumeyes dbus-daemon ;;
        opensuse*) zypper --quiet --non-interactive install dbus-1-daemon ;;
    esac >/dev/null 2>&1

# Each of them ends at the first thing that a container does not have.
output=$(sorime 2>&1) && fail 'sorime works without KWin?'
grep -q 'not connected to KWin' <<<"$output" || fail "sorime: $output"
output=$(sorime-local 2>&1 </dev/null) && fail 'sorime-local works without a task?'
grep -q 'started by sorime' <<<"$output" || fail "sorime-local: $output"

status=0
output=$(timeout 15 dbus-run-session sorime-settings 2>&1) || status=$?
[ $status = 124 ] || fail "sorime-settings ended with $status: $output"
! grep -E 'is not installed|is not a type|failed to load|unavailable' <<<"$output" || fail 'sorime-settings has no window'

if [ "${2:-}" = --processors ]; then
    # Processors from the oldest on, and the code that has to be chosen for them. The emulator has no AVX-512.
    case $1 in
        *-x86_64-*)
            emulator=qemu-x86_64
            processors='qemu64:x64 Nehalem:sse42 SandyBridge:sandybridge IvyBridge:ivybridge Haswell:haswell'
            ;;
        *-aarch64-*)
            emulator=qemu-aarch64
            processors='cortex-a53:armv8.0_1 cortex-a76:armv8.2_2 neoverse-v1:armv8.6_1 neoverse-n2:armv8.6_2 max:armv9.2_2'
            ;;
        *) fail "unknown processor: $1" ;;
    esac
    apt-get install -qq --yes qemu-user curl >/dev/null 2>&1
    model=$HOME/tiny.gguf
    curl -sSfL --retry 3 -o "$model" https://huggingface.co/handy-computer/whisper-tiny-gguf/resolve/1bd61cda36bbd22c88fc5a33842498a6e1d30f45/whisper-tiny-Q8_0.gguf
    sha256sum --quiet -c <<<"325b9c7997cd1eff81ef709d55766565e71be696130cc3a3d444713798706834  $model"
    job='{"model":"'$model'","languages":[],"words":[],"prompt":null,"clean":false,"interim":true,"silence_ms":500,"interval_ms":500,"device":"cpu"}'
    for processor in $processors; do
        name=${processor%:*}
        # Before it reports R, sorime-local recognizes a second of silence. Code for a newer processor ends that.
        output=$(LD_DEBUG=files timeout 600 $emulator -cpu "$name" /usr/local/bin/sorime-local <<<"$job" 2>"$HOME/log") ||
            fail "sorime-local on $name: $output $(tail -n 3 "$HOME/log")"
        grep -qx R <<<"$output" || fail "sorime-local on $name: $output"
        # All are loaded to compare them, and the best once more.
        chosen=$(sed -n 's/.*calling init: .*libggml-cpu-\(.*\)\.so$/\1/p' "$HOME/log" | tail -n 1)
        [ "$chosen" = "${processor#*:}" ] || fail "$name uses the code for $chosen, not for ${processor#*:}"
        echo "$name: $chosen"
    done
fi

remove=$(command_of 'rm')
eval "$remove"
[ "$before" = "$(find /usr/local ! -type d | sort)" ] || fail "the README leaves behind: $(find /usr/local ! -type d)"

echo "$(basename "$1") works on $PRETTY_NAME."
