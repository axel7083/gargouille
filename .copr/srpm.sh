#!/usr/bin/bash
# Makes the source package of the commit checked out, in the directory given: its sources, every
# crate of Cargo.lock (this needs the network) and the spec with its version and release. The RPM
# is then built from it without the network (docs/packaging.md).
#
#   .copr/srpm.sh <outdir>    the source package
#   .copr/srpm.sh --packit    only what goes in it, in rpm/, where Packit makes the package itself;
#                             the last line printed is the archive of the sources
set -euo pipefail

outdir=$1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# COPR's checkout belongs to another user.
git() { command git -c safe.directory='*' "$@"; }

version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not a version for an RPM: '$version' (Cargo.toml)" >&2; exit 1; }
# A release is its tag; any other commit comes before it, in the commits' order.
if [ -n "$(git tag --points-at HEAD --list "v$version")" ]; then
    release=1
else
    release=0.$(TZ=UTC git log -1 --date=format-local:%Y%m%d%H%M%S --format=%cd.git%h)
fi

git archive --prefix="gargouille-$version/" -o "$work/gargouille-$version.tar.gz" HEAD
mkdir "$work/tree"
git archive HEAD | tar -x -C "$work/tree"
(cd "$work/tree" && cargo vendor --locked --versioned-dirs vendor) > "$work/vendored.toml"
{ echo; cat "$work/vendored.toml"; } >> "$work/tree/.cargo/config.toml"
tar -C "$work/tree" --sort=name --owner=0 --group=0 --numeric-owner -cf - vendor .cargo/config.toml |
    zstd -T0 -10 -q -o "$work/gargouille-$version-vendor.tar.zst"

sed -e "s/^\(Version: *\)0$/\1$version/" -e "s/^\(Release: *\)0%/\1$release%/" rpm/gargouille.spec > "$work/gargouille.spec"
grep -qxF "Version:        $version" "$work/gargouille.spec" &&
    grep -qxF "Release:        $release%{?dist}" "$work/gargouille.spec" ||
    { echo "rpm/gargouille.spec: no placeholders for the version and the release" >&2; exit 1; }
if [ "$outdir" = --packit ]; then
    mv "$work/gargouille.spec" "$work"/*.tar.* rpm/
    echo "rpm/gargouille-$version.tar.gz"
    exit
fi
mkdir -p "$outdir"
rpmbuild -bs --define "_sourcedir $work" --define "_srcrpmdir $outdir" "$work/gargouille.spec"
