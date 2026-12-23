/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::{
    App, AnyElement, Context, FontWeight, Hsla, IntoElement, Render, StatefulInteractiveElement as _,
    Window, div, prelude::*, px,
};

use jellyfin::{Item, Kind, Session};
use ui::{ActiveTheme as _, Artwork, Button, CoverPalette, Label, Skeleton, Text};

/// The room the design leaves around the page's columns, in pixels.
const PANEL_PAD: f32 = 32.0;
/// The room the hero leaves above itself, and the gap the sections leave between them.
const HERO_TOP: f32 = 28.0;
const SECTION_GAP: f32 = 26.0;
/// The room a section title leaves above its row.
const SECTION_HEAD: f32 = 12.0;
/// The gap the cards of one row leave between them.
const ROW_GAP: f32 = 16.0;
/// How far down the panel the wash reaches, the head the page's colours tint.
const WASH_HEIGHT: f32 = 360.0;
/// The share of each wash blob's colour that lays down, so the panel reads through it.
const WASH_ALPHA: f32 = 0.5;
/// The wide card the design gives the Continue watching row, and the poster of the row
/// below it.
const WIDE_WIDTH: f32 = 272.0;
const WIDE_HEIGHT: f32 = 153.0;
const POSTER_WIDTH: f32 = 150.0;
const POSTER_HEIGHT: f32 = 225.0;
/// The corner a piece of artwork takes, and the progress bar's height.
const ART_RADIUS: f32 = 8.0;
const PROGRESS_HEIGHT: f32 = 4.0;
/// The side the hero's round buttons stand at, and the gap the buttons leave between them.
const ROUND_BUTTON: f32 = 40.0;
const BUTTON_GAP: f32 = 10.0;
/// How many items each row reads from the server.
const RESUME_LIMIT: usize = 12;
const RECENT_LIMIT: usize = 12;
/// The edges the covers of each kind of card are asked at, past the size they are drawn so
/// a HiDPI window finds them ready, and the edge the hero's palette is sampled at.
const WIDE_EDGE: u32 = 640;
const POSTER_EDGE: u32 = 320;
const PALETTE_EDGE: u32 = 300;

/// What the home page has read so far: the rows on their way, the server's answer, or the
/// failure that stopped them.
enum Load {
    Loading,
    Failed(String),
    Ready {
        resume: Vec<Item>,
        recent: Vec<Item>,
    },
}

/// The first page after a sign-in: the hero of what the user left watching, the row it
/// continues from, and the newest items the library carries. The hero's controls and the
/// cards wait on playback and the detail pages; for now the page reads and lays out.
pub struct HomeView {
    session: Session,
    load: Load,
    /// The palette of the hero's cover, sampled once the rows are in and the cover has
    /// decoded small enough to read; its hues are the wash the panel's head wears.
    tint: Option<CoverPalette>,
}

impl HomeView {
    pub fn new(session: Session, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            session,
            load: Load::Loading,
            tint: None,
        };
        this.fetch(cx);
        return this;
    }

    /// Asks the server for both rows on a task of its own, so the page keeps drawing while
    /// the network answers, and samples the hero's palette once they are in.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.load = Load::Loading;
        self.tint = None;
        let session = self.session.clone();
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let resume = jellyfin::resume(&session, RESUME_LIMIT);
                    let recent = jellyfin::recent(&session, RECENT_LIMIT);
                    return (resume, recent);
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.load = match (read.0, read.1) {
                    (Ok(resume), Ok(recent)) => {
                        this.sample_tint(cx);
                        Load::Ready { resume, recent }
                    }
                    (Err(err), _) | (_, Err(err)) => Load::Failed(err.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Samples the palette of the hero's cover, the colours the wash lays over the panel's
    /// head. A hero without a cover tints nothing.
    fn sample_tint(&self, cx: &mut Context<Self>) {
        let url = match &self.load {
            Load::Ready { resume, .. } => {
                resume.first().and_then(|item| jellyfin::cover(&self.session, item, PALETTE_EDGE))
            }
            _ => return,
        };
        let Some(url) = url else {
            return;
        };
        let palette = ui::palette(url, cx);
        cx.spawn(async move |this, cx| {
            let palette = palette.await;
            let _ = this.update(cx, |this, cx| {
                this.tint = Some(palette);
                cx.notify();
            });
        })
        .detach();
    }

    /// The wash over the panel's head: one blob per hue the hero's cover names, laid where
    /// the design lays them. None while the palette has not answered or names no hue.
    fn wash(&self) -> Option<AnyElement> {
        let palette = self.tint?;
        let mut wash = ui::Wash::new();
        let mut blobs = 0;
        if let Some(primary) = palette.primary {
            wash = wash.blob(Hsla { a: WASH_ALPHA, ..primary }, [0.15, 0.20], [0.40, 0.70]);
            blobs += 1;
        }
        if let Some(secondary) = palette.secondary {
            wash = wash.blob(Hsla { a: WASH_ALPHA, ..secondary }, [0.55, 0.], [0.45, 0.80]);
            blobs += 1;
        }
        if blobs == 0 {
            return None;
        }
        return Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(WASH_HEIGHT))
                .child(wash)
                .into_any_element(),
        );
    }

    /// The hero: the item playback left behind, named by what is left of it, its year, its
    /// first genre and its run, and the row of controls the design gives it. The controls
    /// wait on playback, favorites and the menu; for now they stand as the design lays
    /// them out and do nothing.
    // TODO: wire the hero's press to playback and favorites once those views exist.
    fn hero(&self, item: &Item, cx: &App) -> impl IntoElement {
        let theme = *cx.theme();
        let head = match item.remaining() {
            Some(left) => format!("Continue watching · {} left", ui::runtime(left)),
            None => "Continue watching".to_owned(),
        };
        let meta = [
            item.year.map(|year| year.to_string()),
            item.genres.first().cloned(),
            item.runtime.map(|run| ui::runtime(run).to_string()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<String>>()
        .join(" · ");
        return div()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .pt(px(HERO_TOP))
            .child(
                Label::new(head)
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Label::new(item.name.clone())
                    .heading("home-hero-title", 1)
                    .text_size(theme.text(Text::Display))
                    .font_weight(FontWeight::BOLD),
            )
            .when(!meta.is_empty(), |this| {
                return this.child(
                    Label::new(meta)
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                );
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(BUTTON_GAP))
                    .pt(px(8.))
                    .child(
                        Button::new("home-hero-resume")
                            .primary()
                            .icon("icons/play.svg")
                            .label("Resume"),
                    )
                    .child(Self::round("home-hero-favorite", "icons/heart.svg", "Add to favorites"))
                    .child(Self::round("home-hero-menu", "icons/ellipsis.svg", "More actions")),
            );
    }

    /// One of the hero's round buttons: an icon and a name for screen readers, and no press
    /// until the action behind it exists.
    fn round(id: &'static str, icon: &'static str, name: &'static str) -> Button {
        return Button::new(id)
            .ghost()
            .h(px(ROUND_BUTTON))
            .w(px(ROUND_BUTTON))
            .icon(icon)
            .name(name);
    }

    /// One section of the page: its title over its row, the room the design leaves between
    /// them.
    fn section(
        &self,
        title: &'static str,
        id: &'static str,
        row: impl IntoElement,
        cx: &App,
    ) -> impl IntoElement {
        let theme = *cx.theme();
        return div()
            .flex()
            .flex_col()
            .gap(px(SECTION_HEAD))
            .child(
                Label::new(title)
                    .heading(id, 2)
                    .text_size(theme.text(Text::Title))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(row);
    }

    /// The Continue watching row: the wide cards of what playback left behind, progress
    /// bars and captions and all.
    fn wide_row(&self, items: &[Item], cx: &App) -> impl IntoElement {
        return div()
            .flex()
            .gap(px(ROW_GAP))
            .id("home-resume-row")
            .overflow_x_scroll()
            .pb(px(4.))
            .children(items.iter().map(|item| self.wide_card(item, cx)));
    }

    /// One wide card: the artwork with its progress bar and its name over it, the name and
    /// the place the episode rests at below.
    fn wide_card(&self, item: &Item, cx: &App) -> impl IntoElement {
        let theme = *cx.theme();
        let cover = jellyfin::cover(&self.session, item, WIDE_EDGE);
        let caption = self.episode_caption(item);
        return div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(WIDE_WIDTH))
            .flex_none()
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(WIDE_WIDTH))
                    .h(px(WIDE_HEIGHT))
                    .child(
                        Artwork::new(cover)
                            .size(px(WIDE_WIDTH))
                            .wide(px(WIDE_HEIGHT))
                            .corner_radius(px(ART_RADIUS)),
                    )
                    .when_some(item.progress(), |this, share| {
                        return this.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(PROGRESS_HEIGHT))
                                .bg(Hsla::black().opacity(0.4))
                                .child(
                                    div()
                                        .h_full()
                                        .w(px(WIDE_WIDTH * share))
                                        .bg(theme.primary),
                                ),
                        );
                    })
                    .child(
                        div()
                            .absolute()
                            .left(px(10.))
                            .right(px(10.))
                            .bottom(px(10. + PROGRESS_HEIGHT))
                            .child(
                                Label::new(item.name.clone())
                                    .text_size(theme.text(Text::Label))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(gpui::white()),
                            ),
                    ),
            )
            .child(
                Label::new(item.name.clone())
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
            )
            .when(!caption.is_empty(), |this| {
                return this.child(
                    Label::new(caption)
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                );
            });
    }

    /// The Recently added row: the posters of the newest items the library carries.
    fn poster_row(&self, items: &[Item], cx: &App) -> impl IntoElement {
        return div()
            .flex()
            .gap(px(ROW_GAP))
            .id("home-recent-row")
            .overflow_x_scroll()
            .pb(px(4.))
            .children(items.iter().map(|item| self.poster_card(item, cx)));
    }

    /// One poster: the artwork over its name and the year or the seasons it is known by.
    fn poster_card(&self, item: &Item, cx: &App) -> impl IntoElement {
        let theme = *cx.theme();
        let cover = jellyfin::cover(&self.session, item, POSTER_EDGE);
        let caption = self.poster_caption(item);
        return div()
            .flex()
            .flex_col()
            .gap_2()
            .w(px(POSTER_WIDTH))
            .flex_none()
            .child(
                Artwork::new(cover)
                    .size(px(POSTER_WIDTH))
                    .wide(px(POSTER_HEIGHT))
                    .corner_radius(px(ART_RADIUS)),
            )
            .child(
                Label::new(item.name.clone())
                    .font_weight(FontWeight::MEDIUM)
                    .truncate(),
            )
            .when(!caption.is_empty(), |this| {
                return this.child(
                    Label::new(caption)
                        .text_size(theme.text(Text::Label))
                        .text_color(theme.muted_foreground),
                );
            });
    }

    /// The line under a wide card: where an episode sits in its series and what is left of
    /// it, or what is left of a movie alone.
    fn episode_caption(&self, item: &Item) -> String {
        let mut parts: Vec<String> = Vec::new();
        if item.kind == Kind::Episode {
            match (item.season, item.episode) {
                (Some(season), Some(episode)) => parts.push(format!("S{season} · E{episode}")),
                _ => {
                    if let Some(series) = &item.series {
                        parts.push(series.clone());
                    }
                }
            }
        }
        if let Some(left) = item.remaining() {
            parts.push(format!("{} left", ui::runtime(left)));
        }
        return parts.join(" · ");
    }

    /// The line under a poster: the seasons a series counts, else its year.
    fn poster_caption(&self, item: &Item) -> String {
        if item.kind == Kind::Series && item.children > 0 {
            let seasons = if item.children == 1 { "season" } else { "seasons" };
            return format!("{} {seasons}", item.children);
        }
        return match item.year {
            Some(year) => year.to_string(),
            None => String::new(),
        };
    }

    /// The page while the rows are on their way: the shape of the page in still covers.
    fn skeleton(&self) -> impl IntoElement {
        return div()
            .flex()
            .flex_col()
            .gap(px(SECTION_GAP))
            .pt(px(HERO_TOP))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(Skeleton::new().w(px(320.)).h(px(14.)))
                    .child(Skeleton::new().w(px(480.)).h(px(38.)))
                    .child(Skeleton::new().w(px(260.)).h(px(14.)))
                    .child(Skeleton::new().w(px(220.)).h(px(ROUND_BUTTON))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(ROW_GAP))
                    .children(
                        (0..3).map(|_| {
                            return Skeleton::new()
                                .w(px(WIDE_WIDTH))
                                .h(px(WIDE_HEIGHT))
                                .rounded(px(ART_RADIUS));
                        }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(ROW_GAP))
                    .children(
                        (0..5).map(|_| {
                            return Skeleton::new()
                                .w(px(POSTER_WIDTH))
                                .h(px(POSTER_HEIGHT))
                                .rounded(px(ART_RADIUS));
                        }),
                    ),
            );
    }

    /// The page the server's answer did not arrive: what went wrong, and the way to ask
    /// again.
    fn failed(&self, err: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *cx.theme();
        return div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(Label::new("The library could not be read.").vacant())
            .child(
                Label::new(err.to_owned())
                    .text_size(theme.text(Text::Label))
                    .text_color(theme.muted_foreground),
            )
            .child(
                Button::new("home-retry")
                    .ghost()
                    .label("Try again")
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.fetch(cx);
                    })),
            );
    }

    /// The page as it stands once the rows are in: the hero, the row it continues from and
    /// the newest items, or the quiet line of an empty library.
    fn ready(&self, resume: &[Item], recent: &[Item], cx: &App) -> AnyElement {
        let mut column = div().flex().flex_col().gap(px(SECTION_GAP));
        if let Some(hero) = resume.first() {
            column = column.child(self.hero(hero, cx));
        }
        if !resume.is_empty() {
            column = column.child(self.section("Continue watching", "home-continue", self.wide_row(resume, cx), cx));
        }
        if !recent.is_empty() {
            column = column.child(self.section("Recently added", "home-recent", self.poster_row(recent, cx), cx));
        }
        if resume.is_empty() && recent.is_empty() {
            column = column.child(Label::new("Your library is empty.").vacant());
        }
        return column.into_any_element();
    }
}

impl Render for HomeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.load {
            Load::Loading => self.skeleton().into_any_element(),
            Load::Failed(err) => self.failed(err, cx).into_any_element(),
            Load::Ready { resume, recent } => self.ready(resume, recent, cx),
        };
        return div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .children(self.wash())
            .child(
                div()
                    .size_full()
                    .id("home-scroll")
                    .overflow_y_scroll()
                    .px(px(PANEL_PAD))
                    .pb(px(PANEL_PAD))
                    .child(body),
            );
    }
}