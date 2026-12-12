//! An agent's "How it starts" (#588, variant A): its command, found in the login shell's `PATH`
//! or not, and its arguments, each edited in place, one row at a time; its environment variables,
//! one row each, with what each does and where it comes from; adding or editing one in a dialog,
//! with Secret to keep its value in the system keychain (written, never read back unless the user
//! asks to see it).
//!
//! Everything is written to `agents.toml` in place. A built-in agent's entry keeps only what the
//! user changed, and each field is reset to the built-in on its own; a built-in variable is
//! changed and reset, never removed. What each agent needs (its command, arguments, variables,
//! their notes, how to install it) is data of its definition: nothing here knows one agent from
//! another. A change applies to the agent's next session; running ones keep the old settings, and
//! the section says how many do.

use gargouille_engine::{AgentConfig, AgentsConfig, EnvValue, secret_account, valid_variable_name};
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{ControlSize, Space, Tone, Typography, TypographyExt as _, Width};
use gargouille_ui::{
    AlertVariant, ArgumentList, ArgumentRow, Button, ButtonVariant, Checkbox, Dialog, Field, Icon, IconName, IconSize,
    Input, InputEvent, InputState, Item, ItemGroup, ItemSize, KeyValueItem, Label, Menu, MenuItem, Notification,
    SecretLabels, SecretValue, close_dialog, open_dialog, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, Context, Div, Entity, Focusable as _, PathPromptOptions, SharedString,
    Subscription, Task, WeakEntity, Window, div,
};

use super::layout::{column, form_section, surface};
use super::page::eid;
use super::{Settings, SettingsPageView};
use crate::setup::off_the_ui;
use crate::text;

/// The row of "How it starts" edited in place, if one is: the others offer no edit meanwhile.
enum Editing {
    Nothing,
    /// The command, in its field.
    Command(Entity<InputState>),
    /// The arguments, one field each, in order; whether each came with the agent.
    Arguments(Vec<(Entity<InputState>, bool)>),
}

/// What an agent page's "How it starts" holds while the user works on it: the row edited.
pub(super) struct StartEditor {
    settings: Entity<Settings>,
    agent: String,
    editing: Editing,
    /// What is wrong with the row edited.
    error: Option<SharedString>,
    /// The file chooser, open.
    choosing: Option<Task<()>>,
}

impl StartEditor {
    /// Agent `agent`'s, in `settings`.
    pub(super) fn new(settings: Entity<Settings>, agent: String) -> Self {
        Self {
            settings,
            agent,
            editing: Editing::Nothing,
            error: None,
            choosing: None,
        }
    }

    /// The agent, as configured now.
    fn config(&self, cx: &App) -> Option<AgentConfig> {
        self.settings.read(cx).agent(&self.agent).cloned()
    }

    /// Edits the command in place: its field holds the command now, and has the focus.
    fn edit_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.config(cx) else { return };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(agent.command));
        let focus = input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.editing = Editing::Command(input);
        self.error = None;
        cx.notify();
    }

    /// Edits the arguments in place, one field each.
    fn edit_arguments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.config(cx) else { return };
        let built_in = AgentsConfig::builtin_agent(&agent.id).filter(|_| agent.built_in);
        let rows = agent
            .args
            .iter()
            .map(|arg| {
                let came = built_in.is_some_and(|built_in| built_in.args.contains(arg));
                (
                    cx.new(|cx| InputState::new(window, cx).default_value(arg.clone())),
                    came,
                )
            })
            .collect::<Vec<_>>();
        if let Some((first, _)) = rows.first() {
            let focus = first.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        self.editing = Editing::Arguments(rows);
        self.error = None;
        cx.notify();
    }

    /// A new, empty argument after the others, with the focus.
    fn add_argument(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Editing::Arguments(rows) = &mut self.editing else {
            return;
        };
        let input = cx.new(|cx| InputState::new(window, cx));
        let focus = input.read(cx).focus_handle(cx);
        rows.push((input, false));
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Moves the argument at `from` to `to`.
    fn move_argument(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let Editing::Arguments(rows) = &mut self.editing else {
            return;
        };
        if from < rows.len() && to < rows.len() {
            let row = rows.remove(from);
            rows.insert(to, row);
            cx.notify();
        }
    }

    /// Removes the argument at `index`.
    fn remove_argument(&mut self, index: usize, cx: &mut Context<Self>) {
        let Editing::Arguments(rows) = &mut self.editing else {
            return;
        };
        if index < rows.len() {
            rows.remove(index);
            cx.notify();
        }
    }

    /// Leaves the row edited as it was.
    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.editing = Editing::Nothing;
        self.error = None;
        cx.notify();
    }

    /// Writes the row edited to `agents.toml`: the value of the built-in agent is no change, and
    /// takes the file's off (the built-in one comes back).
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(agent) = self.config(cx) else { return };
        let built_in = AgentsConfig::builtin_agent(&agent.id).filter(|_| agent.built_in);
        let id = agent.id.clone();
        let saved = match &self.editing {
            Editing::Nothing => return,
            Editing::Command(input) => {
                let command = input.read(cx).value().trim().to_owned();
                if command.is_empty() {
                    self.error = Some(text("settings.agent.start.command.empty"));
                    cx.notify();
                    return;
                }
                let command = (built_in.map(|built_in| &built_in.command) != Some(&command)).then_some(command);
                self.settings.update(cx, |settings, cx| {
                    settings.change_agents(|file| file.set_command(&id, command.as_deref()), window, cx)
                })
            }
            Editing::Arguments(rows) => {
                let args: Vec<String> = rows
                    .iter()
                    .map(|(input, _)| input.read(cx).value().trim().to_owned())
                    .filter(|arg| !arg.is_empty())
                    .collect();
                let args = (built_in.map(|built_in| &built_in.args) != Some(&args)).then_some(args);
                self.settings.update(cx, |settings, cx| {
                    settings.change_agents(|file| file.set_args(&id, args.as_deref()), window, cx)
                })
            }
        };
        if saved {
            self.cancel(cx);
        }
    }

    /// Asks for the agent's program in the system's file chooser: in the command's field while
    /// it is edited, written as the command otherwise.
    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(text("settings.agent.start.choose.prompt")),
        });
        let window = window.window_handle();
        self.choosing = Some(cx.spawn(async move |editor, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let path = path.display().to_string();
            let _ = window.update(cx, |_, window, cx| {
                let _ = editor.update(cx, |editor, cx| editor.chosen(path, window, cx));
            });
        }));
    }

    /// The file chosen: in the command's field while it is edited, written otherwise.
    fn chosen(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Editing::Command(input) = &self.editing {
            input.update(cx, |input, cx| input.set_value(path, window, cx));
            return;
        }
        let id = self.agent.clone();
        self.settings.update(cx, |settings, cx| {
            settings.change_agents(|file| file.set_command(&id, Some(&path)), window, cx)
        });
    }
}

/// Where a variable comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    BuiltIn,
    Changed,
    Yours,
}

/// Where variable `name` (`value` now) comes from: the built-in agent's (`built_in`), as it
/// comes or changed, or the user's.
fn origin(built_in: Option<&AgentConfig>, name: &str, value: &EnvValue) -> Origin {
    match built_in.and_then(|built_in| built_in.env.get(name)) {
        Some(given) if given == value => Origin::BuiltIn,
        Some(_) => Origin::Changed,
        None => Origin::Yours,
    }
}

/// What a secret's controls say.
fn secret_labels() -> SecretLabels {
    SecretLabels::new(
        text("settings.agent.start.secret.show"),
        text("settings.agent.start.secret.hide"),
        text("settings.agent.start.secret.hidden"),
    )
}

/// Whether `name` looks like it holds a secret: a hint to tick Secret, which is never ticked for
/// the user.
fn looks_secret(name: &str) -> bool {
    ["_KEY", "_TOKEN", "_SECRET"].iter().any(|end| name.ends_with(end))
}

/// An icon in `tone` and a short line after it.
fn status_line(icon: IconName, tone: Tone, line: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .child(Icon::new(icon).size(IconSize::Sm).tone(tone))
        .child(line)
}

/// A quiet icon button at a row's end.
fn tool(id: &str, icon: IconName, label: SharedString) -> Button {
    Button::icon(SharedString::from(id.to_owned()), icon, label)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
}

/// A row's Reset to the built-in, in sight while it differs.
fn reset_button(id: &str) -> Button {
    Button::new(SharedString::from(id.to_owned()), text("settings.agent.start.reset"))
        .leading_icon(IconName::Undo2)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
}

impl SettingsPageView {
    /// "How it starts" of `agent`: its program (command and arguments), then its variables and
    /// adding one.
    pub(super) fn start_section(&self, settings: &Settings, agent: &AgentConfig, cx: &App) -> AnyElement {
        let Some(editor) = &self.start else {
            return div().into_any_element();
        };
        let built_in = AgentsConfig::builtin_agent(&agent.id).filter(|_| agent.built_in);
        let program = ItemGroup::new("agent-start-program", text("settings.agent.start.program"))
            .item(command_row(editor, settings, agent, built_in, cx))
            .item(arguments_row(editor, agent, built_in, cx));
        let variables = if agent.env.is_empty() {
            Label::secondary(text("settings.agent.start.variables.none"))
                .id("agent-start-variables-none")
                .into_any_element()
        } else {
            let rows = agent.env.iter().fold(
                ItemGroup::new("agent-start-variables", text("settings.agent.start.variables")),
                |group, (name, value)| group.item(variable_row(editor, settings, agent, built_in, (name, value), cx)),
            );
            surface(
                "agent-start-variables",
                text("settings.agent.start.variables"),
                rows,
                cx,
            )
        };
        let outdated = match settings.outdated(&agent.id, cx) {
            0 => None,
            1 => Some(text("settings.agent.start.outdated.one")),
            count => Some(
                rust_i18n::t!("settings.agent.start.outdated.other", count = count)
                    .into_owned()
                    .into(),
            ),
        };
        let add = {
            let (settings, id) = (self.settings.clone(), agent.id.clone());
            Button::new("agent-start-add-variable", text("settings.agent.start.variable.add"))
                .leading_icon(IconName::Plus)
                .on_click(move |_, window, cx| open_variable(&settings, &id, None, window, cx))
        };
        form_section(
            "agent-start-section",
            text("settings.agent.start"),
            column()
                .gap(Space::Md)
                .child(Label::secondary(text("settings.agent.start.applies")).id("agent-start-applies"))
                .children(outdated.map(|line| {
                    Label::new(line)
                        .id("agent-start-outdated")
                        .typography(Typography::Sm)
                        .text_color(cx.colors().warning)
                }))
                .child(
                    column()
                        .gap(Space::Xs)
                        .child(Label::secondary(text("settings.agent.start.program")).id("agent-start-program-title"))
                        .child(surface(
                            "agent-start-program",
                            text("settings.agent.start.program"),
                            program,
                            cx,
                        )),
                )
                .child(
                    column()
                        .gap(Space::Xs)
                        .child(
                            Label::secondary(text("settings.agent.start.variables")).id("agent-start-variables-title"),
                        )
                        .child(variables),
                )
                .child(div().flex().child(add)),
        )
    }
}

/// Cancel and Save under a row edited in place.
fn edit_actions(editor: &Entity<StartEditor>, id: &str) -> Div {
    let (cancel, save) = (editor.clone(), editor.clone());
    column().gap(Space::Sm).child(
        div()
            .flex()
            .gap(Space::Sm)
            .child(
                Button::new(
                    SharedString::from(format!("{id}-cancel")),
                    text("settings.agent.start.cancel"),
                )
                .size(ControlSize::Sm)
                .on_click(move |_, _, cx| cancel.update(cx, |editor, cx| editor.cancel(cx))),
            )
            .child(
                Button::new(
                    SharedString::from(format!("{id}-save")),
                    text("settings.agent.start.save"),
                )
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| save.update(cx, |editor, cx| editor.save(window, cx))),
            ),
    )
}

/// The command's row: the command, where the login shell's `PATH` found it, or that it did not
/// (how to install it, Choose a file…, Check again); edited in place.
fn command_row(
    editor: &Entity<StartEditor>,
    settings: &Settings,
    agent: &AgentConfig,
    built_in: Option<&AgentConfig>,
    cx: &App,
) -> Item {
    let state = editor.read(cx);
    let row = Item::new("agent-start-command")
        .size(ItemSize::Sm)
        .title(text("settings.agent.start.command"));
    if let Editing::Command(input) = &state.editing {
        let choose = editor.clone();
        // A field: its error is an alert, said with the input (as the dialogs' are).
        let control = div()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(
                Input::new("agent-start-command-input", input, text("settings.agent.start.command"))
                    .typography(Typography::Mono)
                    .invalid(state.error.is_some())
                    .w(Width::Margin),
            )
            .child(
                Button::new("agent-start-command-choose", text("settings.agent.start.choose"))
                    .size(ControlSize::Sm)
                    .on_click(move |_, window, cx| {
                        choose.update(cx, |editor, cx| editor.choose_file(window, cx));
                    }),
            );
        let field = column()
            .gap(Space::Sm)
            .child(
                Field::new("agent-start-command-field", text("settings.agent.start.command"))
                    .description(text("settings.agent.start.command.about"))
                    .error(state.error.clone())
                    .control(control),
            )
            .child(edit_actions(editor, "agent-start-command"));
        return row.description_element(div().pt(Space::Sm).child(field));
    }
    let editing_other = matches!(state.editing, Editing::Arguments(_));
    let row = row.value(agent.command.clone());
    let changed = built_in.is_some_and(|built_in| built_in.command != agent.command);
    let row = if changed && !editing_other {
        let (settings_entity, id) = (editor.read(cx).settings.clone(), agent.id.clone());
        row.action(
            reset_button("agent-start-command-reset").on_click(move |_, window, cx| {
                settings_entity.update(cx, |settings, cx| {
                    settings.change_agents(|file| file.set_command(&id, None), window, cx);
                });
            }),
        )
    } else {
        row
    };
    let row = if editing_other {
        row
    } else {
        let edit = editor.clone();
        row.action(
            tool(
                "agent-start-command-edit",
                IconName::Pencil,
                text("settings.agent.start.command.edit"),
            )
            .on_click(move |_, window, cx| edit.update(cx, |editor, cx| editor.edit_command(window, cx))),
        )
    };
    let Some(found) = settings.found_at(&agent.id) else {
        return not_found(row, editor, agent, cx);
    };
    row.description_element(status_line(
        IconName::CircleCheck,
        Tone::Success,
        Label::secondary(
            rust_i18n::t!("settings.agent.start.found_at", path = found.display().to_string()).into_owned(),
        )
        .id("agent-start-command-found"),
    ))
}

/// The command's row when the login shell's `PATH` does not have it: how to install it, Choose a
/// file…, Check again.
fn not_found(row: Item, editor: &Entity<StartEditor>, agent: &AgentConfig, cx: &App) -> Item {
    let danger = cx.colors().danger;
    let install = agent.install.clone().map(|install| {
        let copied = install.clone();
        div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(Label::secondary(text("settings.agent.start.install")).id("agent-start-install-words"))
            .child(
                Label::new(install)
                    .id("agent-start-install")
                    .typography(Typography::Mono)
                    .text_color(cx.colors().muted_foreground),
            )
            .child(
                tool(
                    "agent-start-install-copy",
                    IconName::Copy,
                    text("settings.agent.start.install.copy"),
                )
                .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()))),
            )
    });
    let (choose, check, id) = (editor.clone(), editor.read(cx).settings.clone(), agent.id.clone());
    row.description_element(
        column()
            .gap(Space::Xxs)
            .child(status_line(
                IconName::CircleAlert,
                Tone::Danger,
                Label::new(text("settings.agent.start.not_found"))
                    .id("agent-start-command-missing")
                    .typography(Typography::Sm)
                    .text_color(danger),
            ))
            .children(install),
    )
    .action(
        Button::new("agent-start-command-choose", text("settings.agent.start.choose"))
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| {
                choose.update(cx, |editor, cx| editor.choose_file(window, cx));
            }),
    )
    .action(
        Button::new("agent-start-command-check", text("settings.agent.check"))
            .size(ControlSize::Sm)
            .on_click(move |_, _, cx| {
                check.update(cx, |settings, cx| settings.look_again(&id, cx));
            }),
    )
}

/// The arguments' row: the line they make, or None; edited in place in an [`ArgumentList`].
fn arguments_row(editor: &Entity<StartEditor>, agent: &AgentConfig, built_in: Option<&AgentConfig>, cx: &App) -> Item {
    let state = editor.read(cx);
    let row = Item::new("agent-start-arguments")
        .size(ItemSize::Sm)
        .title(text("settings.agent.start.arguments"));
    if let Editing::Arguments(rows) = &state.editing {
        let line: Vec<String> = std::iter::once(agent.command.clone())
            .chain(
                rows.iter()
                    .map(|(input, _)| input.read(cx).value().trim().to_owned())
                    .filter(|arg| !arg.is_empty()),
            )
            .collect();
        let arguments = rows.iter().map(|(input, came)| {
            let note = if *came {
                text("settings.agent.start.origin.built_in")
            } else {
                text("settings.agent.start.origin.yours")
            };
            ArgumentRow::new(input).note(note).removable(!came)
        });
        let (add, moves, remove) = (editor.clone(), editor.clone(), editor.clone());
        let list = ArgumentList::new("agent-start-argument-list", text("settings.agent.start.arguments"))
            .arguments(arguments)
            .preview(line.join(" "))
            .on_add(text("settings.agent.start.arguments.add"), move |_, window, cx| {
                add.update(cx, |editor, cx| editor.add_argument(window, cx));
            })
            .on_move(
                text("settings.agent.start.arguments.up"),
                text("settings.agent.start.arguments.down"),
                move |from, to, _, cx| moves.update(cx, |editor, cx| editor.move_argument(from, to, cx)),
            )
            .on_remove(text("settings.agent.start.arguments.remove"), move |index, _, cx| {
                remove.update(cx, |editor, cx| editor.remove_argument(index, cx));
            });
        let field = column()
            .gap(Space::Sm)
            .child(list)
            .child(edit_actions(editor, "agent-start-arguments"));
        return row.description_element(div().pt(Space::Sm).child(field));
    }
    let row = row.description(text("settings.agent.start.arguments.about"));
    let row = if agent.args.is_empty() {
        row.value_element(
            Label::secondary(text("settings.agent.start.arguments.none")).id("agent-start-arguments-none"),
        )
    } else {
        row.value(agent.args.join(" "))
    };
    if matches!(state.editing, Editing::Command(_)) {
        return row;
    }
    let changed = built_in.is_some_and(|built_in| built_in.args != agent.args);
    let row = if changed {
        let (settings, id) = (state.settings.clone(), agent.id.clone());
        row.action(
            reset_button("agent-start-arguments-reset").on_click(move |_, window, cx| {
                settings.update(cx, |settings, cx| {
                    settings.change_agents(|file| file.set_args(&id, None), window, cx);
                });
            }),
        )
    } else {
        row
    };
    let edit = editor.clone();
    row.action(
        tool(
            "agent-start-arguments-edit",
            IconName::Pencil,
            text("settings.agent.start.arguments.edit"),
        )
        .on_click(move |_, window, cx| edit.update(cx, |editor, cx| editor.edit_arguments(window, cx))),
    )
}

/// The menu of a variable from `origin`: Edit…, then Reset to the built-in for a changed one,
/// Remove for the user's own; a built-in one is never removed.
fn variable_menu(
    settings: &Entity<Settings>,
    id: &str,
    name: &str,
    origin: Origin,
) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
    let (settings, id, name) = (settings.clone(), id.to_owned(), name.to_owned());
    move |_, _| {
        let edit = {
            let (settings, id, name) = (settings.clone(), id.clone(), name.clone());
            MenuItem::new(text("settings.agent.start.variable.edit"))
                .on_click(move |_, window, cx| open_variable(&settings, &id, Some(&name), window, cx))
        };
        let menu = Menu::new().item(edit);
        let (settings, id, name) = (settings.clone(), id.clone(), name.clone());
        match origin {
            Origin::BuiltIn => menu,
            Origin::Changed => menu.item(MenuItem::new(text("settings.agent.start.reset_built_in")).on_click(
                move |_, window, cx| {
                    settings.update(cx, |settings, cx| settings.remove_variable(&id, &name, window, cx));
                },
            )),
            Origin::Yours => menu.separator().item(
                MenuItem::new(text("settings.agent.start.variable.remove"))
                    .destructive()
                    .on_click(move |_, window, cx| {
                        settings.update(cx, |settings, cx| settings.remove_variable(&id, &name, window, cx));
                    }),
            ),
        }
    }
}

/// A variable's row: its name, note and origin, its value at its end (a secret hidden, read from
/// the keychain only once the user asks), Reset while it differs from the built-in, its menu.
fn variable_row(
    editor: &Entity<StartEditor>,
    settings: &Settings,
    agent: &AgentConfig,
    built_in: Option<&AgentConfig>,
    (name, value): (&str, &EnvValue),
    cx: &App,
) -> KeyValueItem {
    let origin = origin(built_in, name, value);
    let secret = matches!(value, EnvValue::Keychain(_));
    let origin_text = match (origin, secret) {
        (Origin::BuiltIn, _) => text("settings.agent.start.origin.built_in"),
        (Origin::Changed, _) => text("settings.agent.start.origin.changed"),
        (Origin::Yours, true) => text("settings.agent.start.origin.yours_secret"),
        (Origin::Yours, false) => text("settings.agent.start.origin.yours"),
    };
    let entity = editor.read(cx).settings.clone();
    let reset = {
        let (settings, id, name) = (entity.clone(), agent.id.clone(), name.to_owned());
        move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            settings.update(cx, |settings, cx| settings.remove_variable(&id, &name, window, cx));
        }
    };
    let row = KeyValueItem::new(eid("agent-variable", name), name.to_owned())
        .origin(origin_text)
        .modified(origin == Origin::Changed)
        .on_reset(text("settings.agent.start.reset"), reset)
        .menu(
            text("settings.agent.start.variable.more"),
            variable_menu(&entity, &agent.id, name, origin),
        );
    let row = match agent.notes.get(name) {
        Some(note) => row.note(note.clone()),
        None => row,
    };
    match value {
        EnvValue::Plain(value) => row.value(value.clone()),
        EnvValue::Keychain(_) => {
            let (toggle, id, key) = (entity.clone(), agent.id.clone(), name.to_owned());
            row.secret(
                SecretValue::new(eid("agent-variable-secret", name), secret_labels())
                    .label(name.to_owned())
                    .value(settings.shown_secret(&agent.id, name))
                    .on_toggle(move |show, _, cx| {
                        toggle.update(cx, |settings, cx| settings.toggle_secret(&id, &key, *show, cx));
                    }),
            )
        }
    }
}

// Writing variables.

impl Settings {
    /// The value of agent `id`'s secret `name`, while the user asked to see it.
    fn shown_secret(&self, id: &str, name: &str) -> Option<SharedString> {
        self.shown_secrets.get(&secret_account(id, name)).cloned()
    }

    /// Shows the value of agent `id`'s secret `name` (read from the keychain now, its own account
    /// only), or hides it (dropped).
    fn toggle_secret(&mut self, id: &str, name: &str, show: bool, cx: &mut Context<Self>) {
        let account = secret_account(id, name);
        self.agent_secrets.remove(&account);
        if !show {
            self.shown_secrets.remove(&account);
            cx.notify();
            return;
        }
        let vault = std::sync::Arc::clone(&self.setup.vault);
        let key = account.clone();
        let task = cx.spawn(async move |settings, cx| {
            let read = off_the_ui(&vault, move |vault| vault.read(key)).await;
            let _ = settings.update(cx, |settings, cx| {
                // Not there, or unreadable: it stays hidden.
                if let Ok(Some(value)) = read {
                    settings.shown_secrets.insert(account, value.into());
                }
                cx.notify();
            });
        });
        self.agent_secrets.insert(secret_account(id, name), task);
    }

    /// Takes agent `id`'s variable `name` off `agents.toml`: a built-in one comes back as it is,
    /// one of the user's is gone, and its value with it from the keychain when it kept one.
    pub(super) fn remove_variable(&mut self, id: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let kept = matches!(
            self.agent(id).and_then(|agent| agent.env.get(name)),
            Some(EnvValue::Keychain(_))
        );
        let (key, variable) = (id.to_owned(), name.to_owned());
        let removed = self.change_agents(|file| file.remove_variable(&key, &variable), window, cx);
        if removed && kept {
            self.forget_secret(id, name, window, cx);
        }
    }

    /// Removes agent `id`'s secret `name` from the keychain (its own account, never one the file
    /// names), once `agents.toml` no longer refers to it; a failure is said.
    fn forget_secret(&mut self, id: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let account = secret_account(id, name);
        self.shown_secrets.remove(&account);
        let vault = std::sync::Arc::clone(&self.setup.vault);
        let window = window.window_handle();
        let gone = account.clone();
        let task = cx.spawn(async move |_, cx| {
            if let Err(error) = off_the_ui(&vault, move |vault| vault.delete(gone)).await {
                let _ = window.update(cx, |_, window, cx| {
                    let said = rust_i18n::t!("settings.agent.variable.error.forget", error = error).into_owned();
                    push_notification(window, cx, Notification::new(AlertVariant::Destructive, said));
                });
            }
        });
        self.agent_secrets.insert(account, task);
    }

    /// Keeps `value` as agent `id`'s secret `name`: the keychain written first (what it held kept
    /// aside), then its reference to `agents.toml`; when the file cannot be saved, the keychain
    /// gets back what it held. The running engine is told, so that the sessions started before
    /// count as on old settings. Whether it was written.
    fn keep_secret(
        &mut self,
        (id, name, value): (String, String, String),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), SharedString>> {
        let vault = std::sync::Arc::clone(&self.setup.vault);
        let account = secret_account(&id, &name);
        let window = window.window_handle();
        cx.spawn(async move |settings, cx| {
            let (aside, written) = (account.clone(), account.clone());
            let held = off_the_ui(&vault, move |vault| vault.read(aside))
                .await
                .map_err(SharedString::from)?;
            off_the_ui(&vault, move |vault| vault.set(written, value))
                .await
                .map_err(SharedString::from)?;
            let reference = EnvValue::Keychain(account.clone());
            // Saved, the running engine is told (its sessions started before use the old value).
            let told = window
                .update(cx, |_, window, cx| {
                    settings
                        .update(cx, |settings, cx| {
                            let saved =
                                settings.change_agents(|file| file.set_variable(&id, &name, &reference), window, cx);
                            if !saved {
                                return None;
                            }
                            settings.shown_secrets.remove(&account);
                            Some(
                                settings
                                    .engine
                                    .as_ref()
                                    .map(|(engine, _)| engine.secret_written(id.clone())),
                            )
                        })
                        .ok()
                        .flatten()
                })
                .ok()
                .flatten();
            if let Some(told) = told {
                if let Some(told) = told {
                    // Only the count of sessions on old settings depends on it.
                    let _: Result<(), _> = told.await;
                }
                return Ok(());
            }
            // Not saved: the keychain as it was.
            let restored = account.clone();
            let _ = match held {
                Some(old) => off_the_ui(&vault, move |vault| vault.set(restored, old)).await,
                None => off_the_ui(&vault, move |vault| vault.delete(restored)).await,
            };
            Err(text("settings.agent.variable.error.not_saved"))
        })
    }
}

/// The dialog adding a variable, or editing one.
struct VariableForm {
    settings: WeakEntity<Settings>,
    agent: String,
    /// The variable edited; `None`: adding one.
    editing: Option<String>,
    /// The variable edited keeps its value in the keychain.
    was_secret: bool,
    name: Entity<InputState>,
    value: Entity<InputState>,
    /// Secret ticked.
    secret: bool,
    name_error: Option<SharedString>,
    /// What went wrong writing.
    error: Option<SharedString>,
    /// Writing (the keychain first).
    writing: Option<Task<()>>,
    _name_changes: Subscription,
}

impl VariableForm {
    /// Ticks or unticks Secret: the value's field is masked while ticked.
    fn set_secret(&mut self, secret: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.secret = secret;
        let placeholder = placeholder(self.editing.is_some() && self.was_secret, secret);
        self.value.update(cx, |value, cx| {
            value.set_masked(secret, window, cx);
            value.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    /// Checks the fields and writes the variable: a secret's value to the keychain, then its
    /// reference to `agents.toml`; a plain one to `agents.toml`, and a value the keychain kept
    /// for it removed. True once written (the dialog closes).
    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(settings) = self.settings.upgrade() else {
            return true;
        };
        let name = self.name.read(cx).value().trim().to_owned();
        let value = self.value.read(cx).value().to_string();
        let agent = settings.read(cx).agent(&self.agent).cloned();
        let Some(agent) = agent else { return true };
        self.error = None;
        self.name_error = if !valid_variable_name(&name) {
            Some(text("settings.agent.variable.error.name"))
        } else if self.editing.is_none() && agent.env.contains_key(&name) {
            Some(
                rust_i18n::t!("settings.agent.variable.error.taken", agent = agent.name)
                    .into_owned()
                    .into(),
            )
        } else {
            None
        };
        cx.notify();
        if self.name_error.is_some() {
            return false;
        }
        let built_in = AgentsConfig::builtin_agent(&agent.id).filter(|_| agent.built_in);
        let id = agent.id.clone();
        if self.secret {
            // A kept secret, left empty: its value stays as it is.
            if self.was_secret && value.is_empty() {
                return true;
            }
            let writing = settings.update(cx, |settings, cx| settings.keep_secret((id, name, value), window, cx));
            let window_handle = window.window_handle();
            self.writing = Some(cx.spawn(async move |form, cx| {
                let written = writing.await;
                let _ = window_handle.update(cx, |_, window, cx| match written {
                    Ok(()) => close_dialog(window, cx),
                    Err(error) => {
                        let _ = form.update(cx, |form, cx| {
                            form.error = Some(error);
                            cx.notify();
                        });
                    }
                });
            }));
            return false;
        }
        let plain = EnvValue::Plain(value);
        let back_to_built_in = built_in.and_then(|built_in| built_in.env.get(&name).cloned()) == Some(plain.clone());
        let kept = matches!(agent.env.get(&name), Some(EnvValue::Keychain(_)));
        settings.update(cx, |settings, cx| {
            let saved = settings.change_agents(
                |file| {
                    if back_to_built_in {
                        file.remove_variable(&id, &name)
                    } else {
                        file.set_variable(&id, &name, &plain)
                    }
                },
                window,
                cx,
            );
            if saved && kept {
                settings.forget_secret(&id, &name, window, cx);
            }
            saved
        })
    }
}

/// What the value's field says while empty.
fn placeholder(kept_secret: bool, secret: bool) -> SharedString {
    match (kept_secret, secret) {
        (true, true) => text("settings.agent.variable.secret.kept"),
        (true, false) => text("settings.agent.variable.secret.again"),
        (false, _) => text("settings.agent.variable.value"),
    }
}

/// Opens the dialog adding a variable to agent `id`, or editing its variable `editing`: its name
/// (fixed when editing), its value (a kept secret's opens empty, never read back), Secret.
pub(super) fn open_variable(
    settings: &Entity<Settings>,
    id: &str,
    editing: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(agent) = settings.read(cx).agent(id).cloned() else {
        return;
    };
    let current = editing.and_then(|name| agent.env.get(name).cloned());
    let was_secret = matches!(current, Some(EnvValue::Keychain(_)));
    let shown_value = match &current {
        Some(EnvValue::Plain(value)) => value.clone(),
        _ => String::new(),
    };
    let name = cx.new(|cx| InputState::new(window, cx).default_value(editing.unwrap_or_default().to_owned()));
    let value = cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(shown_value)
            .masked(was_secret)
            .placeholder(placeholder(was_secret, was_secret))
    });
    let form = cx.new(|cx| VariableForm {
        settings: settings.downgrade(),
        agent: id.to_owned(),
        editing: editing.map(str::to_owned),
        was_secret,
        name: name.clone(),
        value: value.clone(),
        secret: was_secret,
        name_error: None,
        error: None,
        writing: None,
        _name_changes: cx.subscribe(&name, |form: &mut VariableForm, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                form.name_error = None;
                cx.notify();
            }
        }),
    });
    let (title, description, ok) = if editing.is_some() {
        (
            text("settings.agent.variable.edit.title"),
            rust_i18n::t!("settings.agent.variable.edit.description", agent = agent.name).into_owned(),
            text("settings.agent.variable.edit.ok"),
        )
    } else {
        (
            text("settings.agent.variable.add.title"),
            rust_i18n::t!("settings.agent.variable.add.description", agent = agent.name).into_owned(),
            text("settings.agent.variable.add.ok"),
        )
    };
    open_dialog(window, cx, move |_, _| {
        let (body, write) = (form.clone(), form.clone());
        Dialog::new(title.clone())
            .description(description.clone())
            .body(move |_, cx| render_variable(&body, cx))
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .checked_action(ok.clone(), true, move |_, window, cx| {
                let written = write.update(cx, |form, cx| form.write(window, cx));
                window.refresh();
                written
            })
    });
    let focus = if editing.is_some() { &value } else { &name };
    let focus = focus.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
}

/// The dialog's fields.
fn render_variable(form: &Entity<VariableForm>, cx: &App) -> AnyElement {
    let state = form.read(cx);
    let name = state.name.read(cx).value().trim().to_owned();
    let name_field = Field::new("agent-variable-name-field", text("settings.agent.variable.name"))
        .error(state.name_error.clone())
        .control(
            Input::new("agent-variable-name", &state.name, text("settings.agent.variable.name"))
                .typography(Typography::Mono)
                .readonly(state.editing.is_some())
                .invalid(state.name_error.is_some()),
        );
    let name_field = if looks_secret(&name) && state.name_error.is_none() && !state.secret {
        name_field.description(text("settings.agent.variable.looks_secret"))
    } else {
        name_field
    };
    let value_input = Input::new(
        "agent-variable-value",
        &state.value,
        text("settings.agent.variable.value"),
    )
    .typography(Typography::Mono);
    let value_input = if state.secret {
        value_input.secret(secret_labels())
    } else {
        value_input
    };
    let secret_about = if state.was_secret && !state.secret {
        Label::new(text("settings.agent.variable.secret.public"))
            .id("agent-variable-secret-about")
            .typography(Typography::Sm)
            .text_color(cx.colors().warning)
    } else {
        Label::secondary(text("settings.agent.variable.secret.about")).id("agent-variable-secret-about")
    };
    let toggle = form.clone();
    column()
        .gap(Space::Lg)
        .child(name_field)
        .child(
            Field::new("agent-variable-value-field", text("settings.agent.variable.value"))
                .error(state.error.clone())
                .control(value_input),
        )
        .child(
            column()
                .gap(Space::Xs)
                .child(
                    Checkbox::new("agent-variable-secret", text("settings.agent.variable.secret"))
                        .checked(state.secret)
                        .on_change(move |checked, window, cx| {
                            toggle.update(cx, |form, cx| form.set_secret(*checked, window, cx));
                        }),
                )
                .child(secret_about),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variable_comes_with_the_agent_is_changed_or_is_the_users() {
        let config = AgentsConfig::parse(
            "version = 2\n[[agent]]\nid = \"claude\"\nenv = { CLAUDE_CODE_ENABLE_TODO_TOOLS = \"0\", MINE = \"1\" }\n",
        )
        .unwrap();
        let claude = config.agent("claude").unwrap();
        let built_in = AgentsConfig::builtin_agent("claude");
        let of = |name: &str| origin(built_in, name, &claude.env[name]);
        assert_eq!(of("CLAUDE_CODE_ENABLE_TODO_TOOLS"), Origin::Changed);
        assert_eq!(of("MINE"), Origin::Yours);
        let default = AgentsConfig::default();
        let claude = default.agent("claude").unwrap();
        assert_eq!(
            origin(
                built_in,
                "CLAUDE_CODE_ENABLE_TODO_TOOLS",
                &claude.env["CLAUDE_CODE_ENABLE_TODO_TOOLS"]
            ),
            Origin::BuiltIn
        );
    }

    #[test]
    fn a_name_ending_like_a_key_looks_secret() {
        for name in ["OPENCODE_API_KEY", "GH_TOKEN", "CLIENT_SECRET"] {
            assert!(looks_secret(name), "{name}");
        }
        for name in ["CLAUDE_CODE_ENABLE_TODO_TOOLS", "KEYBOARD", "TOKENS_MAX"] {
            assert!(!looks_secret(name), "{name}");
        }
    }
}
