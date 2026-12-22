//! A question an agent asks, as a form: its fields from the agent model, checked by it.

use gargouille_model::Container;
use gargouille_model::agent::{
    AnswerError, ChoiceOption, Field as QuestionField, FieldKind, Question, QuestionAnswer, TextFormat, Value,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, Entity, EventEmitter, Hsla, Role, SharedString, StyleRefinement, TestSupportExt as _,
    Window, div,
};

use crate::tokens::{ControlSize, Radius, Space};
use crate::{Button, ButtonVariant, ChoiceCard, Field, Input, InputState, Label, Markdown, Switch};

/// The keys that pick a choice of a question of one field, in order.
const KEYS: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];

/// The value of one field while the user answers.
enum Entry {
    /// Text, or a number as typed.
    Typed(Entity<InputState>),
    /// Yes or no.
    Boolean(bool),
    /// The values chosen.
    Choice(Vec<String>),
    /// A field this version cannot show: the question can only be declined.
    Unknown,
}

/// What a [`QuestionFormState`] asks of its owner.
#[derive(Debug, Clone, PartialEq)]
pub enum QuestionEvent {
    /// Send this answer: accepted (checked), declined or dismissed.
    Answer(QuestionAnswer),
}

/// A question being answered: a value per field, and what was wrong with the last submit.
pub struct QuestionFormState {
    question: Question,
    entries: Vec<Entry>,
    errors: Vec<AnswerError>,
}

impl EventEmitter<QuestionEvent> for QuestionFormState {}

impl QuestionFormState {
    /// A form for `question`, its fields filled with their defaults.
    pub fn new(question: Question, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let entries = question
            .fields
            .iter()
            .map(|field| match &field.kind {
                FieldKind::Text { format, default, .. } => Entry::Typed(cx.new(|cx| {
                    let state = InputState::new(window, cx).default_value(default.clone().unwrap_or_default());
                    match format.map(example) {
                        Some(example) => state.placeholder(example),
                        None => state,
                    }
                })),
                FieldKind::Number { default, .. } => Entry::Typed(cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(default.map_or_else(String::new, |value| value.to_string()))
                })),
                FieldKind::Boolean { default } => Entry::Boolean(default.unwrap_or(false)),
                FieldKind::Choice { default, .. } => Entry::Choice(default.clone()),
                FieldKind::Other { .. } => Entry::Unknown,
            })
            .collect();
        Self {
            question,
            entries,
            errors: Vec::new(),
        }
    }

    /// The question.
    #[must_use]
    pub fn question(&self) -> &Question {
        &self.question
    }

    /// Whether it can be submitted: every field is one this version shows.
    #[must_use]
    pub fn answerable(&self) -> bool {
        // An optional field this version cannot show is left out, as the question's check allows.
        !self
            .question
            .fields
            .iter()
            .zip(&self.entries)
            .any(|(field, entry)| field.required && matches!(entry, Entry::Unknown))
    }

    /// Checks the answer against the question; sends it if it fits, shows what is wrong if not.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        let answer = QuestionAnswer::Accept(self.values(cx));
        match self.question.check(&answer) {
            Ok(()) => {
                self.errors.clear();
                cx.emit(QuestionEvent::Answer(answer));
            }
            Err(errors) => self.errors = errors,
        }
        cx.notify();
    }

    /// Declines to answer.
    pub fn decline(&mut self, cx: &mut Context<Self>) {
        cx.emit(QuestionEvent::Answer(QuestionAnswer::Decline));
    }

    /// Dismisses the question without choosing.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        cx.emit(QuestionEvent::Answer(QuestionAnswer::Cancel));
    }

    /// The values given, by key: an empty text or number is no value. A number that is not one
    /// goes as text, for the question's check to say what is wrong.
    fn values(&self, cx: &App) -> Vec<(String, Value)> {
        self.question
            .fields
            .iter()
            .zip(&self.entries)
            .filter_map(|(field, entry)| {
                let value = match (entry, &field.kind) {
                    (Entry::Typed(input), kind) => {
                        let text = input.read(cx).value().trim().to_owned();
                        if text.is_empty() {
                            return None;
                        }
                        typed(&text, kind)
                    }
                    (Entry::Boolean(value), _) => Value::Boolean(*value),
                    // Nothing chosen is no value, as an empty text: an optional choice may stay so.
                    (Entry::Choice(chosen), FieldKind::Choice { multiple: true, .. }) if chosen.is_empty() => {
                        return None;
                    }
                    (Entry::Choice(chosen), FieldKind::Choice { multiple: true, .. }) => Value::Choices(chosen.clone()),
                    (Entry::Choice(chosen), _) => Value::Text(chosen.first()?.clone()),
                    (Entry::Unknown, _) => return None,
                };
                Some((field.key.clone(), value))
            })
            .collect()
    }

    fn set_boolean(&mut self, index: usize, value: bool, cx: &mut Context<Self>) {
        if let Some(Entry::Boolean(current)) = self.entries.get_mut(index) {
            *current = value;
            cx.notify();
        }
    }

    /// Picks the choice of `key` (`a` for the first) when the question is one choice field: the
    /// keys its cards show. `false` when the key picks nothing.
    pub fn choose_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(position) = KEYS.iter().position(|candidate| *candidate == key) else {
            return false;
        };
        let value = match self.question.fields.as_slice() {
            [field] => match &field.kind {
                FieldKind::Choice { options, .. } => options.get(position).map(|option| option.value.clone()),
                _ => None,
            },
            _ => None,
        };
        let Some(value) = value else { return false };
        self.choose(0, &value, cx);
        true
    }

    fn choose(&mut self, index: usize, value: &str, cx: &mut Context<Self>) {
        let multiple = matches!(
            self.question.fields.get(index).map(|field| &field.kind),
            Some(FieldKind::Choice { multiple: true, .. })
        );
        if let Some(Entry::Choice(chosen)) = self.entries.get_mut(index) {
            if !multiple {
                *chosen = vec![value.to_owned()];
            } else if let Some(at) = chosen.iter().position(|chosen| chosen == value) {
                chosen.remove(at);
            } else {
                chosen.push(value.to_owned());
            }
            cx.notify();
        }
    }
}

impl std::fmt::Debug for QuestionFormState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuestionFormState")
            .field("question", &self.question.id)
            .field("errors", &self.errors)
            .finish_non_exhaustive()
    }
}

/// `text` as the value a field of `kind` takes: a number as a number when it is one.
fn typed(text: &str, kind: &FieldKind) -> Value {
    match kind {
        FieldKind::Number { integer: true, .. } => text
            .parse()
            .map_or_else(|_| Value::Text(text.to_owned()), Value::Integer),
        FieldKind::Number { .. } => text
            .parse()
            .map_or_else(|_| Value::Text(text.to_owned()), Value::Number),
        _ => Value::Text(text.to_owned()),
    }
}

/// An example of what a text of `format` looks like, shown in its empty field.
fn example(format: TextFormat) -> &'static str {
    match format {
        TextFormat::Email => "name@example.com",
        TextFormat::Uri => "https://example.com",
        TextFormat::Date => "2026-12-03",
        TextFormat::DateTime => "2026-12-03T10:00:00Z",
    }
}

/// The words of a [`QuestionForm`], translated by its owner.
#[derive(Debug, Clone)]
pub struct QuestionLabels {
    /// The button that sends the answer: "Send".
    pub submit: SharedString,
    /// The button that declines: "Decline".
    pub decline: SharedString,
    /// The button that dismisses: "Not now".
    pub dismiss: SharedString,
    /// After a required field's label: "required".
    pub required: SharedString,
    /// In place of a field this version cannot show: "This field can't be shown here".
    pub unknown: SharedString,
}

/// A question an agent asks, as a form: its message, its fields (text, numbers, yes or no,
/// choices, each with what it is for), what was wrong, and send, decline or dismiss. The agent
/// waits; nothing is sent for the user. A question this version cannot show in full can only be
/// declined or dismissed.
///
/// Follows [shadcn-svelte's questionnaire](https://www.shadcn-svelte.com/docs/components/questionnaire), with its forms.
#[derive(Debug, IntoElement)]
pub struct QuestionForm {
    id: ElementId,
    state: Entity<QuestionFormState>,
    labels: QuestionLabels,
    answer: Option<SharedString>,
    home: Option<Container>,
    style: StyleRefinement,
}

impl QuestionForm {
    /// The form of `state`, in `labels`' words.
    pub fn new(id: impl Into<ElementId>, state: &Entity<QuestionFormState>, labels: QuestionLabels) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            labels,
            answer: None,
            home: None,
            style: StyleRefinement::default(),
        }
    }

    /// Where bare references in the agent's message are read, the conversation's repository or
    /// that of an item (its key says it): `#12` in a question about `acme/widget#40` is
    /// `acme/widget#12`.
    #[must_use]
    pub fn home(mut self, home: impl Into<Container>) -> Self {
        self.home = Some(home.into());
        self
    }

    /// Answered: shows what was answered ("Sent · 2m") instead of the fields.
    #[must_use]
    pub fn answer(mut self, answer: impl Into<SharedString>) -> Self {
        self.answer = Some(answer.into());
        self
    }
}

impl Styled for QuestionForm {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for QuestionForm {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (warning, border, muted, danger) = (theme.warning, theme.border, theme.muted_foreground, theme.danger);
        let waiting = self.answer.is_none();
        let id = self.id.clone();
        let form = self.state.read(cx);
        let message = SharedString::from(form.question.message.clone());
        let single = form.question.fields.len() == 1;
        let answerable = form.answerable();
        let fields = form
            .question
            .fields
            .iter()
            .zip(&form.entries)
            .enumerate()
            .map(|(index, (field, entry))| {
                let error = form
                    .errors
                    .iter()
                    .find(|error| error.field.as_deref() == Some(field.key.as_str()))
                    .map(|error| SharedString::from(error.problem.clone()));
                field_view(
                    &id,
                    index,
                    field,
                    entry,
                    error.as_ref(),
                    single,
                    &self.labels,
                    &self.state,
                    danger,
                )
            })
            .collect::<Vec<_>>();
        // What is wrong with the answer as a whole, not one field.
        let general = form
            .errors
            .iter()
            .filter(|error| error.field.is_none())
            .map(|error| SharedString::from(error.problem.clone()))
            .collect::<Vec<_>>();
        let state = self.state.clone();
        let keys = (waiting && single).then(|| self.state.clone());
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Form)
            .aria_label(message.clone())
            // The keys its choices show pick them, while it waits for an answer.
            .when_some(keys, |form, state| {
                form.on_key_down(move |event, _, cx| {
                    let keystroke = &event.keystroke;
                    if keystroke.modifiers.modified() {
                        return;
                    }
                    if state.update(cx, |state, cx| state.choose_key(&keystroke.key, cx)) {
                        cx.stop_propagation();
                    }
                })
            })
            .flex()
            .flex_col()
            .gap(Space::Md)
            .p(Space::Md)
            .rounded(Radius::Lg.get(cx))
            .border_1()
            .border_color(if waiting { warning } else { border })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(Space::Sm)
                    .child(
                        Icon::new(if waiting {
                            IconName::MessageCircleQuestionMark
                        } else {
                            IconName::MessageCircle
                        })
                        .text_color(if waiting { warning } else { muted }),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Markdown::new((id.clone(), "message"), message).when_some(self.home, Markdown::home),
                        ),
                    ),
            )
            .map(|card| match self.answer {
                Some(answer) => card.child(Label::secondary(answer).id((id.clone(), "answer"))),
                None => card
                    .children(fields)
                    .children(general.into_iter().enumerate().map(|(index, problem)| {
                        Label::secondary(problem)
                            .id(ElementId::Name(format!("{id}-problem-{index}").into()))
                            .text_color(cx.theme().danger)
                    }))
                    .child(buttons(&id, &state, &self.labels, answerable)),
            })
            .refine_style(&self.style)
    }
}

/// Decline and dismiss, then send: the primary one last.
fn buttons(
    id: &ElementId,
    state: &Entity<QuestionFormState>,
    labels: &QuestionLabels,
    answerable: bool,
) -> gpui_kit::Div {
    let (decline, dismiss, submit) = (state.clone(), state.clone(), state.clone());
    div()
        .flex()
        .justify_end()
        .gap(Space::Sm)
        .child(
            Button::new((id.clone(), "dismiss"), labels.dismiss.clone())
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |_, _, cx| dismiss.update(cx, |state, cx| state.dismiss(cx))),
        )
        .child(
            Button::new((id.clone(), "decline"), labels.decline.clone())
                .variant(ButtonVariant::Outline)
                .size(ControlSize::Sm)
                .on_click(move |_, _, cx| decline.update(cx, |state, cx| state.decline(cx))),
        )
        .child(
            Button::new((id.clone(), "submit"), labels.submit.clone())
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Sm)
                .disabled(!answerable)
                .on_click(move |_, _, cx| submit.update(cx, |state, cx| state.submit(cx))),
        )
}

/// One field: its label (and whether it is required), what it is for, its control, and what is
/// wrong with it.
#[expect(clippy::too_many_arguments, reason = "the parts of one field, drawn once")]
fn field_view(
    form: &ElementId,
    index: usize,
    field: &QuestionField,
    entry: &Entry,
    error: Option<&SharedString>,
    single: bool,
    labels: &QuestionLabels,
    state: &Entity<QuestionFormState>,
    danger: Hsla,
) -> gpui_kit::AnyElement {
    let id = ElementId::Name(format!("{form}-field-{index}").into());
    let label = SharedString::from(field.title.clone().unwrap_or_else(|| field.key.clone()));
    let wrap = |control: gpui_kit::AnyElement| {
        let field_view = Field::new(id.clone(), label.clone())
            .control(control)
            .error(error.cloned());
        let field_view = match field.description.clone() {
            Some(description) => field_view.description(description),
            None => field_view,
        };
        if field.required {
            field_view.required(labels.required.clone()).into_any_element()
        } else {
            field_view.into_any_element()
        }
    };
    match (entry, &field.kind) {
        (Entry::Typed(input), _) => wrap(Input::new((id.clone(), "input"), input, label.clone()).into_any_element()),
        // The switch carries its label: no label above it as well.
        (Entry::Boolean(value), _) => {
            let state = state.clone();
            div()
                .id(id.clone())
                .flex()
                .flex_col()
                .gap(Space::Xs)
                .child(
                    Switch::new((id.clone(), "switch"), label.clone())
                        .checked(*value)
                        .on_change(move |checked, _, cx| {
                            state.update(cx, |state, cx| state.set_boolean(index, *checked, cx));
                        }),
                )
                .children(
                    field
                        .description
                        .clone()
                        .map(|description| Label::secondary(description).id((id.clone(), "description"))),
                )
                .children(
                    error
                        .cloned()
                        .map(|error| Label::secondary(error).id((id.clone(), "error")).text_color(danger)),
                )
                .into_any_element()
        }
        (Entry::Choice(chosen), FieldKind::Choice { options, multiple, .. }) => wrap(
            div()
                .flex()
                .flex_col()
                .gap(Space::Sm)
                .children(options.iter().enumerate().map(|(position, option)| {
                    choice_card(&id, position, option, chosen, *multiple, single, index, state)
                }))
                .into_any_element(),
        ),
        _ => wrap(
            Label::secondary(labels.unknown.clone())
                .id((id.clone(), "unknown"))
                .into_any_element(),
        ),
    }
}

#[expect(clippy::too_many_arguments, reason = "the parts of one choice, drawn once")]
fn choice_card(
    field: &ElementId,
    position: usize,
    option: &ChoiceOption,
    chosen: &[String],
    multiple: bool,
    single: bool,
    index: usize,
    state: &Entity<QuestionFormState>,
) -> ChoiceCard {
    let value = option.value.clone();
    let state = state.clone();
    let card = ChoiceCard::new(
        ElementId::Name(format!("{field}-option-{position}").into()),
        option.title.clone().unwrap_or_else(|| option.value.clone()),
    )
    .selected(chosen.contains(&option.value))
    .multiple(multiple)
    .on_click(move |_, cx| state.update(cx, |state, cx| state.choose(index, &value, cx)));
    let card = match option.description.clone() {
        Some(description) => card.description(description),
        None => card,
    };
    // Keys pick a choice when the question is that one field.
    match (single, KEYS.get(position)) {
        (true, Some(key)) => card.key(key),
        _ => card,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_typed_as_one_when_it_is() {
        let integer = FieldKind::Number {
            integer: true,
            minimum: None,
            maximum: None,
            default: None,
        };
        assert_eq!(typed("42", &integer), Value::Integer(42));
        assert_eq!(typed("4.2", &integer), Value::Text("4.2".into()));
        let number = FieldKind::Number {
            integer: false,
            minimum: None,
            maximum: None,
            default: None,
        };
        assert_eq!(typed("4.2", &number), Value::Number(4.2));
        assert_eq!(typed("many", &number), Value::Text("many".into()));
    }
}
