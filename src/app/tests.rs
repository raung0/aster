use super::*;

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
                let _ = app.grid(ui, &p, rect, scale);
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
