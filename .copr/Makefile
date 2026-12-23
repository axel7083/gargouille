# COPR's "make srpm" (docs/packaging.md): the source package, made with the network in a clean
# Fedora. COPR gives `outdir`. The RPM is then built from it without the network.

outdir ?= $(CURDIR)/target/rpm
tools := cargo git rpmbuild zstd

.PHONY: srpm package
# COPR's Fedora has none of the tools: installed first, then read by a second make, whose
# variables run git.
srpm:
	for tool in $(tools); do command -v $$tool || missing=1; done >/dev/null; \
		[ -z "$$missing" ] || dnf install -y cargo git-core rpm-build zstd
	$(MAKE) -f $(firstword $(MAKEFILE_LIST)) package outdir="$(outdir)"

ifeq ($(MAKECMDGOALS),package)
git := git -c safe.directory='*'
work := $(shell mktemp -d)
version := $(shell sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# A release is its tag; any other commit comes before it, in the commits' order.
tagged := $(shell $(git) tag --points-at HEAD | grep -Fx 'v$(version)')
snapshot := $(shell TZ=UTC $(git) log -1 --date=format-local:%Y%m%d%H%M%S --format=%cd.git%h)
release := $(if $(tagged),1,0.$(snapshot))
endif

package:
	test -n "$(version)" && test -n "$(snapshot)"
	mkdir -p "$(outdir)" "$(work)/tree/.cargo"
	$(git) archive --prefix=gargouille-$(version)/ -o "$(work)/gargouille-$(version).tar.gz" HEAD
	$(git) archive HEAD | tar -x -C "$(work)/tree"
	cd "$(work)/tree" && { cat .cargo/config.toml; echo; cargo vendor --locked --versioned-dirs vendor; } > "$(work)/config.toml"
	mv "$(work)/config.toml" "$(work)/tree/.cargo/config.toml"
	tar -C "$(work)/tree" --sort=name --owner=0 --group=0 --numeric-owner -cf - vendor .cargo/config.toml \
		| zstd -T0 -10 -q -o "$(work)/gargouille-$(version)-vendor.tar.zst"
	sed -e 's/@VERSION@/$(version)/' -e 's/@RELEASE@/$(release)/' rpm/gargouille.spec > "$(work)/gargouille.spec"
	rpmbuild -bs --define "_sourcedir $(work)" --define "_srcrpmdir $(outdir)" "$(work)/gargouille.spec"
	rm -rf "$(work)"
