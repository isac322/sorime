#!/usr/bin/env bash
# Installs an Arch package and starts its programs. Changes the system, so run it in a container:
#
#   docker run --rm -v "$PWD:/src:ro" archlinux:base /src/tests/package.sh /src/dist/sorime-*.pkg.tar.zst
set -euo pipefail

fail() {
    echo "FAILED: $*" >&2
    exit 1
}

# The container already isolates pacman, and does not let it do so itself.
sed -i 's/^\[options\]$/&\nDisableSandbox/' /etc/pacman.conf
pacman -Syu --noconfirm >/dev/null
pacman -U --noconfirm "$1" >/dev/null

for program in sorime sorime-proxy sorime-settings sorime-local; do
    libraries=$(ldd "/usr/bin/$program")
    ! grep 'not found' <<<"$libraries" || fail "$program lacks a library"
done
for library in /usr/lib/sorime/*; do
    libraries=$(ldd "$library")
    ! grep 'not found' <<<"$libraries" || fail "$library lacks a library"
done
for program in sorime sorime-proxy sorime-settings; do
    grep -q "^Exec=/usr/bin/$program\$" "/usr/share/applications/$program.desktop" || fail "$program.desktop"
done
# The image of Arch does not install translations, but the package has to contain them.
tar -tf "$1" | grep -q '^usr/share/locale/ko/LC_MESSAGES/sorime.mo$' || fail 'no translations'
for program in kde-inhibit kreadconfig6 kwriteconfig6 notify-send pactl pw-record secret-tool wl-copy; do
    command -v "$program" >/dev/null || fail "$program is not a dependency"
done

export XDG_RUNTIME_DIR HOME QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software QT_FORCE_STDERR_LOGGING=1
XDG_RUNTIME_DIR=$(mktemp -d)
HOME=$(mktemp -d)
systemd-machine-id-setup >/dev/null 2>&1
# Asks for no API key.
install -Dm644 /dev/stdin "$HOME/.config/sorime.toml" <<<'provider = "local"'

# Each of them ends at the first thing that a container does not have.
output=$(sorime 2>&1) && fail 'sorime works without KWin?'
grep -q 'not connected to KWin' <<<"$output" || fail "sorime: $output"
output=$(sorime-local 2>&1 </dev/null) && fail 'sorime-local works without a task?'
grep -q 'started by sorime' <<<"$output" || fail "sorime-local: $output"

status=0
output=$(timeout 15 dbus-run-session sorime-settings 2>&1) || status=$?
[ $status = 124 ] || fail "sorime-settings ended with $status: $output"
! grep -E 'is not installed|is not a type|failed to load|unavailable' <<<"$output" || fail 'sorime-settings has no window'

# Processors from the oldest on, and the code that has to be chosen for them. The emulator has no AVX-512.
case $1 in
    *-x86_64.pkg.*)
        emulator=qemu-x86_64
        processors='qemu64:x64 Nehalem:sse42 SandyBridge:sandybridge IvyBridge:ivybridge Haswell:haswell'
        ;;
    *-aarch64.pkg.*)
        emulator=qemu-aarch64
        processors='cortex-a53:armv8.0_1 cortex-a76:armv8.2_2 a64fx:armv8.2_3 neoverse-v1:armv8.6_1 neoverse-n2:armv8.6_2'
        ;;
    *) fail "unknown processor: $1" ;;
esac
pacman -S --noconfirm --needed qemu-user >/dev/null
model=$HOME/tiny.gguf
curl -sSfL --retry 3 -o "$model" https://huggingface.co/handy-computer/whisper-tiny-gguf/resolve/1bd61cda36bbd22c88fc5a33842498a6e1d30f45/whisper-tiny-Q8_0.gguf
sha256sum --quiet -c <<<"325b9c7997cd1eff81ef709d55766565e71be696130cc3a3d444713798706834  $model"
job='{"model":"'$model'","languages":[],"words":[],"prompt":null,"clean":false,"interim":true,"silence_ms":500,"interval_ms":500,"device":"cpu"}'
for processor in $processors; do
    name=${processor%:*}
    # Before it reports R, sorime-local recognizes a second of silence. Code for a newer processor ends that.
    output=$(LD_DEBUG=files timeout 600 $emulator -cpu "$name" /usr/bin/sorime-local <<<"$job" 2>"$HOME/log") ||
        fail "sorime-local on $name: $output $(tail -n 3 "$HOME/log")"
    grep -qx R <<<"$output" || fail "sorime-local on $name: $output"
    # All are loaded to compare them, and the best once more.
    chosen=$(sed -n 's/.*calling init: .*libggml-cpu-\(.*\)\.so$/\1/p' "$HOME/log" | tail -n 1)
    [ "$chosen" = "${processor#*:}" ] || fail "$name uses the code for $chosen, not for ${processor#*:}"
    echo "$name: $chosen"
done

echo "$(basename "$1") works."
