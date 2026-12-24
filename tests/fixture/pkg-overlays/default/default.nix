# SPDX-License-Identifier: MIT
#
# The default package overlay, which every package config of the
# fixture applies: `hello` with its tests turned off, so `topside
# package` has an override to print above the `callPackage`.
{ ... }:
{
  overlay = final: prev: {
    hello = prev.hello.overrideAttrs {
      doCheck = false;
    };
  };
}
