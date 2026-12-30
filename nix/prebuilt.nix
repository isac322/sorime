# The programs of the newest release, as GitHub built them. SHA256SUMS is a file of that release, which
# `release.yml` puts into the branch `release`.
{
  lib,
  stdenv,
  fetchurl,
  callPackage,
  autoPatchelfHook,
  vulkan-loader,
  kdePackages,
  qt6,
  libnotify,
  libsecret,
  pipewire,
  wl-clipboard,
}:

let
  files = lib.filter (file: file != null) (
    map (builtins.match "([0-9a-f]+)  (sorime-(.+)-([^-]+-linux)\\.tar\\.gz)") (
      lib.splitString "\n" (lib.readFile ./SHA256SUMS)
    )
  );
  file = lib.findFirst (
    file: lib.elemAt file 3 == stdenv.hostPlatform.system
  ) (throw "Sorime has no programs for ${stdenv.hostPlatform.system}") files;
  version = lib.elemAt file 2;

  # What the programs start by name. The programs of the user come first.
  helpers = lib.makeBinPath [
    kdePackages.kconfig
    kdePackages.kde-cli-tools
    libnotify
    libsecret
    pipewire
    wl-clipboard
  ];
in
stdenv.mkDerivation {
  pname = "sorime-prebuilt";
  inherit version;

  src = fetchurl {
    url = "https://github.com/isac322/sorime/releases/download/v${version}/${lib.elemAt file 1}";
    sha256 = lib.elemAt file 0;
  };

  __structuredAttrs = true;
  strictDeps = true;

  nativeBuildInputs = [
    autoPatchelfHook
    qt6.wrapQtAppsHook
  ];

  buildInputs = [
    kdePackages.kdeclarative
    kdePackages.kirigami
    kdePackages.kirigami-addons
    kdePackages.qqc2-desktop-style
    qt6.qtbase
    qt6.qtdeclarative
    qt6.qtwayland
    (lib.getLib stdenv.cc.cc)
    vulkan-loader
  ];

  # Loaded at run time.
  runtimeDependencies = [ vulkan-loader ];

  dontConfigure = true;
  dontBuild = true;
  # It was stripped for the release.
  dontStrip = true;

  installPhase = ''
    runHook preInstall
    mkdir $out
    cp -r bin lib share $out
    substituteInPlace $out/share/applications/*.desktop --replace-fail /usr/local/bin $out/bin

    # The others know a dictation by the name of its process, which a wrapper in the same directory
    # would change. It looks for the local models and the translations around itself.
    mkdir -p $out/libexec/sorime/bin
    mv $out/bin/sorime $out/libexec/sorime/bin
    ln -s $out/bin/sorime-local $out/libexec/sorime/bin
    ln -s $out/lib $out/share $out/libexec/sorime
    runHook postInstall
  '';

  dontWrapQtApps = true;

  postFixup = ''
    makeWrapper $out/libexec/sorime/bin/sorime $out/bin/sorime --suffix PATH : ${helpers}
    for program in proxy train wake; do
      wrapProgram $out/bin/sorime-$program --suffix PATH : ${helpers}
    done
    wrapQtApp $out/bin/sorime-settings --suffix PATH : ${helpers}

    mv $out/bin/sorime-wake $out/bin/.sorime-wake-helpers
    substitute ${callPackage ./wake-launcher.nix { }} $out/bin/sorime-wake \
      --subst-var out --subst-var-by program $out/bin/.sorime-wake-helpers
    chmod +x $out/bin/sorime-wake
  '';

  meta = {
    description = "Live voice dictation for KDE Plasma on Wayland (programs of the release)";
    homepage = "https://github.com/isac322/sorime";
    changelog = "https://github.com/isac322/sorime/releases/tag/v${version}";
    license = lib.licenses.mit;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    mainProgram = "sorime-settings";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}
