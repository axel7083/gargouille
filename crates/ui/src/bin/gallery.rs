//! Shows every story of `gargouille-ui`, to review components by eye.
//!
//! ```sh
//! cargo run -p gargouille-ui --features stories --bin gallery            # light
//! cargo run -p gargouille-ui --features stories --bin gallery -- --dark  # dark
//! ```

use gpui_kit::TaskExt as _;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Window, WindowOptions};

use gargouille_ui::Label;
use gargouille_ui::stories::{Story, stories};
use gargouille_ui::tokens::Space;

struct Gallery {
    stories: Vec<Story>,
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(cx.theme().font_size);
        let theme = cx.theme();
        v_flex()
            .id("gallery")
            .size_full()
            .overflow_y_scroll()
            .gap(Space::Xl)
            .p(Space::Xl)
            .bg(theme.secondary)
            .children(self.stories.iter().map(|story| {
                v_flex()
                    .gap(Space::Sm)
                    .child(Label::secondary(story.name).id(story.name))
                    .child(
                        h_flex()
                            .w(story.size.width)
                            .h(story.size.height)
                            .child((story.render)(window, cx)),
                    )
            }))
    }
}

fn main() {
    let mode = if std::env::args().any(|arg| arg == "--dark") {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    gpui_kit::application()
        .with_assets(gargouille_ui::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            gargouille_ui::stories::bind_keys(cx);
            gargouille_ui::theme::register_fonts(cx).expect("the bundled fonts load");
            gargouille_ui::theme::set_mode(mode, cx);
            #[allow(
                clippy::disallowed_methods,
                reason = "one-shot: the gallery's only window, nothing to show a failure in"
            )]
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                cx.new(|_| Gallery { stories: stories() })
            })
            // The window opens asynchronously; a failure is logged.
            .detach_and_log_err(cx);
        });
}
