//! Adding a connection, in a dialog: its kind, its address, how Gargouille signs in (the forge's
//! login tool, a token, or no account); its name under "Advanced", made from the address. And
//! replacing a connection's token.

use std::sync::Arc;

use gargouille_engine::{FoundLoginCli, LoginCliError, LoginClis, NewConnection, SourcesFile, account};
use gargouille_source::{Auth, TokenUse};
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{Space, Typography, TypographyExt as _};
use gargouille_ui::{
    Collapsible, Dialog, Field, Input, InputEvent, InputState, Label, RadioGroup, Toggle, ToggleGroup, close_dialog,
    open_dialog,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable as _, SharedString, Subscription, Task, WeakEntity, Window,
};

use super::layout::column;
use super::{Settings, host};
use crate::{Setup, text};

/// How the connection signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignIn {
    /// With the token of the forge's login tool (`gh`, `glab`), read once.
    LoginCli,
    /// With a token pasted.
    Token,
    /// Without an account: public data only.
    NoAccount,
}

/// Where the token of a connection being added comes from.
enum TokenFrom {
    Typed(String),
    LoginCli { cli: FoundLoginCli, host: String },
    Nowhere,
}

/// A connection being added, checked: written to `sources.toml` once its token is kept.
struct Adding {
    id: String,
    file: SourcesFile,
    token: TokenFrom,
}

/// The site most connections of a kind use, to start from.
fn default_url(kind: &str) -> &'static str {
    match kind {
        "github" => "https://github.com",
        "gitlab" => "https://gitlab.com",
        _ => "https://",
    }
}

/// A name for a connection to `url` (of kind `kind`), not among `taken`: `https://github.com` →
/// `github`, `https://gitlab.example.com` → `gitlab-example`, then `github-2`…
fn suggest_name(url: &str, kind: &str, taken: &[String]) -> String {
    let host = host(url);
    let host = host.split(['/', ':']).next().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let mut parts: Vec<&str> = host.split('.').filter(|part| !part.is_empty()).collect();
    if parts.len() > 1 {
        // The top-level domain says nothing of the connection.
        parts.pop();
    }
    let mut base = String::new();
    for c in parts.join("-").chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = match base.trim_matches('-') {
        "" => kind.to_owned(),
        base => base.to_owned(),
    };
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{base}-{n}");
        n += 1;
    }
    name
}

/// The "add a connection" dialog's state.
struct ConnectionForm {
    settings: WeakEntity<Settings>,
    setup: Arc<Setup>,
    /// The kinds, in the order shown: their id and name.
    kinds: Vec<(&'static str, SharedString)>,
    kind: usize,
    url: Entity<InputState>,
    name: Entity<InputState>,
    email: Entity<InputState>,
    token: Entity<InputState>,
    /// The name last made from the address: replaced as the address changes, unless the user
    /// wrote another.
    suggested: String,
    sign_in: SignIn,
    /// Whether the user chose how to sign in: the login tool is no longer chosen for them.
    sign_in_chosen: bool,
    /// The forge's login tool for the kind and address, when it is installed.
    login_cli: Option<FoundLoginCli>,
    /// Where the login tools are, each looked up once.
    login_clis: LoginClis,
    advanced: bool,
    url_error: Option<SharedString>,
    name_error: Option<SharedString>,
    sign_in_error: Option<SharedString>,
    /// What went wrong saving: the file, the keychain.
    error: Option<SharedString>,
    /// Reading the token and saving; the dialog waits for it.
    saving: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl ConnectionForm {
    fn kind_id(&self) -> &'static str {
        self.kinds.get(self.kind).map_or("", |(id, _)| id)
    }

    fn taken(&self, cx: &App) -> Vec<String> {
        self.settings.upgrade().map_or_else(Vec::new, |settings| {
            settings
                .read(cx)
                .connections()
                .iter()
                .map(|connection| connection.id.clone())
                .collect()
        })
    }

    /// The ways to sign in offered: the login tool first, when it is installed.
    fn offered(&self) -> Vec<SignIn> {
        self.login_cli
            .as_ref()
            .map(|_| SignIn::LoginCli)
            .into_iter()
            .chain([SignIn::Token, SignIn::NoAccount])
            .collect()
    }

    /// The address changed, or the kind: a name made from it, unless the user wrote one; the
    /// login tool for its host.
    fn address_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url.read(cx).value().trim().to_owned();
        let name = self.name.read(cx).value().trim().to_owned();
        if name == self.suggested {
            let suggested = suggest_name(&url, self.kind_id(), &self.taken(cx));
            self.name
                .update(cx, |input, cx| input.set_value(suggested.clone(), window, cx));
            self.suggested = suggested;
        }
        self.login_cli = self.find_login_cli(cx);
        if self.login_cli.is_some() && !self.sign_in_chosen {
            self.sign_in = SignIn::LoginCli;
        } else if self.login_cli.is_none() && self.sign_in == SignIn::LoginCli {
            self.sign_in = SignIn::Token;
        }
        self.url_error = None;
        cx.notify();
    }

    /// The login tool for the kind and address as they are now, if it is installed (its program
    /// looked up the first time only): on each change, never while drawing.
    fn find_login_cli(&mut self, cx: &App) -> Option<FoundLoginCli> {
        let url = self.url.read(cx).value().trim().to_owned();
        let cli = self.setup.kind(self.kind_id())?.login_cli(&url)?;
        self.login_clis.find(cli)
    }

    fn set_kind(&mut self, kind: usize, window: &mut Window, cx: &mut Context<Self>) {
        if kind == self.kind || kind >= self.kinds.len() {
            return;
        }
        self.kind = kind;
        let url = default_url(self.kind_id());
        self.url.update(cx, |input, cx| input.set_value(url, window, cx));
        self.address_changed(window, cx);
    }

    /// The connection the form describes, checked against `sources.toml`, and where its token
    /// comes from; `None` with the reasons shown when it cannot be added.
    fn adding(&mut self, cx: &mut Context<Self>) -> Option<Adding> {
        let read = |input: &Entity<InputState>, cx: &App| input.read(cx).value().trim().to_owned();
        let kind = self.kind_id().to_owned();
        let (url, id, email, token) = (
            read(&self.url, cx),
            read(&self.name, cx),
            read(&self.email, cx),
            read(&self.token, cx),
        );
        self.url_error =
            (!url.starts_with("https://") || url.len() <= "https://".len()).then(|| text("settings.error.url"));
        self.name_error = (id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .then(|| text("settings.error.id"));
        self.sign_in_error = (self.sign_in == SignIn::Token && token.is_empty()).then(|| text("settings.error.token"));
        self.error = None;
        if self.name_error.is_some() {
            // Where it can be seen.
            self.advanced = true;
        }
        cx.notify();
        if self.url_error.is_some() || self.name_error.is_some() || self.sign_in_error.is_some() {
            return None;
        }
        let token = match self.sign_in {
            SignIn::Token => TokenFrom::Typed(token),
            SignIn::NoAccount => TokenFrom::Nowhere,
            SignIn::LoginCli => {
                // Asked for the address as it is now: the one shown may have been found for another.
                let Some(cli) = self.find_login_cli(cx) else {
                    self.sign_in = SignIn::Token;
                    return None;
                };
                TokenFrom::LoginCli { cli, host: host(&url) }
            }
        };
        let mut options = Vec::new();
        let kind_options = self.setup.kind(&kind).map_or(&[][..], |kind| kind.connection_options());
        if kind_options.contains(&"email") && self.sign_in != SignIn::NoAccount && !email.is_empty() {
            options.push(("email".to_owned(), email));
        }
        let connection = NewConnection {
            id: id.clone(),
            kind,
            url,
            auth: if self.sign_in == SignIn::NoAccount {
                Auth::None
            } else {
                Auth::Token
            },
            options,
        };
        // Checked now; written once the token is kept, so no connection is ever without its token.
        let file = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            file.add_connection(&connection)?;
            Ok(file)
        });
        match file {
            Ok(file) => Some(Adding { id, file, token }),
            Err(error) => {
                self.error = Some(error.to_string().into());
                None
            }
        }
    }
}

/// Why a connection could not be saved: its sign-in (the login tool), or the rest.
enum Failed {
    SignIn(SharedString),
    Saving(SharedString),
}

/// The message for a login tool that gave no token for `host`.
fn login_cli_failed(program: &str, host: &str, error: LoginCliError) -> SharedString {
    let message = match error {
        LoginCliError::NoLogin { said } => {
            tracing::info!(program, said, "no login for the connection's host");
            rust_i18n::t!("settings.error.no_login", program = program, host = host)
        }
        LoginCliError::Run(error) => rust_i18n::t!("settings.error.login_cli", error = error),
    };
    message.into_owned().into()
}

/// Adds the connection `form` describes: reads its token (the login tool's, off the UI thread),
/// keeps it, writes `sources.toml`, starts the engine again and closes the dialog; or says why
/// not, the dialog staying open.
fn submit(form: &Entity<ConnectionForm>, window: &mut Window, cx: &mut App) {
    if form.read(cx).saving.is_some() {
        return;
    }
    let Some(adding) = form.update(cx, |form, cx| form.adding(cx)) else {
        window.refresh();
        return;
    };
    let (vault, settings) = {
        let form = form.read(cx);
        (Arc::clone(&form.setup.vault), form.settings.clone())
    };
    let weak = form.downgrade();
    let Adding { id, file, token } = adding;
    let task = window.spawn(cx, async move |cx| {
        let token = match token {
            TokenFrom::Typed(token) => Ok(Some(token)),
            TokenFrom::Nowhere => Ok(None),
            TokenFrom::LoginCli { cli, host } => cx
                .background_spawn(async move { cli.read_token().map_err(|error| (cli.program(), error)) })
                .await
                .map(Some)
                .map_err(|(program, error)| Failed::SignIn(login_cli_failed(program, &host, error))),
        };
        let saved = match token {
            Ok(token) => {
                let stored = match token {
                    Some(token) => vault
                        .set(account(&id, TokenUse::Read), token)
                        .await
                        .map_err(|error| format!("{}: {error}", text("settings.error.keychain"))),
                    None => Ok(()),
                };
                stored
                    .and_then(|()| file.save().map_err(|error| error.to_string()))
                    .map_err(|error| Failed::Saving(error.into()))
            }
            Err(failed) => Err(failed),
        };
        let _ = cx.update(|window, cx| {
            let _ = weak.update(cx, |form, cx| {
                form.saving = None;
                match &saved {
                    Err(Failed::SignIn(error)) => form.sign_in_error = Some(error.clone()),
                    Err(Failed::Saving(error)) => form.error = Some(error.clone()),
                    Ok(()) => {}
                }
                cx.notify();
            });
            if saved.is_ok() {
                let _ = settings.update(cx, |settings, cx| settings.changed(cx));
                close_dialog(window, cx);
            }
            window.refresh();
        });
    });
    form.update(cx, |form, cx| {
        form.saving = Some(task);
        cx.notify();
    });
    window.refresh();
}

/// Opens the "add a connection" dialog over the window; once added, the connection is in
/// `sources.toml` and the engine starts again on it.
pub fn add_connection(settings: &Entity<Settings>, window: &mut Window, cx: &mut App) {
    let setup = Arc::clone(settings.read(cx).setup());
    let kinds: Vec<(&'static str, SharedString)> = setup
        .kinds
        .iter()
        .map(|kind| (kind.id(), SharedString::from(kind.identity().name)))
        .collect();
    let first = kinds.first().map_or("", |(id, _)| id);
    let url = cx.new(|cx| InputState::new(window, cx).default_value(default_url(first)));
    let name = cx.new(|cx| InputState::new(window, cx));
    let email = cx.new(|cx| InputState::new(window, cx).placeholder("me@example.com"));
    let token = cx.new(|cx| InputState::new(window, cx).masked(true));
    let programs = setup.programs.clone();
    let form = cx.new(|cx| {
        let subscriptions = vec![
            cx.subscribe_in(
                &url,
                window,
                |form: &mut ConnectionForm, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        form.address_changed(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &token,
                window,
                |form: &mut ConnectionForm, _, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) && form.sign_in_error.is_some() {
                        form.sign_in_error = None;
                        cx.notify();
                    }
                },
            ),
        ];
        let mut form = ConnectionForm {
            settings: settings.downgrade(),
            setup,
            kinds,
            kind: 0,
            url: url.clone(),
            name,
            email,
            token,
            suggested: String::new(),
            sign_in: SignIn::Token,
            sign_in_chosen: false,
            login_cli: None,
            login_clis: LoginClis::new(programs),
            advanced: false,
            url_error: None,
            name_error: None,
            sign_in_error: None,
            error: None,
            saving: None,
            _subscriptions: subscriptions,
        };
        form.address_changed(window, cx);
        form
    });
    open_dialog(window, cx, move |_, cx| {
        let (body, add) = (form.clone(), form.clone());
        let saving = form.read(cx).saving.is_some();
        Dialog::new(text("settings.add"))
            .body(move |_, cx| render_form(&body, cx))
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .checked_action(
                text(if saving {
                    "settings.add.adding"
                } else {
                    "settings.add.button"
                }),
                true,
                move |_, window, cx| {
                    submit(&add, window, cx);
                    false
                },
            )
    });
    // The first field to type in has the focus.
    let focus = url.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
}

/// What a way of signing in is called, `program` being the login tool's.
fn sign_in_label(sign_in: SignIn, program: &str) -> SharedString {
    match sign_in {
        SignIn::LoginCli => rust_i18n::t!("settings.token.from_cli", program = program)
            .into_owned()
            .into(),
        SignIn::Token => text("settings.sign_in.token"),
        SignIn::NoAccount => text("settings.sign_in.none"),
    }
}

/// The kinds to choose from, side by side, `state`'s pressed.
fn kind_toggles(form: &Entity<ConnectionForm>, state: &ConnectionForm) -> ToggleGroup {
    state.kinds.iter().enumerate().fold(
        ToggleGroup::new("add-kind", text("settings.kind"))
            .single(true)
            .segmented(true)
            .outline(true)
            .on_click({
                let form = form.clone();
                move |pressed: &Vec<bool>, window, cx| {
                    if let Some(kind) = pressed.iter().position(|pressed| *pressed) {
                        form.update(cx, |form, cx| form.set_kind(kind, window, cx));
                    }
                    window.refresh();
                }
            }),
        |group, (index, (_, name))| {
            group.child(Toggle::new(("add-kind", index), name.clone()).checked(index == state.kind))
        },
    )
}

/// The dialog's fields.
fn render_form(form: &Entity<ConnectionForm>, cx: &App) -> AnyElement {
    let state = form.read(cx);
    let program = state.login_cli.as_ref().map_or("", FoundLoginCli::program);
    let kinds = kind_toggles(form, state);
    let offered = state.offered();
    let sign_in_description = match state.sign_in {
        SignIn::LoginCli => rust_i18n::t!("settings.sign_in.cli.description", program = program)
            .into_owned()
            .into(),
        SignIn::Token => text("settings.token.description"),
        SignIn::NoAccount => text("settings.sign_in.none.description"),
    };
    let choice = offered
        .iter()
        .fold(
            RadioGroup::new("add-auth-choice", text("settings.sign_in")),
            |group, way| group.option(sign_in_label(*way, program)),
        )
        .selected(offered.iter().position(|way| *way == state.sign_in))
        .on_change({
            let (form, offered) = (form.clone(), offered.clone());
            move |index, window, cx| {
                if let Some(way) = offered.get(*index).copied() {
                    form.update(cx, |form, cx| {
                        form.sign_in = way;
                        form.sign_in_chosen = true;
                        form.sign_in_error = None;
                        cx.notify();
                    });
                }
                window.refresh();
            }
        });
    let wants_email = state
        .setup
        .kind(state.kind_id())
        .is_some_and(|kind| kind.connection_options().contains(&"email"));
    let token = state.sign_in == SignIn::Token;
    column()
        .gap(Space::Lg)
        .child(Field::new("add-kind-field", text("settings.kind")).control(kinds))
        .child(
            Field::new("add-url-field", text("settings.url"))
                .error(state.url_error.clone())
                .control(Input::new("add-url-input", &state.url, text("settings.url"))),
        )
        .child(
            Field::new("add-auth", text("settings.sign_in"))
                .description(sign_in_description)
                .error(state.sign_in_error.clone().filter(|_| !token))
                .control(choice),
        )
        .when(token, |fields| {
            fields.child(
                Field::new("add-token-field", text("settings.token"))
                    .error(state.sign_in_error.clone())
                    .control(Input::new("add-token-input", &state.token, text("settings.token"))),
            )
        })
        .when(token && wants_email, |fields| {
            fields.child(
                Field::new("add-email-field", text("settings.email"))
                    .description(text("settings.email.description"))
                    .control(Input::new("add-email-input", &state.email, text("settings.email"))),
            )
        })
        .child(
            Collapsible::new("add-advanced", text("settings.advanced"))
                .open(state.advanced)
                .on_toggle({
                    let form = form.clone();
                    move |open, window, cx| {
                        form.update(cx, |form, cx| {
                            form.advanced = *open;
                            cx.notify();
                        });
                        window.refresh();
                    }
                })
                .content(
                    Field::new("add-name-field", text("settings.id"))
                        .description(text("settings.id.description"))
                        .error(state.name_error.clone())
                        .control(Input::new("add-name-input", &state.name, text("settings.id"))),
                ),
        )
        .children(state.error.clone().map(|error| {
            Label::new(error)
                .id("add-error")
                .typography(Typography::Sm)
                .text_color(cx.colors().danger)
        }))
        .into_any_element()
}

/// The "replace the token" dialog's state.
struct TokenForm {
    settings: WeakEntity<Settings>,
    setup: Arc<Setup>,
    id: String,
    host: String,
    token: Entity<InputState>,
    /// The forge's login tool for the connection, when it is installed.
    login_cli: Option<FoundLoginCli>,
    use_login_cli: bool,
    error: Option<SharedString>,
    saving: Option<Task<()>>,
}

/// Keeps the token `form` says for its connection, then starts the engine again on it and
/// closes the dialog; or says why not.
fn submit_token(form: &Entity<TokenForm>, window: &mut Window, cx: &mut App) {
    let state = form.read(cx);
    if state.saving.is_some() {
        return;
    }
    let token = state.token.read(cx).value().trim().to_owned();
    let cli = state.login_cli.clone().filter(|_| state.use_login_cli);
    if cli.is_none() && token.is_empty() {
        form.update(cx, |form, cx| {
            form.error = Some(text("settings.error.token_only"));
            cx.notify();
        });
        window.refresh();
        return;
    }
    let (vault, settings, id, host) = (
        Arc::clone(&state.setup.vault),
        state.settings.clone(),
        state.id.clone(),
        state.host.clone(),
    );
    let weak = form.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let token = match cli {
            Some(cli) => cx
                .background_spawn(async move { cli.read_token().map_err(|error| (cli.program(), error)) })
                .await
                .map_err(|(program, error)| login_cli_failed(program, &host, error)),
            None => Ok(token),
        };
        let saved = match token {
            Ok(token) => vault
                .set(account(&id, TokenUse::Read), token)
                .await
                .map_err(|error| SharedString::from(format!("{}: {error}", text("settings.error.keychain")))),
            Err(error) => Err(error),
        };
        let _ = cx.update(|window, cx| {
            let _ = weak.update(cx, |form, cx| {
                form.saving = None;
                form.error = saved.as_ref().err().cloned();
                cx.notify();
            });
            if saved.is_ok() {
                let _ = settings.update(cx, |settings, cx| settings.changed(cx));
                close_dialog(window, cx);
            }
            window.refresh();
        });
    });
    form.update(cx, |form, cx| {
        form.saving = Some(task);
        cx.notify();
    });
    window.refresh();
}

/// Opens the dialog replacing the token of connection `id`: pasted, or read from the forge's login
/// tool; the engine starts again on it.
pub fn replace_token(settings: &Entity<Settings>, id: &str, window: &mut Window, cx: &mut App) {
    let (setup, connection) = {
        let settings = settings.read(cx);
        (Arc::clone(settings.setup()), settings.connection(id).cloned())
    };
    let Some(connection) = connection else { return };
    let host = host(&connection.url);
    let login_cli = setup
        .kind(&connection.kind)
        .and_then(|kind| kind.login_cli(&connection.url))
        .and_then(|cli| LoginClis::new(setup.programs.clone()).find(cli));
    let token = cx.new(|cx| InputState::new(window, cx).masked(true));
    let form = cx.new(|_| TokenForm {
        settings: settings.downgrade(),
        setup,
        id: id.to_owned(),
        host: host.clone(),
        token: token.clone(),
        use_login_cli: login_cli.is_some(),
        login_cli,
        error: None,
        saving: None,
    });
    let title: SharedString = rust_i18n::t!("settings.token.replace.title", connection = host)
        .into_owned()
        .into();
    open_dialog(window, cx, move |_, _| {
        let (body, save) = (form.clone(), form.clone());
        Dialog::new(title.clone())
            .body(move |_, cx| render_token_form(&body, cx))
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .checked_action(text("settings.token.replace.save"), true, move |_, window, cx| {
                submit_token(&save, window, cx);
                false
            })
    });
    let focus = token.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
}

fn render_token_form(form: &Entity<TokenForm>, cx: &App) -> AnyElement {
    let state = form.read(cx);
    let mut fields = column().gap(Space::Lg);
    if let Some(cli) = &state.login_cli {
        let program = cli.program();
        let choice = RadioGroup::new("token-choice", text("settings.sign_in"))
            .option(sign_in_label(SignIn::LoginCli, program))
            .option(sign_in_label(SignIn::Token, program))
            .selected(Some(usize::from(!state.use_login_cli)))
            .on_change({
                let form = form.clone();
                move |index, window, cx| {
                    form.update(cx, |form, cx| {
                        form.use_login_cli = *index == 0;
                        form.error = None;
                        cx.notify();
                    });
                    window.refresh();
                }
            });
        fields = fields.child(Field::new("token-auth", text("settings.sign_in")).control(choice));
    }
    let pasted = !state.use_login_cli || state.login_cli.is_none();
    fields
        .when(pasted, |fields| {
            fields.child(
                Field::new("token-field", text("settings.token"))
                    .description(text("settings.token.description"))
                    .error(state.error.clone())
                    .control(Input::new("token-input", &state.token, text("settings.token"))),
            )
        })
        .when(!pasted, |fields| {
            fields.children(state.error.clone().map(|error| {
                Label::new(error)
                    .id("token-error")
                    .typography(Typography::Sm)
                    .text_color(cx.colors().danger)
            }))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::suggest_name;

    #[test]
    fn a_name_is_made_from_the_address_and_is_not_taken() {
        assert_eq!(suggest_name("https://github.com", "github", &[]), "github");
        assert_eq!(
            suggest_name("https://gitlab.example.com/", "gitlab", &[]),
            "gitlab-example"
        );
        assert_eq!(suggest_name("https://www.example.org", "jira", &[]), "example");
        assert_eq!(suggest_name("https://", "jira", &[]), "jira");
        let taken = vec!["github".to_owned()];
        assert_eq!(suggest_name("https://github.com", "github", &taken), "github-2");
    }
}
