//! Stories of what a user fills in.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Window, div, rems, size};

use super::Story;
use crate::theme::ThemeMode;
use crate::tokens::{ControlSize, Space, Width};
use crate::{
    Button, ButtonVariant, Checkbox, Combobox, ComboboxState, Field, FieldRow, Form, FormSection, IconName, IndexPath,
    Input, InputState, LazySelectState, RadioCard, RadioCards, RadioGroup, SearchableVec, Select, SelectGroup,
    SelectState, Switch, Textarea, TextareaState, ThemePreview,
};

#[expect(clippy::too_many_lines, reason = "one entry per story, read top to bottom")]
pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Input",
            name: "inputs-focused",
            size: size(rems(28.), rems(12.)),
            render: inputs_focused,
        },
        Story {
            component: "Textarea",
            name: "textarea-focused",
            size: size(rems(32.), rems(9.)),
            render: textarea_focused,
        },
        Story {
            component: "FormSection",
            name: "form-sections",
            size: size(rems(36.), rems(19.)),
            render: form_sections,
        },
        Story {
            component: "FieldRow",
            name: "field-rows",
            size: size(rems(52.), rems(25.)),
            render: field_rows,
        },
        Story {
            component: "Checkbox",
            name: "checkboxes",
            size: size(rems(30.), rems(5.)),
            render: checkboxes,
        },
        Story {
            component: "Switch",
            name: "switches",
            size: size(rems(30.), rems(5.)),
            render: switches,
        },
        Story {
            component: "RadioGroup",
            name: "radio-groups",
            size: size(rems(30.), rems(8.5)),
            render: radio_groups,
        },
        Story {
            component: "RadioGroup",
            name: "radio-group-descriptions",
            size: size(rems(30.), rems(9.)),
            render: radio_group_descriptions,
        },
        Story {
            component: "RadioCards",
            name: "radio-cards-theme",
            size: size(rems(36.), rems(7.)),
            render: radio_cards_theme,
        },
        Story {
            component: "RadioCards",
            name: "radio-cards-descriptions",
            size: size(rems(36.), rems(6.)),
            render: radio_cards_descriptions,
        },
        Story {
            component: "ThemePreview",
            name: "theme-previews",
            size: size(rems(30.), rems(5.)),
            render: theme_previews,
        },
        Story {
            component: "Input",
            name: "inputs",
            size: size(rems(32.), rems(13.)),
            render: inputs,
        },
        Story {
            component: "Textarea",
            name: "textarea",
            size: size(rems(32.), rems(8.)),
            render: textarea,
        },
        Story {
            component: "Select",
            name: "selects",
            size: size(rems(32.), rems(9.)),
            render: selects,
        },
        Story {
            component: "Select",
            name: "select-grouped",
            size: size(rems(32.), rems(6.5)),
            render: select_grouped,
        },
        Story {
            component: "Select",
            name: "select-lazy-loading",
            size: size(rems(32.), rems(14.)),
            render: select_lazy_loading,
        },
        Story {
            component: "Select",
            name: "select-lazy-grouped-loading",
            size: size(rems(32.), rems(16.)),
            render: select_lazy_grouped_loading,
        },
        Story {
            component: "Select",
            name: "select-lazy-loaded",
            size: size(rems(32.), rems(22.)),
            render: select_lazy_loaded,
        },
        Story {
            component: "Select",
            name: "select-lazy-narrow",
            size: size(rems(32.), rems(12.)),
            render: select_lazy_narrow,
        },
        Story {
            component: "Select",
            name: "select-lazy-popup-width",
            size: size(rems(32.), rems(12.)),
            render: select_lazy_popup_width,
        },
        Story {
            component: "Combobox",
            name: "combobox",
            size: size(rems(32.), rems(4.)),
            render: combobox,
        },
        Story {
            component: "Field",
            name: "fields",
            size: size(rems(32.), rems(13.)),
            render: fields,
        },
        Story {
            component: "Form",
            name: "form",
            size: size(rems(32.), rems(18.5)),
            render: form,
        },
    ]
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(Space::Lg)
}

fn column() -> Div {
    div().flex().flex_col().gap(Space::Md)
}

fn checkboxes(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .child(
            row()
                .child(Checkbox::new("off", "Unread only"))
                .child(Checkbox::new("on", "Unread only").checked(true))
                .child(Checkbox::new("some", "All repositories").indeterminate()),
        )
        .child(
            row()
                .child(Checkbox::new("disabled", "Disabled"))
                .child(Checkbox::new("disabled-on", "Disabled").checked(true).disabled(true))
                .child(Checkbox::new("small", "Small").checked(true).size(ControlSize::Sm)),
        )
        .into_any_element()
}

fn switches(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .child(
            row()
                .child(Switch::new("off", "Notifications"))
                .child(Switch::new("on", "Notifications").checked(true)),
        )
        .child(
            row()
                .child(Switch::new("disabled", "Disabled").checked(true).disabled(true))
                .child(Switch::new("small", "Small").checked(true).size(ControlSize::Sm)),
        )
        .into_any_element()
}

fn radio_groups(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .child(
            RadioGroup::new("theme", "Theme")
                .option("System")
                .option("Light")
                .option("Dark")
                .selected(Some(0)),
        )
        .child(
            RadioGroup::new("density", "Density")
                .horizontal(true)
                .option("Compact")
                .option("Comfortable")
                .selected(Some(0)),
        )
        .into_any_element()
}

/// Options that need a line to say what they mean: where an agent works.
fn radio_group_descriptions(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .child(
            RadioGroup::new("where", "Where the agent works")
                .option_with_description(
                    "In a worktree at its head",
                    "A checkout of its own: the clone stays as it is.",
                )
                .option("In the clone itself")
                .option_with_description("In the folder", "Without git: nothing to push.")
                .selected(Some(0)),
        )
        .into_any_element()
}

fn inputs(window: &mut Window, cx: &mut App) -> AnyElement {
    let empty = window.use_keyed_state("empty-state", cx, |window, cx| {
        InputState::new(window, cx).placeholder("https://github.com")
    });
    let filled = window.use_keyed_state("filled-state", cx, |window, cx| {
        InputState::new(window, cx).default_value("acme/widget")
    });
    let search = window.use_keyed_state("search-state", cx, |window, cx| {
        InputState::new(window, cx).placeholder("Search items")
    });
    let disabled = window.use_keyed_state("disabled-state", cx, |window, cx| {
        InputState::new(window, cx).default_value("Read only")
    });
    column()
        .w(Width::ListPane)
        .child(Input::new("empty", &empty, "URL"))
        .child(Input::new("filled", &filled, "Repository"))
        .child(
            Input::new("search", &search, "Search")
                .leading_icon(IconName::Search)
                .trailing(
                    Button::icon("filter", IconName::Settings2, "Filters")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                ),
        )
        .child(Input::new("disabled", &disabled, "Disabled").disabled(true))
        .into_any_element()
}

fn textarea(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("comment-state", cx, |window, cx| {
        TextareaState::new(window, cx).placeholder("Leave a comment").rows(4)
    });
    div()
        .w(Width::ListPane)
        .child(Textarea::new("comment", &state, "Comment"))
        .into_any_element()
}

/// Gives `focus` the focus when nothing has it: one field of a story, as a click would.
pub(super) fn focus_first(focus: &gpui_kit::FocusHandle, window: &mut Window, cx: &mut App) {
    if window.focused(cx).is_none() {
        window.focus(focus, cx);
    }
}

/// The inbox's search field focused, at the top of its panel: the ring outside its border, with
/// room to show above it.
fn inputs_focused(window: &mut Window, cx: &mut App) -> AnyElement {
    let search = window.use_keyed_state("focused-search", cx, |window, cx| {
        InputState::new(window, cx)
            .placeholder("Search the inbox")
            .default_value("tokio")
    });
    let url = window.use_keyed_state("focused-url", cx, |window, cx| {
        InputState::new(window, cx).placeholder("https://github.com")
    });
    focus_first(&gpui_kit::Focusable::focus_handle(search.read(cx), cx), window, cx);
    crate::SidePanel::new("focused-panel", "Inbox")
        .header(crate::PanelHeader::new("focused-header", "Inbox").count(5))
        .child(
            div()
                .px(Space::Sm)
                .py(Space::Xs)
                .flex()
                .flex_col()
                .gap(Space::Sm)
                .child(
                    Input::new("focused-search-input", &search, "Search the inbox")
                        .leading_icon(IconName::Search)
                        .trailing(crate::Label::secondary("3").id("focused-search-count")),
                )
                .child(Input::new("focused-url-input", &url, "URL")),
        )
        .into_any_element()
}

/// A text area focused: the same ring as a one-line field.
fn textarea_focused(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("focused-comment", cx, |window, cx| {
        TextareaState::new(window, cx).placeholder("Leave a comment").rows(3)
    });
    focus_first(&gpui_kit::Focusable::focus_handle(state.read(cx), cx), window, cx);
    div()
        .w(Width::ListPane)
        .child(Textarea::new("focused-comment-field", &state, "Comment"))
        .into_any_element()
}

fn selects(window: &mut Window, cx: &mut App) -> AnyElement {
    let kinds = || SearchableVec::new(vec!["GitHub", "GitLab", "Jira"]);
    let empty = window.use_keyed_state("kind-empty", cx, |window, cx| {
        SelectState::new(kinds(), None, window, cx)
    });
    let chosen = window.use_keyed_state("kind-chosen", cx, |window, cx| {
        SelectState::new(kinds(), Some(IndexPath::default().row(1)), window, cx)
    });
    column()
        .w(Width::ListPane)
        .child(Select::new("kind", &empty, "Kind").placeholder("Choose a kind"))
        .child(Select::new("kind-chosen", &chosen, "Kind"))
        .child(Select::new("kind-disabled", &chosen, "Kind").disabled(true))
        .into_any_element()
}

/// Models grouped by their provider: nothing chosen, and a model of the second provider chosen.
fn select_grouped(window: &mut Window, cx: &mut App) -> AnyElement {
    let models = || {
        SearchableVec::new(vec![
            SelectGroup::new("Acme LiteLLM").items(["claude-haiku-5-5", "gpt-5.4-mini"]),
            SelectGroup::new("Ollama").items(["qwen3", "llama4"]),
        ])
    };
    let empty = window.use_keyed_state("models-empty", cx, |window, cx| {
        SelectState::new(models(), None, window, cx).searchable(true)
    });
    let chosen = window.use_keyed_state("models-chosen", cx, |window, cx| {
        SelectState::new(models(), Some(IndexPath::default().section(1)), window, cx).searchable(true)
    });
    column()
        .w(Width::ListPane)
        .child(Select::new("models", &empty, "Model").placeholder("Choose a model"))
        .child(Select::new("models-chosen", &chosen, "Model"))
        .into_any_element()
}

/// The fonts a code-font picker knows before it opens: the bundled one, and the one chosen.
const KNOWN_FONTS: [&str; 2] = ["Bundled (JetBrains Mono)", "Fira Code"];

/// Every monospace font the picker finds, once it looks.
const ALL_FONTS: [&str; 8] = [
    "Bundled (JetBrains Mono)",
    "Cascadia Code",
    "DejaVu Sans Mono",
    "Fira Code",
    "IBM Plex Mono",
    "Iosevka",
    "Noto Sans Mono",
    "Source Code Pro",
];

/// A searchable select of fonts, open, Fira Code chosen: its options found once it opened, and
/// given if `found`.
fn select_lazy(key: &'static str, found: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let fonts = font_picker(key, found, window, cx);
    column()
        .w(Width::ListPane)
        .child(Select::lazy(key, fonts.read(cx), "Code font"))
        .into_any_element()
}

/// A searchable font picker, opened, Fira Code chosen: made with the fonts found already if
/// `found`, else looking for them.
fn font_picker(
    key: &'static str,
    found: bool,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Entity<LazySelectState<SearchableVec<&'static str>>> {
    let fonts = window.use_keyed_state(key, cx, |window, cx| {
        let select = |options, window: &mut Window, cx: &mut gpui_kit::Context<_>| {
            SelectState::new(
                options,
                Some(IndexPath::default().row(if found { 3 } else { 1 })),
                window,
                cx,
            )
            .searchable(true)
        };
        if found {
            LazySelectState::loaded(
                SearchableVec::new(ALL_FONTS.to_vec()),
                "Looking for fonts…",
                window,
                cx,
                select,
            )
        } else {
            LazySelectState::new(
                SearchableVec::new(KNOWN_FONTS.to_vec()),
                "Looking for fonts…",
                window,
                cx,
                select,
            )
        }
    });
    open_once(key, &fonts.read(cx).select().clone(), window, cx);
    fonts
}

/// A small trigger, at the end of a settings row: its popup as narrow, the loading row cut.
fn select_lazy_narrow(window: &mut Window, cx: &mut App) -> AnyElement {
    let fonts = font_picker("lazy-narrow", false, window, cx);
    column()
        .w(Width::RowBrief)
        .child(Select::lazy("lazy-narrow", fonts.read(cx), "Code font").size(ControlSize::Sm))
        .into_any_element()
}

/// The same small trigger, its popup as wide as the side panel: room for the options and the
/// loading row, still under the trigger.
fn select_lazy_popup_width(window: &mut Window, cx: &mut App) -> AnyElement {
    let fonts = font_picker("lazy-popup-width", false, window, cx);
    column()
        .w(Width::RowBrief)
        .child(
            Select::lazy("lazy-popup-width", fonts.read(cx), "Code font")
                .size(ControlSize::Sm)
                .popup_width(Width::Sidebar),
        )
        .into_any_element()
}

/// Opens `select` by the keys, once, as the first frame is drawn.
fn open_once<D>(key: &'static str, select: &gpui_kit::Entity<SelectState<D>>, window: &mut Window, cx: &mut App)
where
    D: crate::SearchableListDelegate + 'static,
    <D::Item as crate::SearchableListItem>::Value: PartialEq + Clone,
{
    let opened = window.use_keyed_state((gpui_kit::ElementId::from(key), "opened"), cx, |_, _| false);
    if !*opened.read(cx) {
        opened.write(cx, true);
        let trigger = gpui_kit::Focusable::focus_handle(select.read(cx), cx);
        window.defer(cx, move |window, cx| {
            window.focus(&trigger, cx);
            window.dispatch_action(Box::new(gpui_kit::base::actions::SelectDown), cx);
        });
    }
}

/// Models grouped by their provider, their list just opened while the others are looked for:
/// the loading row ends the first group's heading, every heading drawn alike.
fn select_lazy_grouped_loading(window: &mut Window, cx: &mut App) -> AnyElement {
    let key = "lazy-grouped";
    let models = window.use_keyed_state(key, cx, |window, cx| {
        LazySelectState::new(
            SearchableVec::new(vec![
                SelectGroup::new("Acme LiteLLM").items(["claude-haiku-5-5", "gpt-5.4-mini"]),
                SelectGroup::new("Ollama").items(["qwen3"]),
            ]),
            "Looking for models…",
            window,
            cx,
            |options, window, cx| SelectState::new(options, Some(IndexPath::default().section(1)), window, cx),
        )
    });
    open_once(key, &models.read(cx).select().clone(), window, cx);
    column()
        .w(Width::ListPane)
        .child(Select::lazy(key, models.read(cx), "Model"))
        .into_any_element()
}

/// A code-font picker just opened: the fonts it knows under a loading row, while it looks for
/// the others.
fn select_lazy_loading(window: &mut Window, cx: &mut App) -> AnyElement {
    select_lazy("lazy-loading", false, window, cx)
}

/// The same picker once the fonts came (or made with them, found earlier: the same): every one
/// listed, Fira Code still chosen, the arrows on it.
fn select_lazy_loaded(window: &mut Window, cx: &mut App) -> AnyElement {
    select_lazy("lazy-loaded", true, window, cx)
}

fn combobox(window: &mut Window, cx: &mut App) -> AnyElement {
    let labels = window.use_keyed_state("labels", cx, |window, cx| {
        ComboboxState::new(
            SearchableVec::new(vec!["bug", "enhancement", "documentation", "good first issue"]),
            vec![IndexPath::default(), IndexPath::default().row(2)],
            window,
            cx,
        )
        .multiple(true)
    });
    div()
        .w(Width::ListPane)
        .child(Combobox::new("labels", &labels, "Labels").placeholder("Labels"))
        .into_any_element()
}

fn fields(window: &mut Window, cx: &mut App) -> AnyElement {
    let url = window.use_keyed_state("field-url", cx, |window, cx| {
        InputState::new(window, cx).default_value("https://gitlab.example.com")
    });
    let token = window.use_keyed_state("field-token", cx, InputState::new);
    column()
        .w(Width::ListPane)
        .gap(Space::Lg)
        .child(
            Field::new("url", "Server")
                .description("The address of your GitLab.")
                .control(Input::new("url-input", &url, "Server")),
        )
        .child(
            Field::new("token", "Token")
                .required("required")
                .error(Some("A token is needed to read your merge requests.".into()))
                .control(Input::new("token-input", &token, "Token")),
        )
        .into_any_element()
}

/// Parts of a page under their names: fields, then switches.
fn form_sections(window: &mut Window, cx: &mut App) -> AnyElement {
    let name = window.use_keyed_state("section-name", cx, |window, cx| {
        InputState::new(window, cx).default_value("Work")
    });
    column()
        .w(Width::Dialog)
        .gap(Space::Xl)
        .child(
            FormSection::new("section-account", "Account")
                .child(Field::new("section-name", "Name").control(Input::new("section-name-input", &name, "Name"))),
        )
        .child(
            FormSection::new("section-notify", "Notifications")
                .child(Switch::new("section-review", "When a review is requested").checked(true))
                .child(Switch::new("section-mention", "When I am mentioned"))
                // A row its title names: the switch ends it, its label only read out.
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(crate::Label::new("Start at login").id("section-login-title"))
                        .child(Switch::new("section-login", "Start at login").label_hidden(true)),
                ),
        )
        .into_any_element()
}

fn eid(a: &str, b: &str) -> gpui_kit::ElementId {
    gpui_kit::ElementId::Name(format!("{a}-{b}").into())
}

/// Fields side by side: in a dialog, equal shares then two to one; narrow, they wrap.
fn field_rows(window: &mut Window, cx: &mut App) -> AnyElement {
    let input = |key: &'static str, value: &'static str, window: &mut Window, cx: &mut App| {
        window.use_keyed_state(key, cx, move |window, cx| {
            InputState::new(window, cx).default_value(value)
        })
    };
    let (owner, number, host, port) = (
        input("row-owner", "acme", window, cx),
        input("row-number", "7", window, cx),
        input("row-host", "gitlab.example.com", window, cx),
        input("row-port", "443", window, cx),
    );
    let rows = |id: &'static str| {
        Form::new(id, "Feed")
            .row(
                FieldRow::new(eid(id, "board"))
                    .field(Field::new(eid(id, "owner"), "Project owner").control(Input::new(
                        eid(id, "owner-input"),
                        &owner,
                        "Project owner",
                    )))
                    .field(
                        Field::new(eid(id, "number"), "Number")
                            .description("From the board's address.")
                            .control(Input::new(eid(id, "number-input"), &number, "Number")),
                    ),
            )
            .row(
                FieldRow::new(eid(id, "server"))
                    .field_share(
                        Field::new(eid(id, "host"), "Host").control(Input::new(eid(id, "host-input"), &host, "Host")),
                        2.,
                    )
                    .field(
                        Field::new(eid(id, "port"), "Port")
                            .error(Some("A number from 1 to 65535".into()))
                            .control(Input::new(eid(id, "port-input"), &port, "Port")),
                    ),
            )
    };
    div()
        .flex()
        .items_start()
        .gap(Space::Xl)
        .child(div().w(Width::Dialog).child(rows("row-wide")))
        .child(div().w(Width::Sidebar).child(rows("row-narrow")))
        .into_any_element()
}

fn form(window: &mut Window, cx: &mut App) -> AnyElement {
    let name = window.use_keyed_state("form-name", cx, |window, cx| {
        InputState::new(window, cx).default_value("Work")
    });
    let kinds = window.use_keyed_state("form-kind", cx, |window, cx| {
        SelectState::new(
            SearchableVec::new(vec!["GitHub", "GitLab", "Jira"]),
            Some(IndexPath::default()),
            window,
            cx,
        )
    });
    div()
        .w(Width::ListPane)
        .child(
            Form::new("connection", "Connection")
                .field(Field::new("name", "Name").control(Input::new("name-input", &name, "Name")))
                .field(
                    Field::new("kind", "Kind")
                        .description("Where the items come from.")
                        .control(Select::new("kind-select", &kinds, "Kind")),
                )
                .field(
                    Field::new("notify", "Notifications")
                        .control(Switch::new("notify-switch", "Notify me").checked(true)),
                )
                .action(Button::new("cancel", "Cancel"))
                .action(Button::new("save", "Save").variant(ButtonVariant::Primary)),
        )
        .into_any_element()
}

/// The theme's cards, as Settings › Appearance draws them: the system's chosen.
fn radio_cards_theme(_: &mut Window, _: &mut App) -> AnyElement {
    RadioCards::new("theme", "Theme")
        .card(RadioCard::new("System").preview(ThemePreview::new(None)))
        .card(RadioCard::new("Light").preview(ThemePreview::new(Some(ThemeMode::Light))))
        .card(RadioCard::new("Dark").preview(ThemePreview::new(Some(ThemeMode::Dark))))
        .selected(Some(0))
        .max_w(Width::Dialog)
        .into_any_element()
}

/// Cards without a picture, a line under each name; none chosen yet.
fn radio_cards_descriptions(_: &mut Window, _: &mut App) -> AnyElement {
    RadioCards::new("links", "Where links open")
        .card(RadioCard::new("In Gargouille").description("The item, in a tab of its own."))
        .card(RadioCard::new("In the browser").description("Its page, on its forge."))
        .into_any_element()
}

/// The pictures alone: the system's, light, dark.
fn theme_previews(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(Space::Md)
        .child(div().flex_1().child(ThemePreview::new(None)))
        .child(div().flex_1().child(ThemePreview::new(Some(ThemeMode::Light))))
        .child(div().flex_1().child(ThemePreview::new(Some(ThemeMode::Dark))))
        .into_any_element()
}
