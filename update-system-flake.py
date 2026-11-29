#!/usr/bin/env python3
"""Make lights-out-daemon start reliably at boot.

Patches the lights-out-daemon block in /etc/nixos/flake.nix:
  - Restart = "always" (was "on-failure") so a clean exit still comes back
  - startLimitIntervalSec = 0 so systemd never gives up for good
  - adds a boot-only timer that starts the daemon if its boot job didn't run

Run this from a terminal OUTSIDE the Claude desktop app -- inside the app
/etc/nixos is a read-only bind mount. You own the file (644), so no sudo:

    python3 update-system-flake.py
    sudo nixos-rebuild switch --flake /etc/nixos

It verifies the expected text appears exactly once and otherwise changes
nothing, so re-running it after a successful patch is a safe no-op.
"""
import sys

PATH = "/etc/nixos/flake.nix"

OLD = '''      # Service 2: Temperature daemon (long-running)
      systemd.services.lights-out-daemon = let
        pkg = lights-out.packages.${System}.default;
      in {
        description = "MSI CORELIQUID Quiet and Balanced cooling";
        wantedBy = [ "multi-user.target" ];
        after = [ "lights-out.service" "power-profiles-daemon.service" ];
        wants = [ "power-profiles-daemon.service" ];
        serviceConfig = {
          Type = "simple";
          ExecStart = "${pkg}/bin/lights-out daemon";
          ExecStopPost = "${pkg}/bin/lights-out fan full";
          Restart = "on-failure";
          RestartSec = 2;
          RuntimeDirectory = "lights-out";
          RuntimeDirectoryPreserve = "restart";
        };
      };
'''

NEW = '''      # Service 2: Temperature daemon (long-running)
      systemd.services.lights-out-daemon = let
        pkg = lights-out.packages.${System}.default;
      in {
        description = "MSI CORELIQUID Quiet and Balanced cooling";
        wantedBy = [ "multi-user.target" ];
        after = [ "lights-out.service" "power-profiles-daemon.service" ];
        wants = [ "power-profiles-daemon.service" ];
        # ExecStopPost pins the cooler at Full, so a stopped daemon means fans
        # at full speed until something starts it again. Restart after clean
        # exits too, and never let the start-rate limiter give up for good.
        startLimitIntervalSec = 0;
        serviceConfig = {
          Type = "simple";
          ExecStart = "${pkg}/bin/lights-out daemon";
          ExecStopPost = "${pkg}/bin/lights-out fan full";
          Restart = "always";
          RestartSec = 2;
          RuntimeDirectory = "lights-out";
          RuntimeDirectoryPreserve = "restart";
        };
      };

      # Boot safety net. On 2026-10-21 the daemon's boot job silently never
      # ran: unit enabled, ordering deps met at 38s, nothing failed, and no
      # journal entries at all -- yet it only came up when started by hand
      # five minutes in, with the cooler screaming the whole time. The root
      # cause is still unknown: journalctl here is 260.5 and cannot read the
      # journals systemd 261.3 writes, so the boot logs are lost. Re-assert
      # the daemon shortly after boot. Deliberately boot-only, so that it
      # never fights a deliberate `systemctl stop`.
      systemd.services.lights-out-daemon-ensure = {
        description = "Ensure the lights-out cooling daemon is running";
        path = [ pkgs.systemd ];
        serviceConfig.Type = "oneshot";
        script = \'\'
          if systemctl is-active --quiet lights-out-daemon.service; then
            exit 0
          fi

          echo "lights-out-daemon is not running; starting it"
          systemctl start --no-block lights-out-daemon.service
        \'\';
      };

      systemd.timers.lights-out-daemon-ensure = {
        description = "Check just after boot that lights-out-daemon came up";
        wantedBy = [ "timers.target" ];
        timerConfig = {
          # multi-user.target is reached around 38s on this machine.
          OnBootSec = "45s";
          AccuracySec = "5s";
          Unit = "lights-out-daemon-ensure.service";
        };
      };
'''

src = open(PATH).read()

if "lights-out-daemon-ensure" in src:
    sys.exit("Already patched (found lights-out-daemon-ensure). Nothing to do.")

n = src.count(OLD)
if n != 1:
    sys.exit(
        f"ABORT: expected the daemon block exactly once, found {n}.\n"
        "The file has drifted from what this patch was built against; "
        "apply the change by hand. Nothing was written."
    )

open(PATH, "w").write(src.replace(OLD, NEW))
print(f"OK: patched {PATH}")
print("Review with:  git -C /etc/nixos diff")
print("Apply with:   sudo nixos-rebuild switch --flake /etc/nixos")
