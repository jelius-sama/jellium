mod config;
mod hyprland;

use gpui::{
    App, Bounds, Context, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions, div,
    prelude::*, px, rgb, rgba, size,
};
use gpui_platform::application;

use crate::config::{CARD_BLUR_PX, TARGET_OPACITY, WINDOW_HEIGHT, WINDOW_WIDTH, colors};

struct CounterApp {
    count: i32,
    opacity: f32,
}

impl CounterApp {
    fn new(opacity: f32, cx: &mut Context<Self>) -> Self {
        let mut rx = hyprland::spawn_reload_watcher(TARGET_OPACITY);

        cx.spawn(async move |this, cx| {
            loop {
                let (next_rx, maybe_opacity) = cx
                    .background_executor()
                    .spawn(async move {
                        let val = match rx.recv() {
                            Ok(v) => Some(v),
                            Err(_) => None,
                        };
                        return (rx, val);
                    })
                    .await;
                rx = next_rx;

                let new_opacity = match maybe_opacity {
                    Some(v) => v,
                    None => break,
                };

                let update_res = this.update(cx, |app, cx| {
                    app.opacity = new_opacity;
                    cx.notify();
                });

                if update_res.is_err() {
                    break;
                }
            }
        })
        .detach();

        return Self { count: 0, opacity };
    }
}

impl Render for CounterApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        return div()
            .relative()
            .flex()
            .size_full()
            .bg(config::rgb_with_opacity(colors::BASE, self.opacity))
            .justify_center()
            .items_center()
            .text_color(rgb(colors::TEXT))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .justify_center()
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .w(px(360.0))
                            .h(px(240.0))
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-40.0))
                                    .left(px(-40.0))
                                    .size(px(180.0))
                                    .rounded_full()
                                    .bg(rgb(colors::BLUE)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .bottom(px(-40.0))
                                    .right(px(-40.0))
                                    .size(px(180.0))
                                    .rounded_full()
                                    .bg(rgb(colors::MAUVE)),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_4()
                    .w(px(320.0))
                    .p_6()
                    .bg(rgba(colors::CARD_BG))
                    .backdrop_blur(px(CARD_BLUR_PX))
                    .rounded(px(20.0))
                    .squircle()
                    .border_1()
                    .border_color(rgba(colors::CARD_BORDER))
                    .shadow_lg()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(colors::SUBTEXT))
                            .child("GPUI Counter"),
                    )
                    .child(div().text_3xl().child(format!("{}", self.count)))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .id("dec-btn")
                                    .px_5()
                                    .py_2()
                                    .bg(rgba(colors::RED_TINT))
                                    .hover(|s| {
                                        return s.bg(rgb(colors::RED));
                                    })
                                    .text_color(rgb(colors::BASE))
                                    .rounded(px(10.0))
                                    .squircle()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.count -= 1;
                                        cx.notify();
                                    }))
                                    .child("-"),
                            )
                            .child(
                                div()
                                    .id("inc-btn")
                                    .px_5()
                                    .py_2()
                                    .bg(rgba(colors::BLUE_TINT))
                                    .hover(|s| {
                                        return s.bg(rgb(colors::BLUE));
                                    })
                                    .text_color(rgb(colors::BASE))
                                    .rounded(px(10.0))
                                    .squircle()
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _event, _window, cx| {
                                        this.count += 1;
                                        cx.notify();
                                    }))
                                    .child("+"),
                            ),
                    ),
            );
    }
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(WINDOW_WIDTH), px(WINDOW_HEIGHT)), cx);
        let opacity = hyprland::compensated_app_alpha(TARGET_OPACITY);

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_background: WindowBackgroundAppearance::Blurred,
                ..Default::default()
            },
            move |_, cx| {
                return cx.new(move |cx| {
                    return CounterApp::new(opacity, cx);
                });
            },
        )
        .detach_and_log_err(cx);

        cx.activate(true);
    });
}
