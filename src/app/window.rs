use super::*;

pub(super) fn open_editor(cx: &mut App) {
    cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("墨页".into()),
                traffic_light_position: cfg!(target_os = "macos")
                    .then_some(point(px(15.), px(TITLE_HEIGHT / 2. - 7.))),
                ..TitleBar::title_bar_options()
            }),
            window_min_size: Some(size(px(610.), px(360.))),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(980.), px(750.)),
                cx,
            ))),
            ..Default::default()
        },
        |window, cx| {
            let editor = cx.new(|cx| Editor::new(window, cx));
            editor.update(cx, |s, cx| {
                cx.on_next_frame(window, |_, _, _| settings::first_frame());
                s.start_guide();
                s.resume_session(window, cx);
                s.offer_recovery(window, cx);
                if s.settings.values.updates && !cfg!(any(test, feature = "layout-test")) {
                    s.check_updates(cx);
                }
            });
            #[cfg(all(
                feature = "layout-test",
                target_os = "macos",
                not(feature = "portable-pdf")
            ))]
            if std::env::var_os("MOYINK_RESEARCH_TEST").is_some() {
                tabs::split::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_PANELS_TEST").is_some() {
                ui::panels::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_WRITING_TEST").is_some() {
                crate::editor::writing::writing_smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_CONTEXT_TEST").is_some() {
                ui::context::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_NAV_TEST").is_some() {
                navigator::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_LIBRARY_TEST").is_some() {
                library::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_AGENT_TEST").is_some() {
                agent::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_BOTTOM_TEST").is_some() {
                live::bottom_test(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_VIEWPORT_TEST").is_some() {
                viewport::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_BACKGROUND_TEST").is_some() {
                settings::background_smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_SETTINGS_TEST").is_some() {
                settings::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_FORMULA_TEST").is_some() {
                formulas::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_FIGURE_TEST").is_some() {
                media::figures::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_MEDIA_TEST").is_some() {
                media::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_TABS_TEST").is_some() {
                tabs::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_TOOLS_TEST").is_some() {
                editing::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_CONTINUOUS_TEST").is_some() {
                live::continuous_test(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_BLOCK_TEST").is_some() {
                live::block_test(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if std::env::var_os("MOYINK_INLINE_TEST").is_some() {
                live::smoke(editor.clone(), window, cx);
            }
            #[cfg(feature = "layout-test")]
            if let Some(path) = std::env::var_os("MOYINK_LAYOUT_TEST") {
                editor.update(cx, |s, cx| {
                    s.load(path.into(), window, cx);
                    s.edit(0, false, window, cx);
                });
                window
                    .to_async(cx)
                    .spawn(async move |cx| {
                        for step in 0..5 {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(900))
                                .await;
                            cx.update(|w, _| match step {
                                0 | 1 => w.zoom_window(),
                                2 => w.resize(size(px(1250.), px(680.))),
                                3 => w.resize(size(px(710.), px(580.))),
                                _ => std::process::exit(0),
                            })
                            .unwrap();
                        }
                    })
                    .detach();
            }
            let weak = editor.downgrade();
            let context = window.to_async(cx);
            let target = weak.clone();
            termination::guard(move || {
                let target = target.clone();
                context
                    .spawn(async move |cx| {
                        let _ = target.update_in(cx, |s, w, cx| s.request_exit(Exit::App, w, cx));
                    })
                    .detach();
            });
            window.on_window_should_close(cx, move |w, cx| {
                if let Some(editor) = weak.upgrade() {
                    if editor.read(cx).pending {
                        return false;
                    }
                    if editor.read(cx).dirty
                        || editor.read(cx).tabs.has_dirty()
                        || editor.read(cx).pdf_dirty()
                    {
                        editor.update(cx, |s, cx| s.request_exit(Exit::Window, w, cx));
                        return false;
                    }
                    editor.update(cx, |s, cx| s.persist(cx));
                }
                termination::clear();
                true
            });
            cx.new(|cx| Root::new(editor, window, cx))
        },
    )
    .unwrap();
    cx.activate(true);
}
