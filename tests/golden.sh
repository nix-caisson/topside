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
# topside run that evaluates the fixture, except the case of an
# overridden dependency, so the fixture can be evaluated against another
# caisson than its lock pins:
#
#   tests/golden.sh --override-input caisson github:nix-caisson/caisson
#
# topside is the build of this repository (`nix build .#topside`), or
# the program named by $TOPSIDE.
#
# The golden files match on the caisson revision the fixture's lock
# pins and on caisson's main branch alike. What changes from one checkout or
# revision to the next is replaced before comparing: the path of the
# repository, store path hashes, revisions, narHashes, and
# lastModified times. A position in a file under lib-overlays/ is
# replaced by its project and lib-overlays/<file>:<line>. Those files
# are the sources of caisson and caisson-core, which move and change
# with each change to caisson's main branch. Whether a dependency is
# overridden is replaced by the mark of a dependency that is not, since
# it says whether --override-input named a revision other than the one
# in the lock. The case of an overridden dependency keeps the mark: it
# reads the fixture with its `spare` input replaced by the flake
# in tests/override-spare, a source that differs from the lock on
# every run, and with no other override. The namespaces of
# `lib.caisson` hold the names caisson defines, so the fixture's case
# compares the namespaces the fixture determines. A manifest summary
# counts the names in each namespace, and that count is replaced. The
# case of tests/shapes.nix compares a record written by hand.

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
    -e 's#lib-overlays/[A-Za-z0-9_./-]+\.nix:[0-9]+(:[0-9]+)?#lib-overlays/<file>:<line>#g' \
    -e 's/lib\.caisson(-core)?: [0-9]+ names/lib.caisson\1: <n> names/g' \
    -e 's/"caisson(-core)?": [0-9]+/"caisson\1": "<n>"/g' \
    -e '/"file": "[^"]*lib-overlays\/[^"]*"/{s#"file": "([^"]*)lib-overlays/[^"]*\.nix"#"file": "\1lib-overlays/<file>"#;n;s/"line": [0-9]+/"line": "<line>"/;}'
}

# The marks of an overridden dependency, replaced by those of a
# dependency that is not overridden: the note after its pin in
# `dependency list`, the mark after its name in `manifest show` and
# `ecosystem list`, and `overridden` in the JSON.
unoverride() {
  sed -E \
    -e 's/ +\(overridden( for this evaluation: the source differs from the lock)?\)$//' \
    -e 's/ \(overridden\)//g' \
    -e 's/"overridden": true/"overridden": false/'
}

# Whether compare keeps the marks of an overridden dependency, which
# the case of an overridden dependency sets.
keep_overrides=false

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
# tests/shapes.nix, the manifest of a top configuration written by hand,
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
  # `check build` prints a report of what it built, not a query's data,
  # so the unit tests have nothing of it to format.
  if $update && ((status == 0)) && [[ "$1 $2" != "check build" ]]; then
    printf '%s\n' "$json" | sed -e "s|$repo|/repo|g" >"$data/$name.json"
    printf '%s\n' "$text" | sed -e "s|$repo|/repo|g" >"$data/$name.txt"
    printf '%s\n' "$@" >"$data/$name.args"
    # A case read with --file records how its top configuration prints, which the
    # unit tests use in place of the fixture's reference.
    if [[ ${top[0]} == --file ]]; then
      printf '%s\n' "${top[*]}" >"$data/$name.top"
    fi
  fi
}

# check_text <name> <noun> <verb> [<argument>...]: the text of a case
# alone, for a case whose JSON lists every value of a package set.
check_text() {
  local name=$1
  shift
  compare "$name.txt" "$(run "$@" 2>&1)"
}

# check_namespaces <name> <path>: the text of `namespace show` for the
# manifest at <path>, cut to its heading and the namespaces the fixture
# determines, with the gap after the first column cut to three spaces.
# The width of the first column is that of the longest namespace
# caisson defines.
check_namespaces() {
  local name=$1 text
  text=$(run namespace show "$2" 2>&1 | sed -n -E -e '1p' \
    -e 's/^(  lib\.caisson\.(configs|dependencies|evalDataDirs|pkgOverlays|sourceDirs)) {3,}/\1   /p') || true
  compare "$name.txt" "$text"
}

compare() {
  local file=$golden/$1 actual
  actual=$(printf '%s\n' "$2" | normalize)
  if ! $keep_overrides; then
    actual=$(printf '%s\n' "$actual" | unoverride)
  fi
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
check tree-system configuration tree children.system.x86_64-linux
check manifest-laptop manifest show "$laptop"
check manifest-top-configuration manifest show
check ancestors-alice ancestor list "$alice"
check dependencies dependency list
check exports export list
check history-laptop history show "$laptop"
check history-alice-ancestors history show "$alice" --ancestors
check history-top-configuration-recursive history show --recursive
check history-layers history show --ancestors --operation layer
# A package config, whose ancestor is the library.
check history-default-ancestors history show pkgSets.default --ancestors
check selections-alice selection show "$alice"
check selections-laptop selection show "$laptop"
check ecosystems-laptop ecosystem list "$laptop"
check ecosystems-default ecosystem list pkgSets.default
check tags tag list
check tags-laptop tag list "$laptop"
# A system, whose children the configuration above it declares.
check tags-system tag list children.system.x86_64-linux
check pkgsets-alice pkgset list "$alice"
check_namespaces namespace-laptop "$laptop"
check value-hostname value show "$laptop" config.networking.hostName
check value-unfree value show pkgSets.other config.allowUnfree
check value-version value show "$set_x86" hello.version
check options-openssh option list "$laptop" openssh
# Options declared in files that the module of a declaration event
# imports, which no event's file or directory holds.
check options-alice-checks option list "$alice" caisson.checkStages
# Options that flake-parts declares in a module recorded with no file.
check options-apps option list . perSystem.apps
check option-openssh option show "$laptop" services.openssh.enable
check option-home-directory option show "$alice" home.homeDirectory
check option-user-home option show "$laptop" users.users.alice.home
check package-hello package show "$set_x86" hello
# A package called in a scope of the set, which takes its arguments
# from that scope.
check package-scoped package show "$set_x86" python3Packages.six
check_namespaces namespace-set "$set_x86"
check manifest-published manifest show 'homeConfigurations."alice@laptop"'
check checks check list
check checks-other-system check list --system aarch64-linux
check error-manifest-path configuration tree children.nixos.laptop
check error-published manifest show nixosConfigurations.desktop
check error-published-prefix manifest show configurations.nixos.nope
check error-path value show "$laptop" config.nope
check error-path-quoted value show "$laptop" 'config.environment.etc."nix/nix.conf".nope'
check error-path-type value show "$laptop" config.networking.hostName.x
check error-package package show pkgSets.default hello
# A noun alone prints its verbs and exits with status 1, and a verb the
# noun lacks is refused.
check error-noun-alone option
check error-unknown-verb option frobnicate
# --arg without --updater is refused, since only --updater names the
# updater it passes the argument to.
check error-arg-without-updater dependency upgrade --arg pattern x

# An overridden dependency: the fixture read with its `spare` input
# replaced by tests/override-spare, and with none of the overrides
# given to golden.sh, so `spare` is the one overridden dependency.
given_overrides=("${overrides[@]}")
overrides=(--override-input spare path:./tests/override-spare)
keep_overrides=true
check dependencies-overridden dependency list
keep_overrides=false
overrides=("${given_overrides[@]}")

# Every shape of an export record: the configurations under
# `configurations`, one of them in no other output, and the outputs
# derived from `configurations`, holding a single value, values by name,
# values by system and name, and a single value by system.
top=(--file tests/shapes.nix)
check tree-shapes configuration tree
check exports-shapes export list
check manifest-shapes manifest show
# An option tree with declarations that throw beside a declaration that does not.
check options-shapes option list . enable
# The namespaces of `lib.caisson` and `lib.caisson-core`, written by hand.
check namespace-shapes namespace show

# The tags of the child configurations of tests/tags.nix, read from
# their declarations, while every child throws when it is evaluated.
top=(--file tests/tags.nix)
check tags-declarations tag list

# The dependencies of tests/dependencies.nix. pinless holds
# dependencies without a pin beside a flake input, under a root that
# records the location of its tree. npins-overridden holds npins pins
# that NPINS_OVERRIDE_<name> replaced, and its case keeps their marks.
top=(--file tests/dependencies.nix --attr pinless)
check dependencies-pinless dependency list
top=(--file tests/dependencies.nix --attr npins-overridden)
keep_overrides=true
check dependencies-npins-overridden dependency list
keep_overrides=false

# The composed libraries of tests/libs.nix, built from the caisson the
# fixture locks: the namespaces a lib records, and the dependencies,
# the manifest, and the ecosystems of a lib whose pins throw. The
# dependencies print the error of each pin under the table, and a pin
# field that throws prints as `«error»` in all three.
top=(--file tests/libs.nix --attr plain)
check_namespaces namespace-lib .
top=(--file tests/libs.nix --attr pin-error)
check dependencies-pin-error dependency list
check manifest-pin-error manifest show
check ecosystems-pin-error ecosystem list pkgSets.default

# The paths that `manifest show` prints are relative to the manifest
# topside was given. The lib above the top configuration of the fixture flake
# prints as `parent`. The package set of tests/libs.nix given with
# --attr prints as the reference, its package config as `parent`, and
# the lib above that as `parent.parent`.
top=(--flake path:./tests/fixture)
check manifest-parent manifest show parent
top=(--file tests/libs.nix --attr pkgs)
check ancestors-pkgs ancestor list
check manifest-pkgs-parent manifest show parent

# A manifest given with --attr prints as the reference, and `manifest
# show` names it and the manifests around it by where they stand in
# the project: the package set of tests/libs.nix, the system of the
# fixture flake, and the home-manager configuration `alice` nested in
# its NixOS configuration `laptop`.
check_text manifest-pkgs manifest show
top=(--file tests/libs.nix --attr system)
check manifest-system manifest show
top=(--file tests/libs.nix --attr alice)
check manifest-alice manifest show
check ancestors-alice-given ancestor list

# The profile adapters of tests/profiles.nix: a home-manager
# configuration whose packages a switch to the NixOS configuration
# sets, a home-manager configuration whose activation sets them, and a
# NixOS configuration that records no profile adapter.
top=(--file tests/profiles.nix)
hm=children.nixos.laptop.children.system.x86_64-linux.children.home-manager
check profiles-switch-sets profile list "$hm.alice"
check profiles-activation-sets profile list "$hm.bob"
check error-profiles profile list children.nixos.laptop

# The selection records of tests/selections.nix: files recorded with
# their project, with a null project, and without a project.
top=(--file tests/selections.nix)
check selections-projects selection show children.nixos.laptop

# The refused configuration of tests/refused.nix: the NixOS
# configuration `box`, which has no `nixos` ecosystem source. Its line
# of `configuration tree` ends with the refusal, and `selection show`,
# `history show`, `value show`, and `option list` fail with every line
# of it.
top=(--file tests/refused.nix)
box=children.system.x86_64-linux.children.nixos.box
check tree-refused configuration tree
check error-selections-refused selection show "$box"
check error-history-refused history show "$box"
check error-value-refused value show "$box" config.networking.hostName
check error-option-refused option list "$box" hostName

# The checks of tests/checks, the top configuration tests/check.sh builds:
# a volatile category, stages, and a check that requires a system
# feature. Listing them builds nothing.
top=(--file tests/checks)
check checks-volatile check list

# The check records of tests/check-records.nix. A check whose
# `volatile` field caisson refuses shows the refusal on its line of
# `check list`, beside the other checks. `check build` refuses a
# selection that holds it, by name, by every check, or by a stage whose
# `select` reads `volatile`, and builds a selection without it. The
# categories are those of `checkCategoryRecord` when the manifest holds
# it, so a category no check names is selectable, and those of
# `checkCategories` when it does not.
x86=(--system x86_64-linux)
top=(--file tests/check-records.nix --attr refused)
check checks-refused check list "${x86[@]}"
check check-build-refused check build "${x86[@]}" --no-run
check check-build-refused-name check build misdeclared "${x86[@]}" --no-run
check check-build-refused-stage check build --stage online "${x86[@]}" --no-run
check check-build-beside-refused check build --stage quick "${x86[@]}" --no-run
top=(--file tests/check-records.nix --attr category-record)
check checks-category-record check list "${x86[@]}"
check check-build-category-record check build --category idle "${x86[@]}" --no-run
top=(--file tests/check-records.nix --attr declared-categories)
check checks-declared-categories check list "${x86[@]}"
check check-build-declared-categories check build --category idle "${x86[@]}" --no-run
# A name or a stage given twice is counted once.
top=(--file tests/check-records.nix --attr refused)
check check-build-repeated-selectors check build fine fine --stage quick --stage quick "${x86[@]}" --no-run

# The checks of tests/refused-derivation.nix, whose entries caisson
# refuses when a derivation is forced. `check build` refuses a selection
# that holds one, by name or by every check, with the refusal of each.
top=(--file tests/refused-derivation.nix)
check checks-refused-derivation check list "${x86[@]}"
check check-build-refused-derivation check build "${x86[@]}" --no-run
check check-build-refused-derivation-name check build ok "${x86[@]}" --no-run

# A deferred configuration, tests/deferred.nix: listed with its members
# blocked before anything is found, finalized with the args its
# discovery program prints, and then with the args the cache kept, the
# cacheable ones, which leaves one member blocked. What the discovery
# program prints wins over the cache: with $FIXTURE_PORT set the program
# prints another port, which replaces the cached port. The cases share a
# separate cache directory, so each sees what the cases before it
# cached and nothing else. The tree at `deployment` draws the deferred
# configuration as its root. The root's line ends with where its args
# came from, once before anything is found and once from the cache.
XDG_CACHE_HOME=$(mktemp -d)
export XDG_CACHE_HOME
trap 'rm -rf "$XDG_CACHE_HOME"' EXIT
cached() {
  cat "$XDG_CACHE_HOME"/topside/deferred/*.json | sed -E 's/"found": [0-9]+/"found": 0/'
}
top=(--file tests/deferred.nix)
check tree-deferred configuration tree
check tree-deferred-root-none configuration tree deployment
check tree-deferred-discovered configuration tree --discover-deferred
compare cache-deferred-discovered.json "$(cached)"
check tree-deferred-cached configuration tree
check tree-deferred-root configuration tree deployment
FIXTURE_PORT=8080 check tree-deferred-merged configuration tree --discover-deferred
compare cache-deferred-merged.json "$(cached)"
check manifest-deferred manifest show deployment
check manifest-deferred-member manifest show deployment.db.db
check error-deferred-blocked manifest show deployment.web
top=(--flake path:./tests/fixture)

# The first line of `configuration tree` is the name and integration of
# the top configuration, then the reference it prints as.
if $update; then
  run configuration tree | head -n 1 | sed -E -e "s|$repo|/repo|g" -e 's/^[^ ]+ \([^)]*\)   //' >"$data/top"
  echo "golden.sh: updated $golden and $data"
elif ((failures)); then
  echo "golden.sh: $failures golden files differ" >&2
  exit 1
else
  echo "golden.sh: every golden file matches"
fi
