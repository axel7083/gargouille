# 0006. GPL-3.0-or-later

Date: 2026-12-04. Status: accepted.

## Context

Gargouille was released under Apache-2.0 up to and including 0.1.0. A permissive licence lets
anyone ship a modified, closed-source Gargouille. The project should stay open source, and so
should anything built from it.

Every dependency is permissive (`deny.toml`), MPL-2.0 (which allows combining with GPL code) or
CDLA-Permissive-2.0 (data); the bundled fonts are under the SIL Open Font License, which allows
bundling with software under any licence. Apache-2.0 code can be combined with GPL version 3 but
not with version 2.

All commits so far are by one author, so the licence can change without anyone else's consent.

## Options

| | Modified versions stay open | Notes |
|---|---|---|
| Apache-2.0 | No | The licence up to 0.1.0 |
| MPL-2.0 | Only the files we wrote | New files can be closed |
| GPL-3.0-or-later | Yes, when distributed | The common choice for a desktop app |
| AGPL-3.0-or-later | Yes, also when offered over a network | The network clause adds little for a desktop app |

## Decision

Gargouille is licensed under the GNU General Public License, version 3 or (at the recipient's
option) any later version: `GPL-3.0-or-later` in `Cargo.toml`, `LICENSE`, `NOTICE` and the
Flatpak's metainfo.

## Consequences

- Versions up to and including 0.1.0 stay available under Apache-2.0; later versions are
  GPL-3.0-or-later.
- Whoever distributes Gargouille, modified or not, must offer its source under the same licence.
- Contributions are accepted under GPL-3.0-or-later.
- Dependencies stay permissive (`deny.toml`), which keeps the licence free to change again.
- Not accepted by Apple's App Store; the Flatpak and our own packages are unaffected.
