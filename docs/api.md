# The service's API

`gargouille-cli serve` runs the engine as a local service; the CLI's commands and the desktop
are its clients ([epic](https://github.com/axel7083/gargouille/issues/39)). The contract lives in
`gargouille-api`, which both sides use: these are its types, not copies.

## Transport

A unix socket in the user's runtime directory (a named pipe on Windows), private to the user.
**Never TCP**, not even on localhost: a web page can reach a localhost port, not a socket. Anything
that can call the socket can already read the user's tokens, so it gives no new power.

## Versions

`GET /version` answers `{"api": 1, "release": "0.2.0"}`. A client talks to a service whose `api` is
its own and refuses any other with a clear message. Additive changes (an endpoint, an optional
field, an event) keep `api`; anything an existing client would misread bumps it. The desktop
restarts a service older than itself from the CLI it bundles.

## Requests

JSON bodies. Paths with `{key}` take an item key's text form, percent-encoded
(`github%3Agithub.com%2Facme%2Fwidget%2112`).

| Method and path | Body | Answer |
|---|---|---|
| `GET /version` | | `Version` |
| `GET /status` | | `Status` |
| `GET /inbox?include_done=&care=` | | the inbox rows |
| `GET /items/{key}` | | the item as its panel shows it, or `null` |
| `POST /items/{key}/details` | | nothing; the details arrive as a `changes` event |
| `POST /items/{key}/done` | `{"origin": "cli"}` | nothing |
| `POST /items/{key}/reopen` | | nothing |
| `POST /items/{key}/care` | `{"care": "later"}` | nothing |
| `POST /items/{key}/actions` | `{"origin": "click", "action": {"action": "mark_done"}}` | a receipt |
| `POST /sync` | | nothing |
| `GET /connections/{id}/account` | | the token's account |
| `GET /events` | | a stream of events |

Errors answer `{"message": "…"}` with `400` (a bad request), `404` (unknown), `502` (the source
failed) or `503` (the connection is not connected).

## Events

`GET /events` streams [server-sent events](https://html.spec.whatwg.org/multipage/server-sent-events.html),
one JSON event per frame:

| Event | When | Carries |
|---|---|---|
| `changes` | a store commit | its revision (also the frame's `id`), what it touched, the touched items' inbox rows |
| `notification` | something needs the user now | the item's key, title and link |
| `status` | syncing changed | the status |
| `reset` | a client resumed from a revision the service no longer keeps | the revision to resume from, after reading everything again |

A client keeps the last `id` and sends it back as `Last-Event-ID` when it reconnects; the service
replays the commits after it.
