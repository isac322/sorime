# Starts sorime-wake. The settings write its path into the autostart entry of the user. A path in
# the store is gone some time after an update, so the path in his profile replaces it. The entry
# has to have a whole path, because systemd may not know the profile when it reads the entry.
{
  writeText,
  runtimeShell,
  coreutils,
  gnugrep,
  gnused,
}:

writeText "sorime-wake" ''
  #!${runtimeShell}
  entry=''${XDG_CONFIG_HOME:-$HOME/.config}/autostart/sorime-wake.desktop
  if ${gnugrep}/bin/grep -qs '^Exec="/nix/store/' "$entry"; then
    found=$(command -v sorime-wake)
    # Not another installation, and not the store itself, as in `nix shell`.
    if [ "''${found#/nix/store/}" = "$found" ] && [ "$(${coreutils}/bin/readlink -f "$found")" = @out@/bin/sorime-wake ]; then
      ${gnused}/bin/sed -i "s|^Exec=.*|Exec=\"$found\"|" "$entry"
    fi
  fi
  exec @program@ "$@"
''
