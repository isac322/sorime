#!/usr/bin/env bash
# Installs an Arch package and starts its programs. Changes the system, so run it in a container:
#
#   docker run --rm -v "$PWD:/src:ro" archlinux:base /src/tests/package.sh /src/dist/sorime-*.pkg.tar.zst
set -euo pipefail

fail() {
    echo "FAILED: $*" >&2
    exit 1
}

# The oldest processor that the package is for.
case $1 in
  *-x86_64_v3.pkg.*) emulator='qemu-x86_64 -cpu Haswell' ;;
  *-x86_64.pkg.*) emulator='qemu-x86_64 -cpu qemu64' ;;
  *-aarch64.pkg.*) emulator='qemu-aarch64 -cpu cortex-a53' ;;
  *) fail "unknown processor: $1" ;;
esac

# The container already isolates pacman, and does not let it do so itself.
sed -i 's/^\[options\]$/&\nDisableSandbox/' /etc/pacman.conf
pacman -Syu --noconfirm >/dev/null
pacman -U --noconfirm "$1" >/dev/null

for program in sorime sorime-proxy sorime-settings sorime-local; do
    libraries=$(ldd "/usr/bin/$program")
    ! grep 'not found' <<<"$libraries" || fail "$program lacks a library"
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

# Before it reports R, sorime-local recognizes a second of silence. Wrong compiler options end this with an illegal instruction.
pacman -S --noconfirm --needed qemu-user >/dev/null
model=$HOME/tiny.gguf
curl -sSfL --retry 3 -o "$model" https://huggingface.co/handy-computer/whisper-tiny-gguf/resolve/1bd61cda36bbd22c88fc5a33842498a6e1d30f45/whisper-tiny-Q8_0.gguf
sha256sum --quiet -c <<<"325b9c7997cd1eff81ef709d55766565e71be696130cc3a3d444713798706834  $model"
job='{"model":"'$model'","languages":[],"words":[],"prompt":null,"clean":false,"interim":true,"silence_ms":500,"interval_ms":500,"device":"cpu"}'
output=$(timeout 600 $emulator /usr/bin/sorime-local <<<"$job" 2>&1) || fail "sorime-local with $emulator: $output"
grep -qx R <<<"$output" || fail "sorime-local with $emulator: $output"

echo "$(basename "$1") works."
