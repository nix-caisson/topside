#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# The tests of `topside check build`: the command run on the top configuration in
# tests/checks, building into the local Nix store, with what it prints,
# its exit status, and the validity of the outputs in the store checked
# after each run.
#
#   tests/check.sh
#
# topside is the build of this repository (`nix build .#topside`), or
# the program named by $TOPSIDE. Each run of this script names its
# checks with a fresh nonce, so it starts from checks no store holds.

set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

if [[ -z ${TOPSIDE:-} ]]; then
  TOPSIDE="$(nix build --no-link --print-out-paths .#topside)/bin/topside"
fi

TOPSIDE_CHECKS_NONCE="check-$(date +%s)-$$"
export TOPSIDE_CHECKS_NONCE

failures=0
out=
err=
status=0

# run <probe> <argument>...: `topside check build` with TOPSIDE_CHECKS_PROBE
# set to <probe>, keeping what it printed and its exit status.
run() {
  local probe=$1
  shift
  local errfile
  errfile=$(mktemp)
  status=0
  out=$(TOPSIDE_CHECKS_PROBE=$probe "$TOPSIDE" --file tests/checks check build "$@" 2>"$errfile") || status=$?
  err=$(cat "$errfile")
  rm -f "$errfile"
  echo "--- topside check build $* (probe $probe): exit $status"
  printf '%s\n' "$out"
}

fail() {
  echo "check.sh: FAIL: $*" >&2
  failures=$((failures + 1))
}

expect_status() {
  ((status == $1)) || fail "expected exit $1, got $status"
}

# expect <regex>: a line of what topside printed matches.
expect() {
  grep -Eq -- "$1" <<<"$out" || fail "no line matches: $1"
}

expect_err() {
  grep -Eq -- "$1" <<<"$err" || fail "no line of the standard error matches: $1"
}

# valid <path> / invalid <path>: what `nix path-info` says of a path.
valid() {
  nix path-info "$1" >/dev/null 2>&1 || fail "$1 is not valid in the local store"
}

invalid() {
  if nix path-info "$1" >/dev/null 2>&1; then
    fail "$1 is valid in the local store"
  fi
}

# The output of a check, from the JSON of `check build --no-run`, which exits
# nonzero for a check that needs a build.
output_of() {
  local json
  json=$(TOPSIDE_CHECKS_PROBE=pass "$TOPSIDE" --file tests/checks check build "$1" --no-run --json 2>/dev/null) || true
  grep -oE '"/nix/store/[a-z0-9]{32}-[^"]*"' <<<"$json" | grep -v '\.drv"' | tr -d '"'
}

unbuilt=$(output_of unbuilt)
marker=$(output_of probe)
[[ -n $unbuilt && -n $marker ]] || {
  echo "check.sh: could not read the outputs of the checks" >&2
  exit 1
}

# A check builds, and then --no-run finds it present beside a check
# nothing has built, which needs a build and is still not in the store.
run pass cheap
expect_status 0
expect '^cheap +eval +built +/nix/store/'
run pass cheap unbuilt --no-run
expect_status 1
expect '^cheap +eval +present '
expect '^unbuilt +eval +needs a build '
expect '^not certifiable: unbuilt needs a build'
invalid "$unbuilt"

# A failing build is reported with the command that shows its log.
run pass broken
expect_status 1
expect '^broken +build +failed +nix log /nix/store/.*\.drv$'

# A check that needs a feature the local Nix lacks is skipped with a
# warning, and the stage that selects it is not certified; with
# --require-features it fails.
run pass --stage quick
expect_status 0
expect '^needs-feature +eval +skipped +needs topside-absent-feature'
expect '^unbuilt +eval +built '
expect '^stage quick: not certified: needs-feature skipped'
expect_err 'warning: skipping the check `needs-feature`'
run pass needs-feature --require-features
expect_status 1
expect '^needs-feature +eval +failed '

# A volatile check that fails when no marker is in the store writes
# none, run again or built.
invalid "$marker"
run fail probe --rerun-volatile
expect_status 1
expect '^probe +online \(volatile\) +failed .*no marker written'
invalid "$marker"
run fail probe
expect_status 1
expect '^probe +online \(volatile\) +failed '
invalid "$marker"

# A pass run again writes the marker.
run pass --stage online --rerun-volatile
expect_status 0
expect '^probe +online \(volatile\) +passed .*marker written'
expect '^stage online: certified'
valid "$marker"

# Without --rerun-volatile the earlier pass counts, whatever the probe
# would say now, and --no-run finds the marker present.
run fail probe
expect_status 0
expect '^probe +online \(volatile\) +present '
run fail --stage online --no-run
expect_status 0
expect '^probe +online \(volatile\) +present '
expect '^stage online: certified'

# A failure run again fails the run and leaves the stage uncertified,
# and the marker of the earlier pass stays.
run fail --stage online --rerun-volatile
expect_status 1
expect '^probe +online \(volatile\) +failed .*the marker of an earlier pass stays'
expect '^stage online: not certified: probe failed'
valid "$marker"

# A pass run again keeps the marker that is there.
run pass --stage online --rerun-volatile
expect_status 0
expect '^probe +online \(volatile\) +passed .*the marker was in the store already'
valid "$marker"

# --no-run refuses --rerun-volatile, and a selector that names nothing
# is refused, before anything is built.
run pass --no-run --rerun-volatile
expect_status 1
expect_err 'cannot run the volatile checks again'
run pass --stage nope
expect_status 1
expect_err 'declares no stage `nope`; its stages are online, quick'
run pass --system x86-64-linux --no-run
expect_status 1
expect_err 'the check record holds no checks for `x86-64-linux`; it records x86_64-linux'

# run_in <dir> <argument>...: topside run in <dir>, keeping what it
# printed on either output and its exit status.
run_in() {
  local dir=$1
  shift
  status=0
  out=$(cd "$dir" && "$TOPSIDE" "$@" 2>&1) || status=$?
  echo "--- topside $* (in $dir): exit $status"
  printf '%s\n' "$out"
}

# --override-input refuses a name that is no input of the flake.
run_in "$repo" --flake path:./tests/fixture --override-input nixpkgz path:./tests/override-spare dependency list
expect_status 1
expect 'names no input of the flake path:\./tests/fixture; its inputs are '

# --override-input is refused with a file, and with the default.nix
# that topside finds where no flake.nix is.
run_in "$repo" --file tests/libs.nix --attr plain --override-input a b configuration tree
expect_status 1
expect 'replaces an input of a flake, and the top configuration is the file tests/libs\.nix'
implicit=$(mktemp -d)
printf '(import %s/tests/libs.nix).plain\n' "$repo" >"$implicit/default.nix"
run_in "$implicit" --override-input a b configuration tree
expect_status 1
expect 'replaces an input of a flake, and the top configuration is the file .*default\.nix'
rm -rf "$implicit"

# The path that `manifest show <path>` prints, given back, shows the
# same manifest: `parent` for the lib above the top configuration of the fixture
# flake, and `parent` and `parent.parent` for the package config and the
# lib above the package set of tests/libs.nix given with --attr.
roundtrip() {
  local path=$1 first printed
  shift
  run_in "$repo" "$@" manifest show "$path"
  expect_status 0
  first=$out
  printed=$(sed -nE 's/^  path +//p' <<<"$first" | head -n 1)
  [[ $printed == "$path" ]] || fail "manifest show $path printed the path $printed"
  run_in "$repo" "$@" manifest show "$printed"
  expect_status 0
  [[ $out == "$first" ]] || fail "manifest show $printed shows another manifest than manifest show $path"
}
roundtrip parent --flake path:./tests/fixture
roundtrip parent --file tests/libs.nix --attr pkgs
roundtrip parent.parent --file tests/libs.nix --attr pkgs

# The same holds for each path that `ancestor list` prints for the
# system of the fixture flake and for the home-manager configuration
# `alice` nested in it, given with --attr. `manifest show` names a
# manifest by where it stands in the project, so an ancestor of `alice`
# has the heading that it has under the top configuration of the fixture
# flake.
for path in parent parent.parent; do
  roundtrip "$path" --file tests/libs.nix --attr system
done
for path in parent parent.parent parent.parent.parent parent.parent.parent.parent parent.parent.parent.parent.parent; do
  roundtrip "$path" --file tests/libs.nix --attr alice
done
# same_heading <path from alice> <path from the top configuration>: the
# first line of `manifest show` is the same for both.
same_heading() {
  local given
  run_in "$repo" --file tests/libs.nix --attr alice manifest show "$1"
  expect_status 0
  given=$(head -n 1 <<<"$out")
  run_in "$repo" --flake path:./tests/fixture manifest show "$2"
  expect_status 0
  [[ $(head -n 1 <<<"$out") == "$given" ]] ||
    fail "manifest show $1 given alice is headed $given, and manifest show $2 is headed $(head -n 1 <<<"$out")"
}
same_heading parent children.system.x86_64-linux.children.nixos.laptop.children.system.x86_64-linux
same_heading parent.parent children.system.x86_64-linux.children.nixos.laptop
same_heading parent.parent.parent children.system.x86_64-linux

# A file whose value holds no manifest is refused with the values
# topside takes.
empty=$(mktemp -d)
printf '{ }\n' >"$empty/default.nix"
run_in "$empty" configuration tree
expect_status 1
expect 'topside: the value holds no caisson manifest: it is not a manifest, `caisson\.manifest`, `config\.caisson\.manifest`, a library that caisson composed, or a package set whose `lib` is one'
rm -rf "$empty"

if ((failures)); then
  echo "check.sh: $failures expectations failed" >&2
  exit 1
fi
echo "check.sh: every expectation holds"
