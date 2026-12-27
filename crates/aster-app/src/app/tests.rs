//! Regression tests for page navigation, input handling, and screen layout.

use super::*;

/// A small series item with enough metadata to exercise browsing layouts.
fn sample() -> Item {
    Item {
        id: "sample".to_owned(),
        name: "Example series".to_owned(),
        kind: "Series".to_owned(),
        genres: vec!["Drama".to_owned()],
        overview: Some("An example description used to exercise the layout.".to_owned()),
        ..Default::default()
    }
}

#[test]
fn filter_and_details_without_server() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.items = vec![
        sample(),
        Item {
            name: "Different".into(),
            ..Default::default()
        },
    ];
    app.query = "drama".into();
    app.rebuild();
    assert_eq!(app.visible, vec![0]);
    app.open(&ctx, 0);
    assert!(app.page == Page::Detail);
    assert_eq!(app.selected.as_ref().unwrap().name, "Example series");
    app.back(&ctx);
    assert!(app.page == Page::Grid);
}

#[test]
fn grid_shortcuts_preserve_position_and_down_wraps() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Grid;
    app.items = vec![sample(); 4];
    app.rebuild();

    app.x.set(1.);
    app.y.set(1.);
    app.zoom.set(1.);

    for (key, page, row, zoom) in [
        (Key::Num1, Page::Grid, 1., 0.8),
        (Key::Num2, Page::Grid, 1., 1.),
        (Key::Num3, Page::Filter, 1., 1.),
        (Key::Escape, Page::Grid, 1., 1.),
        (Key::ArrowDown, Page::Grid, 2., 1.),
    ] {
        let input = RawInput {
            events: [true, false]
                .into_iter()
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect(),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        assert!(app.page == page);
        assert_eq!((app.x.target, app.y.target), (1., row));
        assert_eq!(app.zoom.target, zoom);
    }
}

#[test]
fn remote_back_closes_player_overlay_before_exiting() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Playing;
    app.from_player = Page::Detail;
    app.volume_active = true;

    for (pressed, repeat, page) in [
        (true, false, Page::Playing),
        (true, true, Page::Playing),
        (false, false, Page::Playing),
        (true, false, Page::Detail),
    ] {
        let input = RawInput {
            events: vec![Event::Key {
                key: Key::Backspace,
                physical_key: None,
                pressed,
                repeat,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        assert!(app.page == page);
        assert!(!app.volume_active);
    }
}

#[test]
fn filter_results_fit_above_the_sliding_keyboard() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Filter;
    app.sheet.set(1.);
    app.items = vec![sample(); 40];
    app.rebuild();

    let rect = Rect::from_min_size(Pos2::ZERO, vec2(1280., 720.));
    let scale = rect.height() / 810.;
    let mut row_counts = Vec::new();
    for (open, slide) in [(false, 0.), (true, 0.5), (true, 1.), (false, 0.5)] {
        app.keyboard_state.visible = open;
        app.keyboard_state.slide.set(slide);
        let input = RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let focus_id = GestureFocus::id();
                ctx.data_mut(|d| {
                    let focus = d.get_temp_mut_or_default::<GestureFocus>(focus_id);
                    focus.enabled = true;
                    focus.targets.clear();
                });
                let painter = ui.painter().clone();
                app.filter_ui(ui, &painter, rect, scale);

                let keyboard_top = app.keyboard_area(rect, scale).top() - 10. * scale;
                let first_result = rect.top() + 149. * scale;
                let focus = ctx.data(|d| d.get_temp::<GestureFocus>(focus_id).unwrap());
                let results = focus
                    .targets
                    .iter()
                    .filter(|(_, row)| row.top() >= first_result - 0.01);
                let mut count = 0;
                for (_, row) in results {
                    assert!(row.bottom() <= keyboard_top);
                    count += 1;
                }
                assert!(count > 0);
                row_counts.push(count);
            });
        });
    }
    assert!(row_counts[0] > row_counts[1] && row_counts[1] > row_counts[2]);
    assert_eq!(row_counts[1], row_counts[3]);
}

#[test]
fn headless_screen_layout_smoke() {
    for size in [vec2(1280., 720.), vec2(2560., 1440.), vec2(800., 600.)] {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.items = vec![sample()];
        app.rebuild();
        app.selected = Some(sample());
        app.detail.set(1.);
        app.overview.set(1.);
        app.sheet.set(1.);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let rect = ui.max_rect();
                let p = ui.painter().clone();
                let scale = (rect.height() / 810.).min(rect.width() / 1100.).max(0.35);
                let _ = app.menu_with_slide(ui, &p, rect, scale, 0.);
                let _ = app.login_ui(ui, &p, rect, scale);
                app.page = Page::Grid;
                app.grid(&p, rect, scale);
                app.page = Page::Detail;
                let _ = app.detail_panel(ui, &p, rect, scale);
                app.page = Page::Overview;
                let _ = app.overview_ui(ui, &p, rect, scale);
                app.page = Page::Filter;
                let _ = app.filter_ui(ui, &p, rect, scale);
                let _ = app.keyboard(ui, &p, rect, scale);
            });
        });
        assert!(!output.shapes.is_empty());
        assert!(!ctx
            .tessellate(output.shapes, output.pixels_per_point)
            .is_empty());
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn controller_qr_opens_for_the_focused_address() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Settings;
    app.action(&ctx, Action::Controller);
    assert!(app.page == Page::Settings && app.controller_open);
    app.controller_urls = vec![
        "http://192.168.1.15:8080/test".into(),
        "http://127.0.0.1:8080/test".into(),
    ];
    assert_eq!(
        app.controller_rows().collect::<Vec<_>>(),
        ["192.168.1.15", "127.0.0.1"]
    );
    let input = RawInput {
        events: [Key::ArrowDown, Key::Enter]
            .into_iter()
            .map(|key| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .collect(),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
    assert!(app.page == Page::Settings && app.controller_open);
    let (index, qr) = app.controller_qr.as_ref().unwrap();
    assert_eq!(*index, 1);
    assert!(output
        .textures_delta
        .set
        .iter()
        .any(|(id, _)| *id == qr.id()));
    app.animate_controller_popup(1. / 60.);
    assert!((0. ..1.).contains(&app.controller_qr_slide.value));
    for _ in 0..60 {
        app.animate_controller_popup(1. / 60.);
    }
    assert_eq!(app.controller_qr_slide.value, 1.);
    app.back(&ctx);
    app.animate_controller_popup(1. / 60.);
    assert!(app.page == Page::Settings && app.controller_open && !app.controller_popup_open());
    assert!(app.controller_qr.is_some());
    assert!((0. ..1.).contains(&app.controller_qr_slide.value));
    for _ in 0..60 {
        app.animate_controller_popup(1. / 60.);
    }
    assert!(app.controller_qr.is_none());
    app.back(&ctx);
    assert!(app.page == Page::Settings && !app.controller_open);
}

#[test]
fn forward_swipe_keeps_progress_when_opening_menu_submenus_or_details() {
    for (from, to) in [
        (Page::Menu, Page::Settings),
        (Page::Menu, Page::ContinueWatching),
        (Page::Grid, Page::Detail),
    ] {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.page = from;
        app.items = vec![sample()];
        app.rebuild();
        app.menu_index = app.libraries.len()
            + MENU_SUBMENUS
                .iter()
                .position(|&(page, _)| page == to)
                .unwrap_or(0);

        let input = RawInput {
            events: vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(-108., 0.),
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        assert!(app.forward_drag && app.page == from);
        let progress = app.forward_preview.value;
        assert!((app.forward_preview.target - 0.6).abs() < 0.001);
        assert_eq!(progress, motion::follow_slide(0., 0.6, 1. / 60.));

        let mut displayed_on_release = progress;
        for _ in 0..8 {
            displayed_on_release = app.forward_preview.value;
            let _ = ctx.run(RawInput::default(), |ctx| app.controls_input(ctx, 1. / 60.));
            if app.page == to {
                break;
            }
        }
        assert!(app.page == to && !app.forward_drag);
        assert_eq!(app.forward_preview.value, 0.);
        if to.is_menu_submenu() {
            assert_eq!(app.menu_submenu_slide.value, displayed_on_release);
            assert_eq!(app.menu_submenu_y.value, 1. - displayed_on_release);
            assert_eq!(app.menu_submenu_slide.velocity, 0.);
            assert_eq!(
                app.menu_submenu_y.velocity,
                -app.menu_submenu_slide.velocity
            );
        } else {
            assert_eq!(app.detail.value, displayed_on_release);
            assert_eq!(app.detail.velocity, 0.);
        }
    }
}

#[test]
fn pinch_zoom_stays_above_default_after_release() {
    for page in [Page::Grid, Page::Detail] {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.page = page;
        app.detail_zoom.set(1.);
        let input = RawInput {
            events: vec![Event::Zoom(1.6)],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        for _ in 0..10 {
            let _ = ctx.run(RawInput::default(), |ctx| app.controls_input(ctx, 1. / 60.));
        }
        assert!(app.page == page);
        let zoom = if page == Page::Detail {
            app.detail_zoom.target
        } else {
            app.zoom.target
        };
        assert_eq!(zoom, MAX_ZOOM);
    }
}

#[test]
fn details_return_to_the_previous_grid_zoom_before_panning() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Grid;
    app.items = vec![sample()];
    app.rebuild();
    app.zoom.set(0.7);
    app.detail_zoom.set(1.);
    app.open(&ctx, 0);
    assert_eq!(app.detail_zoom.value, MAX_ZOOM);
    app.detail.set(1.);
    assert_eq!(app.rendered_grid_zoom(), MAX_ZOOM);

    app.back(&ctx);
    assert!(app.page == Page::Grid);
    let previous_x = app.x.target;
    for (progress, can_pan) in [(0.5, false), (0., true)] {
        app.detail.set(progress);
        let input = RawInput {
            events: vec![Event::MouseMoved(vec2(80., 0.))],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        assert_eq!(app.x.target != previous_x, can_pan);
    }
    assert_eq!(app.rendered_grid_zoom(), 0.7);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn phone_pan_projects_release_momentum_before_snapping() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Grid;
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 810.));
    let motion = RawInput {
        screen_rect: Some(screen),
        events: vec![Event::MouseMoved(vec2(50., 0.))],
        ..Default::default()
    };
    let _ = ctx.run(motion, |ctx| app.controls_input(ctx, 1. / 60.));
    assert!(app.x.target < 0.5);

    app.gesture.phone_release(vec2(900., 0.));
    let release = RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let _ = ctx.run(release, |ctx| app.controls_input(ctx, 1. / 60.));
    assert_eq!(app.x.target, 1.);
    assert!(app.x.velocity > 0.);
}

#[cfg(debug_assertions)]
#[test]
fn keyboard_test_returns_to_developer_submenu() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Settings;
    app.action(&ctx, Action::Developer);
    assert!(app.page == Page::Settings && app.developer_open);

    let input = RawInput {
        events: vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
    assert!(app.page == Page::KeyboardTest && app.keyboard_state.visible);

    app.back(&ctx);
    assert!(app.page == Page::KeyboardTest && !app.keyboard_state.visible);
    app.back(&ctx);
    assert!(app.page == Page::Settings && app.developer_open);
    app.back(&ctx);
    assert!(app.page == Page::Settings && !app.developer_open);
}

#[test]
fn submenu_swipe_reverses_from_the_current_position() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Settings;
    app.action(&ctx, Action::LanguageMenu(false));
    app.language_slide.set(0.6);

    for (delta, progress) in [(18., 0.5), (-9., 0.45)] {
        let input = RawInput {
            events: vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(delta, 0.),
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        assert!(app.settings_forward_swipe.is_none());
        assert!((app.settings_back_swipe.unwrap() - progress).abs() < 0.001);
    }

    for _ in 0..8 {
        let _ = ctx.run(RawInput::default(), |ctx| app.controls_input(ctx, 1. / 60.));
        if app.settings_back_swipe.is_none() {
            break;
        }
    }
    assert!(app.settings_back_swipe.is_none());
    assert!((app.language_slide.value - 0.55).abs() < 0.001);
}

#[test]
fn scrolling_submenu_is_clipped_to_its_sliding_viewport() {
    let ctx = Context::default();
    let app = App::new(&ctx);
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1000., 700.));
    for top in [600., 700.] {
        let input = RawInput {
            screen_rect: Some(viewport),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            let painter = ctx
                .layer_painter(LayerId::background())
                .with_clip_rect(viewport);
            let column = Rect::from_min_size(pos2(40., top), vec2(300., viewport.height()));
            app.menu_column(
                &painter,
                column,
                1.,
                ["english", "french", "german"].into_iter(),
                6.,
                0,
                false,
                1.,
            );
        });
        if top == viewport.bottom() {
            assert!(output.shapes.is_empty());
        } else {
            assert!(!output.shapes.is_empty());
            assert!(output
                .shapes
                .iter()
                .all(|shape| shape.clip_rect.top() >= top));
        }
    }
}

#[test]
fn settings_rows_leave_with_the_upward_sliding_column() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Menu;
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1000., 700.));
    for bottom in [100., 0.] {
        let input = RawInput {
            screen_rect: Some(viewport),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                let painter = ui.painter().clone().with_clip_rect(viewport);
                let column = Rect::from_min_max(pos2(40., bottom - 700.), pos2(450., bottom));
                app.settings(ui, &painter, column, 1.);
            });
        });
        let mut rows = output
            .shapes
            .iter()
            .filter(|shape| matches!(shape.shape, epaint::Shape::Text(_)));
        if bottom == 0. {
            assert!(rows.next().is_none());
        } else {
            assert!(rows
                .next()
                .is_some_and(|shape| shape.clip_rect.bottom() <= bottom));
            assert!(rows.all(|shape| shape.clip_rect.bottom() <= bottom));
        }
    }
}

#[test]
fn overview_submenus_slide_and_back_reverses_to_the_parent() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Overview;
    app.overview.set(1.);
    app.selected = Some(sample());
    app.episodes = vec![Item {
        name: "Pilot".into(),
        parent_index_number: Some(1),
        index_number: Some(1),
        ..Default::default()
    }];
    app.action(&ctx, Action::Season(None));
    app.overview_menu_slide.set(1.);
    app.overview_menu_outgoing = None;
    app.action(&ctx, Action::Season(Some(1)));
    app.overview_menu_slide.value = 0.4;

    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.));
    let input = RawInput {
        screen_rect: Some(viewport),
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let painter = ui.painter().clone();
            app.overview_ui(ui, &painter, viewport, 1.);
        });
    });
    let text_clips = output
        .shapes
        .iter()
        .filter_map(|shape| {
            matches!(shape.shape, epaint::Shape::Text(_)).then_some(shape.clip_rect)
        })
        .collect::<Vec<_>>();
    let seam = viewport.width() * 0.6;
    for label in ["Example series", "Drama", "An example description"] {
        let mut header = output.shapes.iter().filter(|shape| {
            matches!(&shape.shape, epaint::Shape::Text(text) if text.galley.text().starts_with(label))
        });
        assert!(header
            .next()
            .is_some_and(|shape| shape.clip_rect == viewport));
        assert!(header.next().is_none());
    }
    assert!(text_clips.iter().any(|clip| clip.right() <= seam + 0.01));
    assert!(text_clips.iter().any(|clip| clip.left() >= seam - 0.01));

    app.back_commit = Some((true, 0.5));
    app.back(&ctx);
    assert!(app.page == Page::Overview && app.browsing && app.season.is_none());
    assert_eq!(app.overview_menu_slide.value, 0.6);
    assert!(app
        .overview_menu_outgoing
        .is_some_and(|(_, forward)| !forward));
    assert!(app.back_commit.is_none());
}

#[test]
fn overview_swipes_move_submenus_in_proportion_to_the_drag() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Overview;
    app.overview.set(1.);
    app.selected = Some(sample());
    let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1200., 800.));
    let input = RawInput {
        screen_rect: Some(viewport),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
            let focus = GestureFocus {
                enabled: true,
                selected: Some(ui.id().with(("overview", 3usize))),
                ..Default::default()
            };
            ctx.data_mut(|d| d.insert_temp(GestureFocus::id(), focus));
            let painter = ui.painter().clone();
            app.overview_ui(ui, &painter, viewport, 1.);
        });
    });

    for (forward, direction) in [(true, -1.), (false, 1.)] {
        for (movement, progress) in [(45., 0.25), (63., 0.6)] {
            let input = RawInput {
                events: vec![Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta: vec2(movement * direction, 0.),
                    modifiers: Modifiers::NONE,
                }],
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
            assert_eq!(app.overview_menu_drag, Some(forward));
            assert!((app.overview_menu_slide.target - progress).abs() < 0.001);
            assert!(app.overview_menu_slide.value < progress);
        }

        for _ in 0..8 {
            let _ = ctx.run(RawInput::default(), |ctx| app.controls_input(ctx, 1. / 60.));
            if app.overview_menu_drag.is_none() {
                break;
            }
        }
        assert!(app.overview_menu_drag.is_none());
        assert_eq!(app.browsing, forward);
        assert_eq!(app.overview_menu_slide.target, 1.);
        app.overview_menu_slide.set(1.);
        app.overview_menu_outgoing = None;
        // The native wheel fallback keeps the axis latched briefly after release.
        for _ in 0..15 {
            let _ = ctx.run(RawInput::default(), |ctx| app.controls_input(ctx, 1. / 60.));
        }
    }
}

#[test]
fn returning_to_a_library_restores_the_title_and_its_detail_selection() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Grid;
    app.grid_key = Some("library".into());
    app.items = vec![
        Item {
            id: "other".into(),
            ..sample()
        },
        sample(),
    ];
    app.rebuild();
    app.x.set(1.);
    app.open(&ctx, 1);

    let input = RawInput {
        events: vec![Event::Key {
            key: Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
    assert_eq!(app.detail_index, 1);

    app.back(&ctx);
    app.back(&ctx);
    assert!(app.page == Page::Menu);
    app.page = Page::Grid;
    app.items.swap(0, 1);
    app.rebuild();
    app.restore_grid();
    let focused = motion::index(app.x.target as i32, app.y.target as i32, app.visible.len());
    app.open(&ctx, focused);
    assert_eq!(app.selected.as_ref().unwrap().id, "sample");
    assert_eq!(app.detail_index, 1);

    app.back(&ctx);
    app.open(&ctx, 1);
    assert_eq!(app.selected.as_ref().unwrap().id, "other");
    assert_eq!(app.detail_index, 0);
}

#[test]
fn vertical_menu_navigation_wraps_at_both_ends() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.resume.items = vec![sample(); 3];

    for (page, last) in [
        (Page::Menu, MENU_SUBMENUS.len() - 1),
        (Page::ContinueWatching, 2),
        (Page::Detail, 4),
    ] {
        app.page = page;
        for (key, expected) in [(Key::ArrowUp, last), (Key::ArrowDown, 0)] {
            let _ = ctx.run(menu_key(key), |ctx| app.controls_input(ctx, 1. / 60.));
            let index = match page {
                Page::Menu => app.menu_index,
                Page::ContinueWatching => app.resume.index,
                Page::Detail => app.detail_index,
                _ => unreachable!(),
            };
            assert_eq!(index, expected);
        }
    }
}

#[test]
fn overview_two_finger_tap_opens_and_dismisses_row_actions() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Overview;
    app.browsing = true;
    let row = Id::new("focused episode");
    let target = (row, "episode-id".to_owned(), 0);
    app.overview_row_targets.push(target.clone());
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id())
            .selected = Some(row);
    });

    let _ = ctx.run(menu_key(crate::input::TWO_FINGER_TAP_KEY), |ctx| {
        app.controls_input(ctx, 1. / 60.);
    });
    assert_eq!(app.overview_row_menu.as_ref(), Some(&target));

    let _ = ctx.run(menu_key(crate::input::TWO_FINGER_TAP_KEY), |ctx| {
        app.controls_input(ctx, 1. / 60.);
    });
    assert!(app.page == Page::Overview);
    assert!(app.overview_row_menu.is_none());
    assert_eq!(app.overview_row_menu_outgoing.as_ref(), Some(&target));
    assert_eq!(app.overview_menu_focus, Some(row));
}

#[test]
fn context_click_does_not_navigate_back_or_open_filters() {
    for page in [
        Page::Menu,
        Page::Grid,
        Page::Detail,
        Page::Settings,
        Page::Playing,
    ] {
        for secondary in [false, true] {
            let ctx = Context::default();
            let mut app = App::new(&ctx);
            app.page = page;
            app.keyboard_state.visible = false;
            let input = if secondary {
                RawInput {
                    events: vec![Event::PointerButton {
                        pos: pos2(20., 20.),
                        button: PointerButton::Secondary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    }],
                    ..Default::default()
                }
            } else {
                menu_key(crate::input::TWO_FINGER_TAP_KEY)
            };
            let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
            assert!(app.page == page);
        }
    }
}

#[test]
fn overview_wraps_to_the_actual_last_row_of_a_scrolling_menu() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Overview;
    app.browsing = true;
    for (key, expected_offset, expected_row) in [
        (Key::ArrowUp, 3, 4),
        (Key::ArrowDown, 0, 0),
        (Key::ArrowDown, 0, 1),
        (Key::ArrowDown, 1, 2),
    ] {
        let _ = ctx.run(menu_key(key), |ctx| {
            let mut expected = None;
            CentralPanel::default().show(ctx, |ui| {
                ctx.data_mut(|d| {
                    d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id())
                        .enabled = true
                });
                let offset = paint::menu_list_window(ui, "episode", 5, 2, app.list_offset);
                for i in offset..offset + 2 {
                    let rect =
                        Rect::from_min_size(pos2(40., 40. * (i - offset) as f32), vec2(200., 30.));
                    hit(ui, rect, ("episode", i));
                }
                expected = Some(ui.id().with(("episode", expected_row)));
            });
            app.controls_input(ctx, 1. / 60.);
            let selected = ctx.data(|d| {
                d.get_temp::<GestureFocus>(GestureFocus::id())
                    .unwrap()
                    .selected
            });
            assert_eq!(selected, expected);
            assert_eq!(app.list_offset, expected_offset);
        });
    }
}

#[test]
fn overview_scroll_gestures_stop_at_list_ends() {
    for (offset, row, delta) in [(0, 0, 50.), (3, 4, -50.)] {
        let ctx = Context::default();
        let mut app = App::new(&ctx);
        app.page = Page::Overview;
        app.browsing = true;
        app.list_offset = offset;
        let input = RawInput {
            events: vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., delta),
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            let mut selected = None;
            CentralPanel::default().show(ctx, |ui| {
                let id = ui.id().with(("episode", row));
                selected = Some(id);
                ctx.data_mut(|d| {
                    let focus = d.get_temp_mut_or_default::<GestureFocus>(GestureFocus::id());
                    focus.enabled = true;
                    focus.selected = Some(id);
                });
                let offset = paint::menu_list_window(ui, "episode", 5, 2, app.list_offset);
                for i in offset..offset + 2 {
                    let rect =
                        Rect::from_min_size(pos2(40., 40. * (i - offset) as f32), vec2(200., 30.));
                    hit(ui, rect, ("episode", i));
                }
            });
            app.controls_input(ctx, 1. / 60.);
            assert_eq!(
                ctx.data(|d| d
                    .get_temp::<GestureFocus>(GestureFocus::id())
                    .unwrap()
                    .selected),
                selected
            );
            assert_eq!(app.list_offset, offset);
        });
    }
}

#[test]
fn quit_menu_scroll_stops_at_edges_and_keyboard_wraps() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Menu;
    app.quit_open = true;
    for (index, delta) in [(0, 50.), (1, -50.)] {
        app.quit_index = index;
        let input = RawInput {
            events: vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., delta),
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        assert_eq!(app.quit_index, index);
    }
    let _ = ctx.run(menu_key(Key::ArrowDown), |ctx| {
        app.controls_input(ctx, 1. / 60.)
    });
    assert_eq!(app.quit_index, 0);
    let _ = ctx.run(menu_key(Key::ArrowUp), |ctx| {
        app.controls_input(ctx, 1. / 60.)
    });
    assert_eq!(app.quit_index, 1);
}

/// Build one press-and-release cycle for a keyboard navigation key.
fn menu_key(key: Key) -> RawInput {
    RawInput {
        events: [true, false]
            .map(|pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .into(),
        ..Default::default()
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn holding_escape_closes_only_the_controller_popup() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Settings;
    app.controller_open = true;
    app.controller_qr_slide.set(1.);

    for (pressed, repeat) in [(true, false), (true, true), (false, false)] {
        let input = RawInput {
            events: vec![Event::Key {
                key: Key::Escape,
                physical_key: None,
                pressed,
                repeat,
                modifiers: Modifiers::NONE,
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| app.controls_input(ctx, 1. / 60.));
        assert!(app.page == Page::Settings && app.controller_open);
        assert!(!app.controller_popup_open());
        assert_eq!(app.back_preview.value, 0.);
        assert!(app.back_commit.is_none());
    }
}

#[test]
fn popup_back_swipe_does_not_continue_to_the_parent_page_on_release() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Playing;
    app.from_player = Page::Detail;
    app.track_popup = Some((true, 0, Vec::new()));
    let swipe = RawInput {
        events: vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(108., 0.),
            modifiers: Modifiers::NONE,
        }],
        ..Default::default()
    };

    let _ = ctx.run(swipe, |ctx| app.controls_input(ctx, 1. / 60.));
    assert!(app.track_popup.is_none());
    for _ in 0..15 {
        let _ = ctx.run(RawInput::default(), |ctx| app.controls_input(ctx, 1. / 60.));
        assert!(app.page == Page::Playing);
        assert!(!app.back_tracking && app.back_commit.is_none());
        assert_eq!(app.back_preview.value, 0.);
    }
    assert!(!app.local_back_latched);
}

#[test]
fn overview_back_swipe_reverses_an_opening_submenu_without_previewing_the_page() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Overview;
    app.action(&ctx, Action::Season(None));
    app.overview_menu_slide.value = 0.4;

    let swipe = RawInput {
        events: vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(45., 0.),
            modifiers: Modifiers::NONE,
        }],
        ..Default::default()
    };
    let _ = ctx.run(swipe, |ctx| app.controls_input(ctx, 1. / 60.));
    assert_eq!(app.overview_menu_drag, Some(false));
    assert!(app.page == Page::Overview && !app.browsing);
    assert!(!app.back_tracking && app.back_commit.is_none());
    assert_eq!(app.back_preview.value, 0.);
}

#[test]
fn nested_library_back_swipe_restores_the_parent_without_a_page_transition() {
    let ctx = Context::default();
    let mut app = App::new(&ctx);
    app.page = Page::Grid;
    app.grid_key = Some("child".into());
    app.library_history.push(LibraryPage {
        items: vec![sample()],
        name: "Parent".into(),
        key: Some("parent".into()),
    });
    let swipe = RawInput {
        events: vec![Event::MouseWheel {
            unit: MouseWheelUnit::Point,
            delta: vec2(108., 0.),
            modifiers: Modifiers::NONE,
        }],
        ..Default::default()
    };
    let _ = ctx.run(swipe, |ctx| app.controls_input(ctx, 1. / 60.));
    for _ in 0..15 {
        let _ = ctx.run(RawInput::default(), |ctx| app.controls_input(ctx, 1. / 60.));
    }

    assert!(app.page == Page::Grid);
    assert_eq!(app.grid_key.as_deref(), Some("parent"));
    assert!(app.back_commit.is_none());
    assert_eq!(app.page_scale.value, 1.);
}
