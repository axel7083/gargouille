# Changelog

What changed in each release of Gargouille, from the titles of its pull requests
([releasing](docs/releasing.md)).

## [0.2.0](https://github.com/axel7083/gargouille/releases/tag/v0.2.0) - 2026-12-04

### Breaking changes

- **config:** sources.toml has a required version ([#92](https://github.com/axel7083/gargouille/pull/92))
- remove gargouille-cli, Gargouille is desktop only ([#125](https://github.com/axel7083/gargouille/pull/125))

### Added

- **gitlab:** GitLab todos and merge requests to review in the inbox ([#80](https://github.com/axel7083/gargouille/pull/80))
- **app:** desktop notifications and the status bar ([#79](https://github.com/axel7083/gargouille/pull/79))
- **jira:** Jira tickets from JQL queries and saved filters in the inbox ([#81](https://github.com/axel7083/gargouille/pull/81))
- **sources:** board feeds from GitHub Projects and Jira boards ([#82](https://github.com/axel7083/gargouille/pull/82))
- **engine:** edit sources.toml in place ([#105](https://github.com/axel7083/gargouille/pull/105))
- **desktop:** add and remove connections and their tokens in a settings window ([#106](https://github.com/axel7083/gargouille/pull/106))
- **desktop:** add and remove feeds in the settings window ([#108](https://github.com/axel7083/gargouille/pull/108))
- **agents:** one session with a coding agent over ACP ([#133](https://github.com/axel7083/gargouille/pull/133))
- **agents:** record real sessions, replay them in tests ([#138](https://github.com/axel7083/gargouille/pull/138))
- **agents:** configured agents, failures explained, sign-in ([#140](https://github.com/axel7083/gargouille/pull/140))
- **agents:** permission requests and questions go to the user ([#141](https://github.com/axel7083/gargouille/pull/141))
- **agents:** session state, plans, config options, commands, usage ([#144](https://github.com/axel7083/gargouille/pull/144))
- **agents:** sessions are stored, listed, resumed and closed ([#146](https://github.com/axel7083/gargouille/pull/146))
- **ui:** design tokens, bundled fonts and checks on sizes ([#117](https://github.com/axel7083/gargouille/pull/117))
- **ui:** actions and display components ([#118](https://github.com/axel7083/gargouille/pull/118))
- **ui:** form components ([#120](https://github.com/axel7083/gargouille/pull/120))
- **ui:** menus, popovers, dialogs, sheets and notifications ([#121](https://github.com/axel7083/gargouille/pull/121))
- **ui:** tabs, sidebar, collapsible, toolbar, status bar and resizable panels ([#122](https://github.com/axel7083/gargouille/pull/122))
- **ui:** items, checks, comments, timeline events and the workspace switcher ([#123](https://github.com/axel7083/gargouille/pull/123))
- **ui:** mockups, round 1: frame H, its places and linked work ([#124](https://github.com/axel7083/gargouille/pull/124))
- **ui:** the frame: AppFrame, SidePanel and DocumentHead ([#137](https://github.com/axel7083/gargouille/pull/137))
- **ui:** lists: GroupedList and SessionRow ([#139](https://github.com/axel7083/gargouille/pull/139))
- **sources:** each source finds its own references and says how its items look ([#142](https://github.com/axel7083/gargouille/pull/142))
- **ui:** Markdown with live item references, one hover card ([#143](https://github.com/axel7083/gargouille/pull/143))
- **ui:** the turns of a conversation: messages, traces, tool calls, plans, confirmations ([#145](https://github.com/axel7083/gargouille/pull/145))
- **ui:** the composer, on an anchored popover, a suggestion list and a typeahead ([#147](https://github.com/axel7083/gargouille/pull/147))
- **ui:** every container and control takes a style; ItemChip; no WorkspaceSwitcher ([#149](https://github.com/axel7083/gargouille/pull/149))
- **agents:** what goes into a prompt ([#148](https://github.com/axel7083/gargouille/pull/148))
- **agents:** sub-agents, child sessions an agent announces (ACP v1) ([#155](https://github.com/axel7083/gargouille/pull/155))
- **ui:** the agent's questions as forms, and changes as diffs ([#157](https://github.com/axel7083/gargouille/pull/157))
- **ui:** keyboard for disclosures and item chips ([#160](https://github.com/axel7083/gargouille/pull/160))
- **agents:** ACP v2 first, v1 a deprecated fallback ([#161](https://github.com/axel7083/gargouille/pull/161))
- **ui:** an item's panel, on shadcn's Item (#114, #151) ([#162](https://github.com/axel7083/gargouille/pull/162))
- **agents:** background work over ACP v2 ([#165](https://github.com/axel7083/gargouille/pull/165))

### Fixed

- **sources:** Jira email and GitHub project feed options are no longer left out ([#104](https://github.com/axel7083/gargouille/pull/104))
- **agents:** stopping an agent no longer fails on macOS when only zombies are left ([#154](https://github.com/axel7083/gargouille/pull/154))
## [0.1.0](https://github.com/axel7083/gargouille/releases/tag/v0.1.0) - 2026-12-02

### Added

- **platform:** app identity and paths ([#12](https://github.com/axel7083/gargouille/pull/12))
- **ui:** Card, MetaLabel, stories and the gallery ([#13](https://github.com/axel7083/gargouille/pull/13))
- **app:** the shell window, i18n, fonts, smoke test on three OSes ([#15](https://github.com/axel7083/gargouille/pull/15))
- **update:** the update crate, signed channels, install kinds ([#16](https://github.com/axel7083/gargouille/pull/16))
- **packaging:** macOS app and Windows installer, packaged smoke test ([#17](https://github.com/axel7083/gargouille/pull/17))
- **core:** model, source traits and store ([#42](https://github.com/axel7083/gargouille/pull/42))
- **engine:** the backend facade ([#45](https://github.com/axel7083/gargouille/pull/45))
- **github:** the GitHub source and the shared HTTP client ([#46](https://github.com/axel7083/gargouille/pull/46))
- **cli:** gargouille-cli ([#47](https://github.com/axel7083/gargouille/pull/47))
- **app:** the desktop inbox ([#70](https://github.com/axel7083/gargouille/pull/70))

### Fixed

- the small findings of the review on the shell ([#48](https://github.com/axel7083/gargouille/pull/48)) ([#69](https://github.com/axel7083/gargouille/pull/69))

### Dependencies

- base64 0.23, the version already in the graph ([#64](https://github.com/axel7083/gargouille/pull/64)) ([#68](https://github.com/axel7083/gargouille/pull/68))
