//! A question an agent asks, answered in a window: checked against the question, sent, or
//! declined.

use gargouille_model::agent::{ChoiceOption, Field, FieldKind, Question, QuestionAnswer, RequestId, Value};
use gargouille_ui::{QuestionEvent, QuestionForm, QuestionFormState, QuestionLabels};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, ElementId, Entity, TestAppContext, VisualTestContext, Window, div};

struct Asked {
    form: Entity<QuestionFormState>,
    answers: Vec<QuestionAnswer>,
}

impl Render for Asked {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let labels = QuestionLabels {
            submit: "Send".into(),
            decline: "Decline".into(),
            dismiss: "Not now".into(),
            required: "required".into(),
            unknown: "Not shown".into(),
        };
        div()
            .size_full()
            .child(QuestionForm::new("question", &self.form, labels))
    }
}

/// A question of a required choice of one, and a yes or no.
fn question() -> Question {
    let option = |value: &str| ChoiceOption {
        value: value.into(),
        title: None,
        description: None,
    };
    Question {
        id: RequestId(1),
        session: None,
        tool_call: None,
        message: "How?".into(),
        fields: vec![
            Field {
                key: "how".into(),
                title: Some("How".into()),
                description: None,
                required: true,
                kind: FieldKind::Choice {
                    options: vec![option("push"), option("comment")],
                    multiple: false,
                    min_items: None,
                    max_items: None,
                    default: Vec::new(),
                },
            },
            Field {
                key: "draft".into(),
                title: Some("Draft".into()),
                description: None,
                required: false,
                kind: FieldKind::Boolean { default: Some(true) },
            },
        ],
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Asked>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| {
        let form = cx.new(|cx| QuestionFormState::new(question(), window, cx));
        cx.subscribe(&form, |asked: &mut Asked, _, event: &QuestionEvent, _| {
            let QuestionEvent::Answer(answer) = event;
            asked.answers.push(answer.clone());
        })
        .detach();
        Asked {
            form,
            answers: Vec::new(),
        }
    });
    cx.run_until_parked();
    (view, cx)
}

fn click(cx: &mut VisualTestContext, id: ElementId) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn a_required_choice_is_asked_for_then_the_answer_is_sent(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    click(cx, (ElementId::from("question"), "submit").into());
    cx.read(|cx| assert!(view.read(cx).answers.is_empty(), "refused: nothing chosen"));

    click(cx, ElementId::Name("question-field-0-option-1".into()));
    click(cx, (ElementId::from("question"), "submit").into());
    cx.read(|cx| {
        assert_eq!(
            view.read(cx).answers,
            [QuestionAnswer::Accept(vec![
                ("how".into(), Value::Text("comment".into())),
                ("draft".into(), Value::Boolean(true)),
            ])]
        );
    });
}

#[gpui_kit::test]
fn a_question_can_be_declined(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    click(cx, (ElementId::from("question"), "decline").into());
    cx.read(|cx| assert_eq!(view.read(cx).answers, [QuestionAnswer::Decline]));
}
