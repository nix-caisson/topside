#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# The golden tests: topside run against the fixture flake in
# tests/fixture for every command, as text and as JSON, compared with
# tests/golden/<case>.txt and tests/golden/<case>.json.
#
#   tests/golden.sh [--update] [--override-input <input> <ref>]...
#
# --update rewrites the golden files, and the captures in tests/data
# that the unit tests format. --override-input is passed to every
# topside run, so the fixture can be read on another caisson than its
# lock pins:
#
#   tests/golden.sh --override-input caisson github:nix-caisson/caisson
#
# topside is the build of this repository (`nix build .#topside`), or
# the program named by $TOPSIDE.
#
# What changes from one checkout or revision to the next is replaced
# before comparing: the path of the repository, store path hashes,
# revisions, narHashes, and lastModified times. The line and column of
# a position in a file under lib-overlays/ are replaced too. Those
# files are the sources of caisson and caisson-core, and their line
# numbers move with each change to caisson's main branch, which
# --override-input reads. The path of the file stays in the golden
# file.

set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

update=false
overrides=()
while (($#)); do
  case "$1" in
  --update)
    update=true
    shift
    ;;
  --override-input)
    overrides+=(--override-input "$2" "$3")
    shift 3
    ;;
  *)
    echo "golden.sh: unknown argument $1" >&2
    exit 2
    ;;
  esac
done

if [[ -z ${TOPSIDE:-} ]]; then
  TOPSIDE="$(nix build --no-link --print-out-paths .#topside)/bin/topside"
fi

normalize() {
  sed -E \
    -e "s|$repo|/repo|g" \
    -e 's|/nix/store/[0-9a-z]{32}-|/nix/store/<hash>-|g' \
    -e 's/\b[0-9a-f]{40}\b/<rev>/g' \
    -e 's|sha256-[A-Za-z0-9+/]{43}=|sha256-<hash>|g' \
    -e 's/"lastModified": [0-9]+/"lastModified": 0/g' \
    -e 's/"lastModifiedDate": "[0-9]+"/"lastModifiedDate": "0"/g' \
    -e 's/lastModified=[0-9]+/lastModified=0/g' \
    -e 's|narHash=sha256-[A-Za-z0-9%+/]+|narHash=sha256-<hash>|g' \
    -e 's/[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} UTC/<time> UTC/g' \
    -e 's#(lib-overlays/[A-Za-z0-9_./-]+\.nix):[0-9]+(:[0-9]+)?#\1:<line>#g' \
    -e '/"file": "[^"]*lib-overlays\/[^"]*"/{n;s/"line": [0-9]+/"line": "<line>"/;}'
}

laptop=children.system.x86_64-linux.children.nixos.laptop
alice=$laptop.children.system.x86_64-linux.children.home-manager.alice
set_x86=pkgSets.default.children.nixpkgs.x86_64-linux

failures=0
golden=tests/golden
data=tests/data
mkdir -p "$golden" "$data"

# The fixture is read as a path rather than through git, so the output
# is the same in a clean checkout, in a dirty one, and while --update
# rewrites the golden files. The cases after `top=(--file …)` below read
# tests/shapes.nix, the manifest of a caisson top written by hand,
# instead.
top=(--flake path:./tests/fixture)
run() {
  if [[ ${top[0]} == --flake ]]; then
    "$TOPSIDE" "${top[@]}" "${overrides[@]}" "$@"
  else
    "$TOPSIDE" "${top[@]}" "$@"
  fi
}

# check <name> <noun> <verb> [<argument>...]: the text and the JSON of a
# case.
check() {
  local name=$1
  shift
  local text json status
  status=0
  text=$(run "$@" 2>&1) || status=$?
  if ((status != 0)); then
    text="$text
exit $status"
  fi
  json=$(run --json "$@" 2>&1) || true
  compare "$name.txt" "$text"
  compare "$name.json" "$json"
  if $update && ((status == 0)); then
    printf '%s\n' "$json" | sed -e "s|$repo|/repo|g" >"$data/$name.json"
    printf '%s\n' "$text" | sed -e "s|$repo|/repo|g" >"$data/$name.txt"
    printf '%s\n' "$@" >"$data/$name.args"
    # A case read with --file records how its caisson top prints, which the
    # unit tests use in place of the fixture's reference.
    if [[ ${top[0]} == --file ]]; then
      printf '%s\n' "${top[*]}" >"$data/$name.top"
    fi
  fi
}

compare() {
  local file=$golden/$1 actual
  actual=$(printf '%s\n' "$2" | normalize)
  if $update; then
    printf '%s\n' "$actual" >"$file"
  elif ! diff -u "$file" <(printf '%s\n' "$actual"); then
    echo "golden.sh: $1 differs" >&2
    failures=$((failures + 1))
  fi
}

check tree configuration tree
check tree-paths configuration tree --paths
check tree-laptop configuration tree "$laptop" --paths
check tree-published configuration tree nixosConfigurations.laptop --paths
check manifest-laptop manifest show "$laptop"
check manifest-caisson-top manifest show
check ancestors-alice ancestor list "$alice"
check dependencies dependency list
check exports export list
check history-laptop history show "$laptop"
check history-alice-ancestors history show "$alice" --ancestors
check history-caisson-top-recursive history show --recursive
check history-layers history show --ancestors --operation layer
check selections-alice selection show "$alice"
check ecosystems-laptop ecosystem list "$laptop"
check ecosystems-default ecosystem list pkgSets.default
check pkgsets-alice pkgset list "$alice"
check namespace-laptop namespace show "$laptop"
check value-hostname value show "$laptop" config.networking.hostName
check value-unfree value show pkgSets.other config.allowUnfree
check value-version value show "$set_x86" hello.version
check options-openssh option list "$laptop" openssh
check option-openssh option show "$laptop" services.openssh.enable
check option-home-directory option show "$alice" home.homeDirectory
check option-user-home option show "$laptop" users.users.alice.home
check package-hello package show "$set_x86" hello
check manifest-published manifest show 'homeConfigurations."alice@laptop"'
check checks check list
check checks-other-system check list --system aarch64-linux
check error-manifest-path configuration tree children.nixos.laptop
check error-published manifest show nixosConfigurations.desktop
check error-path value show "$laptop" config.nope
check error-package package show pkgSets.default hello
# A noun alone prints its verbs and exits with status 1, and a verb the
# noun lacks is refused.
check error-noun-alone option
check error-unknown-verb option frobnicate

# Every shape of an export record: a single value, values by name,
# values by system and name, and a single value by system.
top=(--file tests/shapes.nix)
check tree-shapes configuration tree
check exports-shapes export list
check manifest-shapes manifest show
# An option tree with declarations that throw beside a declaration that does not.
check options-shapes option list . enable

# The profile adapters of tests/profiles.nix: a home-manager
# configuration whose packages a switch to the NixOS configuration
# sets, a home-manager configuration whose activation sets them, and a
# NixOS configuration that records no profile adapter.
top=(--file tests/profiles.nix)
hm=children.nixos.laptop.children.system.x86_64-linux.children.home-manager
check profiles-switch-sets profile list "$hm.alice"
check profiles-activation-sets profile list "$hm.bob"
check error-profiles profile list children.nixos.laptop

# The checks of tests/checks, the caisson top tests/check.sh builds:
# a volatile category, stages, and a check that requires a system
# feature. Listing them builds nothing.
top=(--file tests/checks)
check checks-volatile check list

# A deferred configuration, tests/deferred.nix: listed with its members
# blocked before anything is found, finalized with the args its
# discovery program prints, and then with the args the cache kept, the
# cacheable ones, which leaves one member blocked. What the discovery
# program prints wins over the cache: with $FIXTURE_PORT set the program
# prints another port, which replaces the cached port. The cases share a
# separate cache directory, so each sees what the cases before it
# cached and nothing else.
XDG_CACHE_HOME=$(mktemp -d)
export XDG_CACHE_HOME
trap 'rm -rf "$XDG_CACHE_HOME"' EXIT
cached() {
  cat "$XDG_CACHE_HOME"/topside/deferred/*.json | sed -E 's/"found": [0-9]+/"found": 0/'
}
top=(--file tests/deferred.nix)
check tree-deferred configuration tree
check tree-deferred-discovered configuration tree --discover-deferred
compare cache-deferred-discovered.json "$(cached)"
check tree-deferred-cached configuration tree
FIXTURE_PORT=8080 check tree-deferred-merged configuration tree --discover-deferred
compare cache-deferred-merged.json "$(cached)"
check manifest-deferred manifest show deployment
check manifest-deferred-member manifest show deployment.db.db
check error-deferred-blocked manifest show deployment.web
top=(--flake path:./tests/fixture)

# The first line of `configuration tree` is the name and integration of
# the caisson top, then the reference it prints as.
if $update; then
  run configuration tree | head -n 1 | sed -E -e "s|$repo|/repo|g" -e 's/^[^ ]+ \([^)]*\)   //' >"$data/top"
  echo "golden.sh: updated $golden and $data"
elif ((failures)); then
  echo "golden.sh: $failures golden files differ" >&2
  exit 1
else
  echo "golden.sh: every golden file matches"
fi
