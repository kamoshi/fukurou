{
  description = "Fukurou API Server";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  };

  outputs =
    { nixpkgs, ... }:
    let
      lib = nixpkgs.lib;

      serverSystem = "x86_64-linux";
      serverPkgs = import nixpkgs { system = serverSystem; };

      devSystems = [
        "x86_64-linux"
        "aarch64-darwin"
      ];

      fukurou = serverPkgs.rustPlatform.buildRustPackage {
        pname = "fukurou";
        version = "0.1.0";
        src = ./.;

        cargoLock.lockFile = ./Cargo.lock;

        nativeBuildInputs = with serverPkgs; [ pkg-config ];
        buildInputs = with serverPkgs; [ openssl sqlite ];
      };
    in
    {
      packages.${serverSystem} = {
        inherit fukurou;
        default = fukurou;
      };

      devShells = lib.genAttrs devSystems (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = with pkgs; [
              cargo
              rustc
              rustfmt
              rustPackages.clippy
              pkg-config
            ];
            buildInputs = with pkgs; [ sqlite ];
          };
        }
      );

      nixosModules.default =
        { config, lib, ... }:
        let
          cfg = config.services.fukurou;
        in
        {
          options.services.fukurou = {
            enable = lib.mkEnableOption "Fukurou Service";

            host = lib.mkOption {
              type = lib.types.str;
              default = "127.0.0.1";
              description = "Address to bind the external API listener to.";
            };

            port = lib.mkOption {
              type = lib.types.port;
              default = 3000;
              description = "Port to listen on.";
            };

            hostInternal = lib.mkOption {
              type = lib.types.str;
              default = "127.0.0.1";
              description = "Address to bind the internal API listener to.";
            };

            portInternal = lib.mkOption {
              type = lib.types.port;
              default = 3001;
              description = "Port to listen on. (internal)";
            };

            envFile = lib.mkOption {
              type = lib.types.path;
              default = "/var/lib/fukurou/secrets.env";
              description = "Path to environment file.";
            };
          };

          config = lib.mkIf cfg.enable {
            systemd.services.fukurou = {
              description = "Fukurou Daemon";
              wantedBy = [ "multi-user.target" ];
              after = [ "network-online.target" ];
              wants = [ "network-online.target" ];

              serviceConfig = {
                ExecStart = "${fukurou}/bin/fukurou";
                StateDirectory = "fukurou";
                DynamicUser = true;
                MemoryMax = "64M";
                UMask = "0077";

                EnvironmentFile = cfg.envFile;
                Environment = [
                  "HOST=${toString cfg.host}"
                  "PORT=${toString cfg.port}"
                  "HOST_INTERNAL=${toString cfg.hostInternal}"
                  "PORT_INTERNAL=${toString cfg.portInternal}"
                ];

                Restart = "always";
                RestartSec = "10s";

                # Capabilities
                CapabilityBoundingSet = "";
                NoNewPrivileges = true;

                # Filesystem
                ProtectSystem = "strict";
                ProtectHome = true;
                PrivateTmp = true;
                PrivateDevices = true;

                # Kernel protection
                ProtectClock = true;
                ProtectKernelLogs = true;
                ProtectKernelModules = true;
                ProtectKernelTunables = true;
                ProtectControlGroups = true;
                ProtectHostname = true;

                # Process isolation
                ProtectProc = "invisible";
                ProcSubset = "pid";
                PrivateUsers = true;

                # Execution restrictions
                LockPersonality = true;
                MemoryDenyWriteExecute = true;
                SystemCallArchitectures = "native";

                # Restrict namespaces
                RestrictNamespaces = [
                  "~cgroup"
                  "~ipc"
                  "~net"
                  "~mnt"
                  "~uts"
                  "~user"
                  "~pid"
                ];

                # Restrict networking
                RestrictAddressFamilies = [
                  "AF_INET"
                  "AF_INET6"
                  "AF_UNIX"
                ];

                # Resource and scheduling restrictions
                RestrictRealtime = true;
                RestrictSUIDSGID = true;
              };
            };
          };
        };
    };
}
