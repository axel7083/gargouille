# Clones and worktrees

A session can work in git ([architecture](../architecture.md)): in a worktree of a clone of its
own, or in the clone itself. Gargouille's clones and the worktrees it creates are in the data
directory (`~/.local/share/gargouille` on Linux): `clones/<connection>/<repository>` and
`worktrees/<name>`, each worktree on a branch `gargouille/<name>`. A worktree Gargouille created
is removed with its session (with its branch and its snapshots, `refs/gargouille/<session>/*`);
a clone of the user's is never removed. There is no setting for where they go: the data
directory is the app's, like its database, and no configuration file is about Gargouille's own
files (`sources.toml` is the connections, `agents.toml` the agents).

A session about an item starts in git from the item when Gargouille's git reaches its
repository: in a worktree at a pull or merge request's head, at the default branch, or in the
clone itself; the folder given is the user's clone. It starts from its first message in its
tab or from a view's "Start a session". A session started from the Agents place works in its
folder, without git. Its changes, its push and the pull or merge requests it opened are in its
tab and its details.

When Gargouille itself runs git against a forge (a clone, a fetch, a push the user asked for), it
gives the connection's token to that one git process in its environment, as an HTTP header
scoped to the forge's URL; never in an argument, a remote URL, `.git/config` or a credential
store. It runs no repository hook then (a push skips `pre-push`; Git LFS objects are not pushed
by it). The agents never get a token: they run git with whatever the user has (SSH keys, a `gh`
or `glab` login, a credential helper).
