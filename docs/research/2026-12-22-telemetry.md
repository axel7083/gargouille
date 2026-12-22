# Telemetry: crash reports and usage events

Date: 2026-12-22. Research before any design: which options fit a desktop app, with an open
format and no paid telemetry service. Nothing here is decided or built.

Each finding says how it was checked: **code** (read in source, a manifest or a repository's
README), **docs** (a project's site), or **inferred** (reasoning, or an estimate). Nothing was run.

## What Gargouille has

- `tracing`, to stderr and a rotating local file ([diagnostics](../configuration/diagnostics.md)).
  No crash capture, and no telemetry (code).
- The logs name repositories, items and connections. Exporting `tracing` as it is would send
  them, so telemetry needs its own fixed list of events (inferred).

## OpenTelemetry in a desktop app

- **Rust:** in 0.33.1, logs are stable: API, SDK and OTLP exporter. The exporter's optional
  `reqwest` is 0.13, the version Gargouille uses (code:
  [opentelemetry-rust](https://github.com/open-telemetry/opentelemetry-rust)).
- **Crashes:** the client-side conventions define an
  [`app.crash`](https://github.com/open-telemetry/semantic-conventions-client-side/blob/main/docs/events/app.md)
  event, with the exception's type, message and stack trace. It may be sent by a later run of the
  app. Its stability is "development", and the latest release is `v0.2.0-dev` (code).
- **It describes a crash, it does not capture one:** a panic hook can cover panics; native crashes
  need another tool (inferred).
- **Platforms:** the [client apps pages](https://opentelemetry.io/docs/platforms/client-apps/)
  have sections for Android, iOS and the web, none for desktop (docs).
- **Sending:** a key shipped in the app is public. The endpoint needs limits and a list of
  accepted events, and anyone can still forge data (inferred).
- **Signal:** events (OTLP logs) suit "this feature was used" better than metrics, with many
  short-lived installs (inferred).

## Other tools

| Tool | For | Limits | Checked |
|---|---|---|---|
| [Sentry SDK](https://github.com/getsentry/sentry-rust) (MIT) | Panics; native crashes with `sentry-minidump`, from a separate process | Sentry's own protocol | code |
| [GlitchTip](https://gitlab.com/glitchtip/glitchtip-backend) (MIT) | A server for the Sentry SDK | Minidumps: not checked | code |
| [Bugsink](https://github.com/bugsink/bugsink) | The same, with code for minidumps | PolyForm Shield: not an open source licence | code |
| [Aptabase](https://github.com/aptabase/aptabase) (AGPL-3.0 server) | Usage analytics | A Tauri plugin; no plain Rust SDK found | code |

- A minidump copies process memory, which can hold tokens and private content (inferred).
- Zed sends [crashes to Sentry and usage events elsewhere](https://zed.dev/docs/telemetry) (docs),
  with a setting for each, both
  [on by default](https://github.com/zed-industries/zed/blob/424843ec7fd80495be12ed3d7daaa4f4dbc4dacf/assets/settings/default.json#L1749)
  (code).

## A self-hosted path

A small public server receives, a private storage server keeps:

```text
Gargouille ──HTTPS──> public server                      private storage server
  OTLP logs           nginx: TLS, rate and size limits
                      Collector: known events only
                      small capped buffer      <──pull── raw files, queries
                                                private
                                                network
```

- **Pull, not push:** the public server is the exposed one. If the storage server fetches the
  files, the public one needs no route to it. The files stay untrusted input (inferred).
- **Private network:** with Tailscale, access rules are deny-by-default, but a policy file without
  an `acls` section [allows everything](https://tailscale.com/kb/1018/acls) (docs).
- **Filtering:** the Collector's `filter` processor drops events and `transform` keeps only named
  attributes (`keep_keys`). The filter is alpha for logs (code:
  [collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib)).
- **Buffer:** the Collector's
  [`file` exporter](https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/exporter/fileexporter)
  (alpha for logs) rotates **by size only**; `max_days` and `max_backups` delete only rotated
  files (code). With little traffic, a large `max_megabytes` keeps data for weeks. Files of 1 MB,
  2,000 of them and 3 days cap the buffer near 2 GB and keep retention short, except for the file
  being written (inferred).
- **Queries:** the files are newline-delimited JSON (code), which DuckDB can read without a server
  (inferred).

Size of a 3-day buffer, assuming 1 KB per event and 50 events per user per day (inferred):

| Daily users | Per day | 3 days |
|---|---|---|
| 100 | 5 MB | 15 MB |
| 1,000 | 50 MB | 150 MB |
| 10,000 | 500 MB | 1.5 GB |

## What this suggests

1. **A local crash report first:** saved on a panic, shown in full at the next start, sent or
   attached to an issue by the user. It needs no server.
2. **Then one OTLP path** for crash reports and usage events, each opt-in with its own switch.
   Events come from a fixed Rust type, without free text except a panic's message and stack
   trace, which the user sees first.
3. **The app never depends on it:** events are dropped when the server does not answer.

## Open questions

- What to learn first: why the app fails, or what people use?
- An install ID, rotated or none? Without one, there are no retention figures.
- Who operates the servers, how long data is kept, and what the privacy notice says (GDPR).
- Are native crashes frequent enough to need minidumps?
