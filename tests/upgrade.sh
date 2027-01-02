#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
#
# The tests of `dependency upgrade`. topside moves the pins of
# temporary copies of the top configurations in tests/upgrade: a flake, a
# flakeless top configuration pinned by npins, a flakeless top configuration
# pinned by a flake.lock that pins.flake-compat reads, a flake with a
# path input, and a flakeless top configuration pinned by pins.flake. Their pinned
# dependencies are local git repositories that this script creates as
# remotes and moves on, except the path input, a local directory whose
# files this script changes. Each case compares what topside printed with
# tests/golden/upgrade-<case>.txt and checks the pin files it wrote.
#
#   tests/upgrade.sh [--update] [--caisson <flake ref>]
#
# --update rewrites the golden files. --caisson names the caisson the
# copies are evaluated with, by default the revision the lock of
# tests/fixture pins; a reference without a revision is resolved to the
# revision it names now, so a run reads a single caisson:
#
#   tests/upgrade.sh --caisson github:nix-caisson/caisson
#
# topside is the build of this repository (`nix build .#topside`), or
# the program named by $TOPSIDE. The script needs git, jq, and npins on
# the PATH:
#
#   nix shell --inputs-from . 'nixpkgs#npins' 'nixpkgs#jq' -c tests/upgrade.sh

set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"

update=false
caisson=
while (($#)); do
  case "$1" in
  --update)
    update=true
    shift
    ;;
  --caisson)
    caisson=$2
    shift 2
    ;;
  *)
    echo "upgrade.sh: unknown argument $1" >&2
    exit 2
    ;;
  esac
done

if [[ -z ${TOPSIDE:-} ]]; then
  TOPSIDE="$(nix build --no-link --print-out-paths .#topside)/bin/topside"
fi

if [[ -z $caisson ]]; then
  rev=$(jq -r '.nodes[.nodes.root.inputs.caisson].locked.rev' tests/fixture/flake.lock)
else
  rev=$(nix flake metadata --json "$caisson" | jq -r .locked.rev)
fi
caisson=github:nix-caisson/caisson/$rev

base=$(mktemp -d)
trap 'rm -rf "$base"' EXIT

# The updaters file topside reads lies in the temporary directory, so
# the updaters installed on the machine running the tests play no part.
export XDG_CONFIG_HOME=$base/config
mkdir -p "$XDG_CONFIG_HOME/topside"

# The commits of the remotes carry fixed names and dates, so their
# revisions are the same on every run.
export GIT_AUTHOR_NAME=alice GIT_AUTHOR_EMAIL=alice@example.org
export GIT_COMMITTER_NAME=alice GIT_COMMITTER_EMAIL=alice@example.org
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
day=1
commit() {
  local remote=$1
  day=$((day + 1))
  echo "$day" >"$base/$remote/file"
  git -C "$base/$remote" add file
  GIT_AUTHOR_DATE="2026-01-0${day}T00:00:00Z" GIT_COMMITTER_DATE="2026-01-0${day}T00:00:00Z" \
    git -C "$base/$remote" commit -q -m "day $day"
}
head_of() { git -C "$base/$1" rev-parse HEAD; }

for remote in alpha beta gamma; do
  git init -q -b main "$base/$remote"
  commit "$remote"
  git -C "$base/$remote" tag v1.0.0
done

# What changes from one run to the next is replaced before comparing:
# the temporary directory, the revision of caisson, hashes, and times.
normalize() {
  # topside prints a path under $HOME with ~, and the temporary directory
  # lies under $HOME on some machines.
  sed -E \
    -e "s|$base|/base|g" \
    -e "s|~${base#"$HOME"}|/base|g" \
    -e "s|${rev}|<caisson>|g" \
    -e "s|rev ${rev:0:4}…|rev cais…|g" \
    -e 's|sha256-[A-Za-z0-9+/]{43}=|sha256-<hash>|g' \
    -e 's|narHash=sha256-[A-Za-z0-9%+/]+|narHash=sha256-<hash>|g' \
    -e 's/lastModified=[0-9]+/lastModified=0/g' \
    -e 's|/nix/store/[0-9a-z]{32}-|/nix/store/<hash>-|g'
}

failures=0
golden=$repo/tests/golden

compare() {
  local file=$golden/upgrade-$1.txt actual
  actual=$(printf '%s\n' "$2" | normalize)
  if $update; then
    printf '%s\n' "$actual" >"$file"
  elif ! diff -u "$file" <(printf '%s\n' "$actual"); then
    echo "upgrade.sh: upgrade-$1.txt differs" >&2
    failures=$((failures + 1))
  fi
}

# case <name> <topside argument>...: run topside on the top configuration in
# $top and compare what it printed, with its exit status when nonzero.
case_() {
  local name=$1 text status=0
  shift
  text=$("$TOPSIDE" "${top[@]}" dependency upgrade "$@" 2>&1) || status=$?
  if ((status != 0)); then
    text="$text
exit $status"
  fi
  compare "$name" "$text"
}

fail() {
  echo "upgrade.sh: $*" >&2
  failures=$((failures + 1))
}

same_file() {
  cmp -s "$1" "$2" || fail "$3"
}

# ------------------------------------------------------------------ flake

mkdir -p "$base/flake/extra"
echo "a dependency without a pin" >"$base/flake/extra/README"
sed -e "s|@BASE@|$base|g" -e "s|@CAISSON@|$caisson|g" \
  tests/upgrade/flake/flake.nix >"$base/flake/flake.nix"
nix flake lock "path:$base/flake" 2>/dev/null

# The flakeless top configuration whose pins pins.flake-compat reads from a
# flake.lock. It is a git repository with the flake in its root
# directory and the top configuration in nix/default.nix.
compat=$base/compat
mkdir -p "$compat/nix"
sed -e "s|@BASE@|$base|g" tests/upgrade/flake-compat/flake.nix >"$compat/flake.nix"
sed -e "s|@CAISSON@|$caisson|g" tests/upgrade/flake-compat/nix/default.nix >"$compat/nix/default.nix"
nix flake lock "path:$compat" 2>/dev/null
git init -q -b main "$compat"
git -C "$compat" add flake.nix flake.lock nix/default.nix
git -C "$compat" commit -q -m init

# The npins top configuration pins the remotes as they stand now.
mkdir -p "$base/npins"
sed -e "s|@CAISSON@|$caisson|g" tests/upgrade/npins/default.nix >"$base/npins/default.nix"
(
  cd "$base/npins"
  npins init --bare
  npins add --name alpha --frozen git "file://$base/alpha" --at v1.0.0
  npins add --name beta git "file://$base/beta" --branch main
) >/dev/null 2>&1

# Then the remotes move on: beta gains a commit on main, and alpha and
# gamma gain the annotated tag v1.1.0 and, on a later commit, the
# preview v2.0.0-rc1.
commit beta
tag() {
  GIT_COMMITTER_DATE="2026-01-0${day}T00:00:00Z" git -C "$base/$1" tag -a -m "$2" "$2"
}
for remote in alpha gamma; do
  commit "$remote"
  tag "$remote" v1.1.0
  commit "$remote"
  tag "$remote" v2.0.0-rc1
done
tag_rev() { git -C "$base/$1" rev-parse "$2^{commit}"; }
pattern='^v[0-9]+\.[0-9]+\.[0-9]+$'

# A forge for the release updater, read through $TOPSIDE_TEST_FORGE_API:
# the releases of nix-caisson/caisson, newest first, with a preview
# flagged as a prerelease, and the commit of v0.5.0.
forge=$base/forge/repos/nix-caisson/caisson
mkdir -p "$forge/commits"
cat >"$forge/releases" <<'JSON'
[
  { "tag_name": "v0.6.0-rc1", "prerelease": true, "draft": false },
  { "tag_name": "v0.5.0", "prerelease": false, "draft": false },
  { "tag_name": "v0.4.1", "prerelease": false, "draft": false }
]
JSON
echo d410000000000000000000000000000000000000 >"$forge/commits/v0.5.0"

top=(--flake "path:$base/flake")
lock=$base/flake/flake.lock
cp "$lock" "$base/flake.lock.before"

case_ flake-dry-run --dry-run
same_file "$lock" "$base/flake.lock.before" "--dry-run wrote flake.lock"

case_ flake-unknown nope
# extra has no pin, so a run of every dependency skips it, and a run
# that names it is refused.
case_ flake-pinless extra
case_ flake-not-installed alpha --updater hydra
same_file "$lock" "$base/flake.lock.before" "a refused dependency wrote flake.lock"

case_ flake-native beta
[[ $(jq -r .nodes.beta.locked.rev "$lock") == "$(head_of beta)" ]] ||
  fail "native did not lock beta to the head of main"

case_ flake-tag alpha --updater tag --arg pattern "$pattern"
[[ $(jq -r .nodes.alpha.locked.rev "$lock") == "$(tag_rev alpha v1.1.0)" ]] ||
  fail "tag did not lock alpha to the commit of v1.1.0"
grep -q "alpha?ref=v1.1.0\"" "$base/flake/flake.nix" ||
  fail "tag did not set the url of alpha in flake.nix"

cp "$lock" "$base/flake.lock.before"
cp "$base/flake/flake.nix" "$base/flake.nix.before"
case_ flake-url-not-unique gamma --updater tag --arg pattern "$pattern"
same_file "$lock" "$base/flake.lock.before" "a url written twice changed flake.lock"
same_file "$base/flake/flake.nix" "$base/flake.nix.before" "a url written twice changed flake.nix"

case_ flake-tag-no-match alpha --updater tag --arg pattern '^release-.*$' --dry-run
case_ flake-tag-unknown-argument alpha --updater tag --arg glob 'v*' --dry-run
TOPSIDE_TEST_FORGE_API=file://$base/forge case_ flake-release-dry-run caisson --updater release --dry-run

# Installed updaters, mapped by the updaters file. `stale` answers the
# tag v2.0.0 of alpha with the commit of v1.0.0, as an updater would
# whose tag moved between its answer and the write. `environment`
# writes the environment it runs in, and what git's credential helper
# gives it for the host of its dependency and for another host, to
# $base/environment, then answers as the release of the test forge.
commit alpha
tag alpha v2.0.0
updaters=$base/updaters
mkdir -p "$updaters"
cat >"$updaters/stale" <<EOF
#!/bin/sh
echo '{ "ref": "v2.0.0", "rev": "$(tag_rev alpha v1.0.0)" }'
EOF
cat >"$updaters/environment" <<EOF
#!/bin/sh
env >$base/environment
printf 'protocol=https\nhost=github.com\n\n' | git credential fill >$base/credential-github 2>&1
printf 'protocol=https\nhost=example.org\n\n' | git credential fill >$base/credential-other 2>&1
echo '{ "ref": "v0.5.0", "rev": "d410000000000000000000000000000000000000" }'
EOF
chmod +x "$updaters/stale" "$updaters/environment"

# Without --updater, alpha moves by the default of the root
# declaration, tag with its pattern, which takes v2.0.0 now.
case_ flake-default-dry-run alpha --dry-run
printf '{ "stale": "%s", "environment": "%s" }\n' "$updaters/stale" "$updaters/environment" \
  >"$XDG_CONFIG_HOME/topside/updaters"

cp "$lock" "$base/flake.lock.before"
cp "$base/flake/flake.nix" "$base/flake.nix.before"
case_ flake-moved-tag alpha --updater stale
same_file "$lock" "$base/flake.lock.before" "a moved tag left flake.lock changed"
same_file "$base/flake/flake.nix" "$base/flake.nix.before" "a moved tag left flake.nix changed"

# The environment of an updater: the credential Nix would use for the
# host of its dependency, github.com for caisson, and no other. The
# access-tokens setting holds a token for github.com and a token for
# another host, which must not reach the updater.
# The caller is also behind a proxy, which its environment and its git
# settings name, and its git settings hold a credential helper; the
# updater receives the proxy and not the helper.
GIT_CONFIG_PARAMETERS="'http.proxyAuthMethod=basic' 'credential.helper=helper-of-the-caller'" \
  https_proxy=http://proxy-user:proxy-secret@127.0.0.1:9 \
  NIX_CONFIG='access-tokens = github.com=token-for-github gitlab.com=token-for-gitlab' \
  case_ flake-environment caisson --updater environment --dry-run
environment=$base/environment
keys=$(sed -E 's/=.*//' "$environment" | sort | tr '\n' ' ')
allowed=' GIT_CONFIG_COUNT GIT_CONFIG_KEY_0 GIT_CONFIG_KEY_1 GIT_CONFIG_KEY_2 GIT_CONFIG_NOSYSTEM GIT_CONFIG_VALUE_0 GIT_CONFIG_VALUE_1 GIT_CONFIG_VALUE_2 GIT_TERMINAL_PROMPT PATH PWD SHLVL TOPSIDE_HOST TOPSIDE_PASSWORD TOPSIDE_USERNAME _ http_proxy https_proxy all_proxy no_proxy HTTP_PROXY HTTPS_PROXY ALL_PROXY NO_PROXY SSL_CERT_FILE NIX_SSL_CERT_FILE CURL_CA_BUNDLE GIT_SSL_CAINFO '
for key in $keys; do
  [[ $allowed == *" $key "* ]] || fail "the updater received $key"
done
grep -qx 'https_proxy=http://proxy-user:proxy-secret@127.0.0.1:9' "$environment" ||
  fail "the updater did not receive the proxy of the caller"
grep -qx 'GIT_CONFIG_KEY_0=http.proxyauthmethod' "$environment" &&
  grep -qx 'GIT_CONFIG_VALUE_0=basic' "$environment" ||
  fail "the updater did not receive the proxy settings of git"
grep -q 'helper-of-the-caller' "$environment" &&
  fail "the updater received a git setting that is not a proxy setting"
grep -qx 'TOPSIDE_HOST=github.com' "$environment" || fail "the updater did not receive the host github.com"
grep -qx 'TOPSIDE_PASSWORD=token-for-github' "$environment" ||
  fail "the updater did not receive the token for github.com"
grep -q 'token-for-gitlab' "$environment" "$base/credential-github" "$base/credential-other" &&
  fail "the updater received the token for gitlab.com"
grep -qx 'password=token-for-github' "$base/credential-github" ||
  fail "git did not give the updater the token for github.com"
grep -q 'password=' "$base/credential-other" &&
  fail "git gave the updater a password for example.org"

# ----------------------------------------------------------- flake-compat

# The flakeless top configuration whose flake.lock pins.flake-compat reads.
# The script runs topside from the directory above the repository, so
# the flake to update comes from the root the top configuration records and
# not from the current directory or the directory of the file.
cd "$base"
top=(--file compat/nix/default.nix)
cp "$compat/flake.lock" "$base/compat.lock.before"
case_ flake-compat-dry-run --dry-run
same_file "$compat/flake.lock" "$base/compat.lock.before" "--dry-run wrote the flake.lock of compat"
case_ flake-compat-native beta
[[ $(jq -r .nodes.beta.locked.rev "$compat/flake.lock") == "$(head_of beta)" ]] ||
  fail "native did not lock beta of compat to the head of main"
cd "$repo"

# ------------------------------------------------------------------ npins

top=(--file "$base/npins/default.nix")
sources=$base/npins/npins/sources.json
cp "$sources" "$base/sources.json.before"

case_ npins-dry-run --dry-run
same_file "$sources" "$base/sources.json.before" "--dry-run wrote sources.json"

case_ npins-native beta
[[ $(jq -r .pins.beta.revision "$sources") == "$(head_of beta)" ]] ||
  fail "native did not pin beta to the head of main"

case_ npins-tag alpha --updater tag --arg pattern "$pattern"
[[ $(jq -r '.pins.alpha | "\(.version) \(.frozen)"' "$sources") == "v2.0.0 true" ]] ||
  fail "tag did not pin alpha to v2.0.0, frozen"

case_ npins-release beta --updater release
[[ $(jq -r '.pins.beta | "\(.type) \(.version)"' "$sources") == "GitRelease v1.0.0" ]] ||
  fail "release did not make beta track releases"
case_ npins-release-preview-pattern beta --updater release --arg previewPattern '.*' --dry-run

cp "$sources" "$base/sources.json.before"
case_ npins-moved-tag alpha --updater stale
same_file "$sources" "$base/sources.json.before" "a moved tag left sources.json changed"

# ------------------------------------------------------------------- path

# The flake top configuration whose one pinned dependency is a path
# input, which Nix locks with a narHash and no revision. Its copy in
# the Nix store is taken before the files of the input change.
mkdir -p "$base/local" "$base/path"
echo one >"$base/local/file"
sed -e "s|@BASE@|$base|g" -e "s|@CAISSON@|$caisson|g" \
  tests/upgrade/path/flake.nix >"$base/path/flake.nix"
nix flake lock "path:$base/path" 2>/dev/null
store=$(nix flake metadata --json "path:$base/path" | jq -r .path)
echo two >"$base/local/file"

top=(--flake "path:$base/path")
lock=$base/path/flake.lock
cp "$lock" "$base/path.lock.before"
case_ path-dry-run --dry-run
same_file "$lock" "$base/path.lock.before" "--dry-run wrote the flake.lock of path"

# A dependency named twice moves once, with one row and one line for
# each write.
case_ path-named-twice local local
[[ $(jq -r .nodes.local.locked.narHash "$lock") != "$(jq -r .nodes.local.locked.narHash "$base/path.lock.before")" ]] ||
  fail "native did not move the narHash of local"

# The copy of the flake in the Nix store is read-only, so topside
# refuses to write its pin files, and writes nothing.
top=(--flake "path:$store")
case_ path-in-store local

# A flakeless top configuration with no root, whose pins pins.flake takes
# from the inputs of the flake in $base/path. Its directory holds no
# flake.lock, so topside refuses to move its pins.
mkdir -p "$base/pins-flake"
sed -e "s|@BASE@|$base|g" tests/upgrade/pins-flake/default.nix >"$base/pins-flake/default.nix"
top=(--file "$base/pins-flake/default.nix")
case_ pins-flake-dry-run --dry-run

# Two copies of a flake with no flake.lock. `dependency list` and
# `dependency upgrade --dry-run` write no flake.lock, and upgrade
# refuses, since the flake pins no input.
mkdir -p "$base/unlocked" "$base/unlocked-list"
cp "$base/path/flake.nix" "$base/unlocked/flake.nix"
cp "$base/path/flake.nix" "$base/unlocked-list/flake.nix"
"$TOPSIDE" --flake "path:$base/unlocked-list" dependency list >/dev/null 2>&1 ||
  fail "dependency list failed on a flake with no flake.lock"
[[ -e $base/unlocked-list/flake.lock ]] && fail "dependency list wrote a flake.lock"
top=(--flake "path:$base/unlocked")
case_ unlocked-dry-run --dry-run
[[ -e $base/unlocked/flake.lock ]] && fail "dependency upgrade --dry-run wrote a flake.lock"

if $update; then
  echo "upgrade.sh: updated $golden"
elif ((failures)); then
  echo "upgrade.sh: $failures failures" >&2
  exit 1
else
  echo "upgrade.sh: every case passes"
fi
