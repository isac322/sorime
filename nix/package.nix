{
  lib,
  stdenv,
  callPackage,
  rustPlatform,
  cargo,
  rustc,
  aws-lc,
  cmake,
  gettext,
  pkg-config,
  shaderc,
  spirv-headers,
  vulkan-headers,
  vulkan-loader,
  onnxruntime,
  kdePackages,
  qt6,
  libnotify,
  libsecret,
  pipewire,
  wl-clipboard,
}:

let
  # The build of the settings expects all of Qt in one place.
  qtEnv = qt6.env "qt-for-sorime" [ qt6.qtdeclarative ];
in
stdenv.mkDerivation {
  pname = "sorime";
  inherit ((lib.importTOML ../Cargo.toml).workspace.package) version;

  src = lib.cleanSource ../.;
  cargoDeps = rustPlatform.importCargoLock { lockFile = ../Cargo.lock; };

  __structuredAttrs = true;
  strictDeps = true;

  # A wrapper would change the name of the process, by which the others know a dictation. So the
  # programs call their helpers by path.
  postPatch = ''
    replaceCommand() {
      local files
      mapfile -t files < <(grep -rlF "Command::new(\"$1\")" --include='*.rs' dictate proxy settings train wake)
      substituteInPlace "''${files[@]}" --replace-fail "Command::new(\"$1\")" "Command::new(\"$2\")"
    }
    replaceCommand kde-inhibit ${lib.getExe' kdePackages.kde-cli-tools "kde-inhibit"}
    replaceCommand kreadconfig6 ${lib.getExe' kdePackages.kconfig "kreadconfig6"}
    replaceCommand kwriteconfig6 ${lib.getExe' kdePackages.kconfig "kwriteconfig6"}
    replaceCommand notify-send ${lib.getExe libnotify}
    replaceCommand pw-dump ${lib.getExe' pipewire "pw-dump"}
    replaceCommand pw-record ${lib.getExe' pipewire "pw-record"}
    replaceCommand secret-tool ${lib.getExe' libsecret "secret-tool"}
    replaceCommand wl-copy ${lib.getExe' wl-clipboard "wl-copy"}
  '';

  nativeBuildInputs = [
    cargo
    cmake
    gettext
    pkg-config
    qt6.wrapQtAppsHook
    rustPlatform.cargoSetupHook
    rustc
    shaderc
  ];

  buildInputs = [
    aws-lc
    kdePackages.kdeclarative
    kdePackages.kirigami
    kdePackages.kirigami-addons
    kdePackages.qqc2-desktop-style
    onnxruntime
    qt6.qtbase
    qt6.qtdeclarative
    qt6.qtwayland
    spirv-headers
    vulkan-headers
    vulkan-loader
  ];

  env = {
    ORT_LIB_LOCATION = "${lib.getLib onnxruntime}/lib";
    ORT_PREFER_DYNAMIC_LINK = "1";
  };

  # CMake is only for a dependency of the local models.
  dontUseCmakeConfigure = true;

  makeFlags = [
    "PREFIX=${placeholder "out"}"
    # Otherwise the local models would run only on processors like that of the builder.
    "EVERY_PROCESSOR=1"
  ];

  # The hook of qtbase sets it too, after env.
  preBuild = ''
    export QMAKE=${qtEnv}/bin/qmake
  '';

  dontWrapQtApps = true;

  postFixup = ''
    # Keeps the development files of Qt out of the closure.
    patchelf --set-rpath "$(
      patchelf --print-rpath $out/bin/sorime-settings |
        sed 's|${qtEnv}/lib|${lib.getLib qt6.qtbase}/lib:${lib.getLib qt6.qtdeclarative}/lib|'
    )" $out/bin/sorime-settings
    wrapQtApp $out/bin/sorime-settings
    # Loaded at run time.
    patchelf --add-rpath ${lib.makeLibraryPath [ vulkan-loader ]} $out/bin/sorime-train

    mv $out/bin/sorime-wake $out/bin/.sorime-wake-wrapped
    substitute ${callPackage ./wake-launcher.nix { }} $out/bin/sorime-wake \
      --subst-var out --subst-var-by program $out/bin/.sorime-wake-wrapped
    chmod +x $out/bin/sorime-wake
  '';

  meta = {
    description = "Live voice dictation for KDE Plasma on Wayland";
    homepage = "https://github.com/isac322/sorime";
    changelog = "https://github.com/isac322/sorime/releases";
    license = lib.licenses.mit;
    mainProgram = "sorime-settings";
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
  };
}
