# SPDX-License-Identifier: MIT
#
# The flake whose flake.lock pins the dependencies of the flakeless
# top configuration in nix/default.nix, which reads the lock with
# `pins.flake-compat`. tests/upgrade.sh copies both into a git
# repository and replaces @BASE@ with the directory that holds the local
# git repositories it creates as remotes.
{
  description = "The pins of a flakeless top configuration that pins.flake-compat reads";

  inputs = {
    beta.url = "git+file://@BASE@/beta";
    beta.flake = false;
  };

  outputs = _: { };
}
