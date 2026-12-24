# SPDX-License-Identifier: MIT
#
# A minimal NixOS configuration with the user `alice`, whose home-manager
# configuration is found by its name among the registered
# configurations.
{ ... }:
{ lib, ... }:
{
  boot.loader.grub.enable = false;
  fileSystems."/" = {
    device = "none";
    fsType = "tmpfs";
  };
  networking.hostName = "laptop";
  services.openssh.enable = true;
  system.stateVersion = "25.05";
  users.users.alice.isNormalUser = true;
  caisson.home-manager.configurations.alice = lib.caisson.home-manager.mkConfiguration { };
}
