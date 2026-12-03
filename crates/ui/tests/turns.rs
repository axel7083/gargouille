//! The parts of an agent's turn fold and unfold on a click, keeping their state.

use gargouille_model::agent::{ToolCall, ToolContent, ToolKind, ToolStatus};
use gargouille_ui::{Trace, TraceLine};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, ElementId, TestAppContext, Window, div};

struct Turn;

impl Render for Turn {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let call = ToolCall {
            id: "lint".into(),
            title: Some("Ran the lint".into()),
            kind: Some(ToolKind::Execute),
            status: Some(ToolStatus::Failed),
            raw_input: Some(r#"{"command":"lint"}"#.into()),
            content: Some(vec![ToolContent::Text("no such task".into())]),
            ..ToolCall::default()
        };
        div()
            .size_full()
            .child(Trace::new("trace", "Worked for 3s · 1 step").line(TraceLine::tool_call("lint", &call)))
    }
}

fn header() -> ElementId {
    (ElementId::from("trace"), "header").into()
}

fn line() -> ElementId {
    (ElementId::from("lint"), "row").into()
}

#[gpui_kit::test]
fn a_finished_turn_folds_and_its_lines_open_on_a_click(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let window = cx.add_window(|_, _| Turn);
    cx.run_until_parked();
    let window = window.into();
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(header()).expanded(), Some(false));
        assert!(window.try_find(line()).is_none(), "a finished turn is folded");

        window.click(header(), cx);
        window.render_frame(cx);
        assert_eq!(window.find(header()).expanded(), Some(true));
        assert_eq!(window.find(line()).expanded(), Some(false), "a line's detail is folded");

        window.click(line(), cx);
        window.render_frame(cx);
        assert_eq!(window.find(line()).expanded(), Some(true));
    })
    .unwrap();
}
