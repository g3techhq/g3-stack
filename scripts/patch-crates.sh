#!/bin/sh
# Materialises the patched dependency crates that Cargo.toml's
# [patch.crates-io] points at, the way cloudflare/kitesurf does.
#
# patches/<crate>-<version>/ holds a git-format-patch series against that
# crate's crates.io release, and crate.sha256, the release's checksum. Each
# run copies the pristine release (from Cargo's registry cache, or downloaded
# and checked against crate.sha256) into
# target/vendor-patched/<crate>-<version>/ and applies the series in filename
# order. A marker skips crates whose series has not changed. Nothing patched
# is committed: only the .patch files are.
#
# Run it before any cargo or dx command in a fresh checkout (the just
# recipes, CI and the Dockerfile do). Without it cargo stops at once with
# "failed to load source" for the missing path.
#
# To change a patch: cd target/vendor-patched/<crate>-<version>, edit, then
# regenerate the series with `git format-patch vendor-base -o
# ../../../patches/<crate>-<version>` (the tree is a git repo whose
# vendor-base tag is the pristine release).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
out="$root/target/vendor-patched"
cargo_home=${CARGO_HOME:-$HOME/.cargo}
# User git config (autocrlf, signing) must not leak into the trees.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
git_id="-c user.name=vendor -c user.email=vendor@localhost -c core.autocrlf=false"

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum | cut -d' ' -f1
    else shasum -a 256 | cut -d' ' -f1; fi
}

fetch() { # url file
    if command -v curl >/dev/null 2>&1; then curl -fsSL "$1" -o "$2"
    else wget -q "$1" -O "$2"; fi
}

for series in "$root"/patches/*/; do
    [ -d "$series" ] || continue
    dir=$(basename "$series")
    name=$(printf '%s\n' "$dir" | sed -E 's/^(.*)-([0-9].*)$/\1/')
    version=$(printf '%s\n' "$dir" | sed -E 's/^(.*)-([0-9].*)$/\2/')
    dest="$out/$dir"
    stamp=$(cat "$series"*.patch "$series/crate.sha256" | sha256)
    if [ -f "$dest/.patch-sha" ] && [ "$(cat "$dest/.patch-sha")" = "$stamp" ]; then
        continue
    fi

    rm -rf "$dest"
    mkdir -p "$out"
    pristine=$(ls -d "$cargo_home"/registry/src/*/"$dir" 2>/dev/null | head -n 1 || true)
    if [ -n "$pristine" ]; then
        cp -R "$pristine" "$dest"
    else
        # Not cached yet: the .crate from crates.io, checked against the
        # release's checksum in crate.sha256 (Cargo.lock has none once the
        # patch points the crate at a path).
        tmp=$(mktemp -d)
        fetch "https://static.crates.io/crates/$name/$dir.crate" "$tmp/crate.tar.gz"
        want=$(tr -d ' \r\n' < "$series/crate.sha256")
        got=$(sha256 < "$tmp/crate.tar.gz")
        if [ "$want" != "$got" ]; then
            echo "patch-crates: $dir checksum $got does not match crate.sha256 ($want)" >&2
            exit 1
        fi
        tar -xzf "$tmp/crate.tar.gz" -C "$out"
        rm -rf "$tmp"
    fi
    chmod -R u+w "$dest"

    (
        cd "$dest"
        git $git_id init -q
        git $git_id add -A
        GIT_AUTHOR_DATE="2000-01-01T00:00:00Z" GIT_COMMITTER_DATE="2000-01-01T00:00:00Z" \
            git $git_id commit -q -m vendor-base
        git $git_id tag vendor-base
        git $git_id am -q --keep-cr "$series"*.patch
    )
    printf '%s\n' "$stamp" > "$dest/.patch-sha"
    echo "patch-crates: $dir ($(ls "$series"*.patch | wc -l | tr -d ' ') patches)"
done
