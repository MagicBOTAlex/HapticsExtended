{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook3,
  cargo-tauri,
  nodejs,
  pnpm,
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

  # Default pnpm (12). lockfileVersion 9.0 is still the current format, so no
  # pin is needed -- pnpm 12 reads and preserves it unchanged.
  pnpmDeps = fetchPnpmDeps {
    inherit (finalAttrs) pname version src;
    fetcherVersion = 5;
    hash = "sha256-6NmRgTAsTt2jLqPMzDbLWFdsaEvuQUxseGxCdbSgtmY=";
  };

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook3
    cargo-tauri.hook
    nodejs
    # pnpmConfigHook does not propagate the pnpm binary itself.
    pnpm
    pnpmConfigHook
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

  # Under Wayland, GTK3 draws its own (Adwaita, GNOME-looking) titlebar. Running
  # through XWayland lets the compositor draw native decorations instead, so the
  # window matches KDE. --set-default: export GDK_BACKEND=wayland to override.
  #
  # WebKitGTK's DMA-BUF renderer fails to allocate GBM buffers on NVIDIA
  # ("Failed to create GBM buffer"), leaving the window solid grey. Disabling it
  # falls back to a renderer that works there.
  preFixup = ''
    gappsWrapperArgs+=(
      --set-default GDK_BACKEND x11
      --set-default WEBKIT_DISABLE_DMABUF_RENDERER 1
    )
  '';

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
