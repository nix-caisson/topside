# SPDX-License-Identifier: MIT
#
# topside, built from the crate at the root of this repository, which
# flake.nix registers as the source directory `rust-crates.topside`. The
# crate has no dependencies, so Cargo.lock lists topside alone. The
# check phase runs `cargo test`: the unit tests, which also format the
# captures in tests/data.
#
# topside runs `nix` for every evaluation, and `upgrade` runs `npins` for
# npins pins. The `nix` and `npins` on the caller's PATH come first, so
# the tool talks to the daemon in the version it runs. Those appended
# here are used when PATH holds none.
{ closure-lib, ... }:
{
  lib,
  rustPlatform,
  makeWrapper,
  nix,
  npins,
  git,
  curl,
}:
let
  root = closure-lib.caisson.sourceDirs.rust-crates.topside;
in
rustPlatform.buildRustPackage {
  pname = "topside";
  version = (lib.importTOML (root + "/Cargo.toml")).package.version;

  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions [
      (root + "/Cargo.toml")
      (root + "/Cargo.lock")
      (root + "/src")
      (root + "/tests/data")
    ];
  };

  cargoLock.lockFile = root + "/Cargo.lock";

  nativeBuildInputs = [ makeWrapper ];

  # The updaters topside ships, `tag` and `release`, are separate
  # programs under libexec/topside, where topside finds them beside its
  # binary. They run git, curl and nix, appended to the PATH topside
  # passes them.
  postInstall = ''
    mkdir -p $out/libexec/topside
    for updater in tag release; do
      mv $out/bin/topside-updater-$updater $out/libexec/topside/$updater
      wrapProgram $out/libexec/topside/$updater --suffix PATH : ${
        lib.makeBinPath [
          git
          curl
          nix
        ]
      }
    done
    wrapProgram $out/bin/topside --suffix PATH : ${
      lib.makeBinPath [
        nix
        npins
      ]
    }
  '';

  meta = {
    description = "Inspect a flake that uses caisson from the terminal";
    homepage = "https://github.com/nix-caisson/topside";
    mainProgram = "topside";
    license = lib.licenses.mit;
  };
}
