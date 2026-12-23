# COPR's "make srpm" (docs/packaging.md). COPR gives `outdir`, and a Fedora with none of the tools.

outdir ?= $(CURDIR)/target/rpm
tools := cargo git rpmbuild zstd

.PHONY: srpm
srpm:
	for tool in $(tools); do command -v $$tool || missing=1; done >/dev/null; \
		[ -z "$$missing" ] || dnf install -y cargo git-core rpm-build zstd
	bash .copr/srpm.sh "$(outdir)"
