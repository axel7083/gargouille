# 0002. App id `dev.gargouille.Gargouille`

Date: 2026-12-01. Status: accepted.

## Context

The package id, the GPUI app identity, notifications, the keyring service and the data
directories must share one stable id. Flatpak needs it in reverse-DNS form.

## Decision

`dev.gargouille.Gargouille`, matching the `gargouille.dev` domain. It is
`AppIdentity::GARGOUILLE` in `gargouille-platform`, and every other place takes it from there.

## Consequences

- The id must not change once released: it names the user's data and keyring entries.
- Flathub verifies an id through control of its domain.
- `io.github.axel7083.Gargouille` was rejected: it ties the app to a personal account.
