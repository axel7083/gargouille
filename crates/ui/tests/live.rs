//! Items shown in text follow their entity: a change redraws every view showing the item.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gargouille_model::{ItemKey, ItemState, ItemType};
use gargouille_ui::live::{Directory, ItemDirectory, ItemSnapshot, ReferenceResolver, References};
use gargouille_ui::{Markdown, Menu, samples};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{App, Context, Entity, Role, TestAppContext, Window, div};

/// One item, `acme/infra!88`; what was opened.
struct OneItem(Entity<ItemSnapshot>, Rc<RefCell<Vec<ItemKey>>>);

impl ItemDirectory for OneItem {
    fn item(&self, key: &ItemKey, cx: &mut App) -> Option<Entity<ItemSnapshot>> {
        (self.0.read(cx).key == *key).then(|| self.0.clone())
    }

    fn open(&self, key: &ItemKey, _: &mut Window, _: &mut App) {
        self.1.borrow_mut().push(key.clone());
    }

    fn menu(&self, _: &ItemKey, _: &mut Window, _: &mut App) -> Menu {
        Menu::new()
    }
}

/// Finds `!88`.
struct FindsBang88(ItemKey);

impl ReferenceResolver for FindsBang88 {
    fn find(&self, text: &str, _: Option<&gargouille_model::Container>) -> Vec<(Range<usize>, ItemKey)> {
        text.match_indices("!88")
            .map(|(start, _)| (start..start + 3, self.0.clone()))
            .collect()
    }
}

/// A description naming the item; counts its renders.
#[derive(Default)]
struct Description {
    renders: usize,
}

impl Render for Description {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        div().size_full().child(Markdown::new("description", "Waits for !88."))
    }
}

fn chip_labels(window: &mut Window) -> Vec<String> {
    window
        .find_all_by_role(Role::Link)
        .into_iter()
        .filter_map(|node| node.label().map(str::to_owned))
        .collect()
}

#[gpui_kit::test]
fn a_merge_seen_by_the_directory_changes_the_text_that_names_the_item(cx: &mut TestAppContext) {
    let key = ItemKey::change("gitlab", "gitlab.com", "acme/infra", 88);
    let item = cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
        let item = cx.new(|_| ItemSnapshot {
            key: key.clone(),
            item_type: ItemType::MergeRequest,
            state: ItemState::Open,
            title: "Add the 1.3 release files".into(),
            reference: "acme/infra!88".into(),
            state_label: "Open".into(),
            source: samples::GITLAB,
        });
        cx.set_global(Directory(Rc::new(OneItem(item.clone(), Rc::default()))));
        cx.set_global(References(Rc::new(FindsBang88(key.clone()))));
        item
    });
    let unrelated = cx.update(|cx| cx.new(|_| 0_u32));
    let window = cx.add_window(|_, _| Description::default());
    cx.run_until_parked();
    let renders = window
        .update(cx, |view, window, _| {
            assert_eq!(chip_labels(window), ["acme/infra!88, Open, Add the 1.3 release files"]);
            view.renders
        })
        .unwrap();

    // Nothing shown changes: no render.
    unrelated.update(cx, |count, cx| {
        *count += 1;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(window.update(cx, |view, _, _| view.renders).unwrap(), renders);

    // The item is merged: the view renders again, by itself, and shows it.
    item.update(cx, |item, cx| {
        item.state = ItemState::Merged;
        item.state_label = "Merged".into();
        cx.notify();
    });
    cx.run_until_parked();
    window
        .update(cx, |view, window, _| {
            assert!(view.renders > renders, "the view was not redrawn");
            assert_eq!(
                chip_labels(window),
                ["acme/infra!88, Merged, Add the 1.3 release files"]
            );
        })
        .unwrap();
}

#[gpui_kit::test]
fn the_keyboard_reaches_an_item_in_a_text_and_opens_it(cx: &mut TestAppContext) {
    let key = ItemKey::change("gitlab", "gitlab.com", "acme/infra", 88);
    let opened: Rc<RefCell<Vec<ItemKey>>> = Rc::default();
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
        let item = cx.new(|_| ItemSnapshot {
            key: key.clone(),
            item_type: ItemType::MergeRequest,
            state: ItemState::Open,
            title: "Add the 1.3 release files".into(),
            reference: "acme/infra!88".into(),
            state_label: "Open".into(),
            source: samples::GITLAB,
        });
        cx.set_global(Directory(Rc::new(OneItem(item, opened.clone()))));
        cx.set_global(References(Rc::new(FindsBang88(key.clone()))));
    });
    let (_, cx) = cx.add_window_view(|_, _| Description::default());
    cx.run_until_parked();
    // Tab until the chip, a link in the text, has the focus; Space does not follow a link,
    // Enter opens its item.
    for _ in 0..4 {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.focus_next(cx);
        });
        gargouille_ui::test_support::press(cx, "space");
        assert!(opened.borrow().is_empty(), "Space does not follow a link");
        gargouille_ui::test_support::press(cx, "enter");
        if !opened.borrow().is_empty() {
            break;
        }
    }
    assert_eq!(*opened.borrow(), [key], "Enter on the chip opens its item");
}
