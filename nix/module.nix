self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.services.hapticsextended;
in
{
  options.services.hapticsextended = {
    enable = lib.mkEnableOption "the Haptics Extended OSC daemon";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.hapticsextended;
      defaultText = lib.literalExpression "hapticsextended.packages.\${system}.hapticsextended";
      description = "The hapticsextended package to run.";
    };

    settingsFile = lib.mkOption {
      type = lib.types.str;
      default = "%h/.config/hapticsextended/HapticExtendedSettings.json";
      description = ''
        Settings file the daemon reads and writes. systemd specifiers are
        expanded, so %h is the user's home directory.

        The daemon creates it with defaults if it does not exist. Routes live
        here, so this is the file the GUI edits when it attaches.
      '';
    };

    logFile = lib.mkOption {
      type = lib.types.str;
      default = "%h/.local/state/hapticsextended/HapticsExtended.log";
      description = "Appended log file.";
    };

    controlPort = lib.mkOption {
      type = lib.types.port;
      default = 9430;
      description = ''
        Loopback control API the GUI attaches to. Start the daemon once and the
        GUI will attach instead of starting a second OSC listener.
      '';
    };

    installDesktopItem = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Add the package to systemPackages so the GUI and its desktop entry are available.";
    };

    linger = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Enable systemd lingering for {option}`services.hapticsextended.users`,
        so the daemon runs without an active login session.

        The daemon only matters while VRChat is running, which implies a
        session, so this is off by default.
      '';
    };

    users = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "botmain" ];
      description = "Users to enable lingering for when {option}`linger` is set.";
    };
  };

  config = lib.mkIf cfg.enable {
    environment.systemPackages = lib.mkIf cfg.installDesktopItem [ cfg.package ];

    # A user service, not a system one: the daemon talks to VRChat on loopback
    # and the GUI attaches to it over the same user's control port.
    systemd.user.services.hapticsextended = {
      description = "Haptics Extended OSC daemon";
      documentation = [ "https://github.com/MagicBOTAlex/HapticsExtended" ];

      wantedBy = [ "default.target" ];
      after = [ "network.target" ];

      # Restart forever: a device coming and going should never leave the
      # daemon stopped.
      startLimitIntervalSec = 0;
      startLimitBurst = 0;

      serviceConfig = {
        Type = "simple";
        ExecStartPre = "${pkgs.coreutils}/bin/mkdir -p %h/.config/hapticsextended %h/.local/state/hapticsextended";
        ExecStart = lib.escapeShellArgs [
          (lib.getExe cfg.package)
          "--headless"
          "--settings"
          cfg.settingsFile
          "--control-port"
          (toString cfg.controlPort)
          "--log"
          cfg.logFile
        ];
        Restart = "always";
        RestartSec = 2;
      };
    };

    users.users = lib.mkIf cfg.linger (
      lib.genAttrs cfg.users (_: {
        linger = true;
      })
    );
  };
}
