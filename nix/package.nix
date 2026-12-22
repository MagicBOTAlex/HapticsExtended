{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook3,
  cargo-tauri,
  nodejs,
  pnpm_10,
  fetchPnpmDeps,
  pnpmConfigHook,
  copyDesktopItems,
  makeDesktopItem,
  glib-networking,
  glib,
  gtk3,
  webkitgtk_4_1,
  libsoup_3,
  openssl,
  cairo,
  gdk-pixbuf,
  pango,
  atk,
}:

rustPlatform.buildRustPackage (finalAttrs: {
  pname = "hapticsextended";
  version = "0.1.0";

  # Only what the build actually needs. Keeps node_modules, src-tauri/target,
  # firmware/.pio and the local settings file out of the store.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../package.json
      ../pnpm-lock.yaml
      ../svelte.config.js
      ../vite.config.js
      ../tsconfig.json
      ../src
      ../static
      (lib.fileset.difference ../src-tauri (
        lib.fileset.unions [
          (lib.fileset.maybeMissing ../src-tauri/target)
          (lib.fileset.maybeMissing ../src-tauri/HapticExtendedSettings.json)
        ]
      ))
    ];
  };

  cargoRoot = "src-tauri";
  buildAndTestSubdir = "src-tauri";
  cargoLock.lockFile = ../src-tauri/Cargo.lock;

  # Pinned to pnpm 10 on purpose: pnpm-lock.yaml is lockfileVersion 9.0, and
  # nixpkgs' default pnpm is now 12.
  pnpmDeps = (fetchPnpmDeps.override { pnpm = pnpm_10; }) {
    inherit (finalAttrs) pname version src;
    fetcherVersion = 5;
    hash = "sha256-aEhTQ75k2fs5tXQH2r0vHB3ZtDW2rwY4OI8qiwcNDwo=";
  };

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook3
    cargo-tauri.hook
    nodejs
    # The overridden hook does not propagate the pnpm binary itself, so it has
    # to be on PATH separately.
    pnpm_10
    (pnpmConfigHook.override { pnpm = pnpm_10; })
    copyDesktopItems
  ];

  buildInputs = [
    glib
    gtk3
    webkitgtk_4_1
    libsoup_3
    openssl
    cairo
    gdk-pixbuf
    pango
    atk
  ];

  # glib-networking provides the TLS backend libsoup needs; without it the
  # daemon's outgoing HTTP to the devices fails at runtime rather than at build.
  runtimeDependencies = [ glib-networking ];

  desktopItems = [
    (makeDesktopItem {
      name = "hapticsextended";
      exec = "hapticsextended";
      icon = "hapticsextended";
      desktopName = "Haptics Extended";
      genericName = "Haptics controller";
      comment = "OSC-driven haptics for VRChat";
      categories = [
        "Utility"
        "Game"
      ];
      startupWMClass = "hapticsextended";
      terminal = false;
    })
  ];

  postInstall = ''
    for size in 32 128; do
      install -Dm644 src-tauri/icons/''${size}x''${size}.png \
        "$out/share/icons/hicolor/''${size}x''${size}/apps/hapticsextended.png"
    done
    install -Dm644 src-tauri/icons/128x128@2x.png \
      "$out/share/icons/hicolor/256x256/apps/hapticsextended.png"
  '';

  meta = {
    description = "OSC-driven haptics for VRChat";
    homepage = "https://github.com/MagicBOTAlex/HapticsExtended";
    license = lib.licenses.mit;
    mainProgram = "hapticsextended";
    platforms = lib.platforms.linux;
  };
})
