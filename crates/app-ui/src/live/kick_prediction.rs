// SPDX-License-Identifier: MIT
//! The banner above a Kick chat with the running prediction (`KickPredictionWidget.cpp`), and the
//! button in the header that hides and shows it.

use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, FontWeight, div, px, relative, rgb, rgba};
use kick::prediction::{Prediction, State, countdown};

use super::{ChatWindow, PX_PER_POINT};

/// `outcomeColor`.
const COLORS: [u32; 5] = [0x38_7a_ff, 0xf5_00_9b, 0x00_b8_7a, 0xff_98_00, 0x91_46_ff];

/// The prediction of a channel.
#[derive(Default)]
pub(super) struct Shown {
    prediction: Option<Prediction>,
    /// The one that was closed, as far as it was: it comes back when it goes on.
    dismissed: Option<(String, State)>,
    /// The countdown that is on screen.
    left: Option<String>,
}

impl Shown {
    pub(super) fn set(&mut self, prediction: Prediction, now_ms: i64) {
        self.prediction = Some(prediction);
        self.tick(now_ms);
    }

    /// Whether the channel has one, on screen or not.
    pub(super) fn any(&self) -> bool {
        self.prediction.is_some()
    }

    pub(super) fn visible(&self) -> Option<&Prediction> {
        self.prediction.as_ref().filter(|prediction| {
            self.dismissed
                .as_ref()
                .is_none_or(|(id, state)| *id != prediction.id || *state != prediction.state)
        })
    }

    pub(super) fn toggle(&mut self) {
        self.dismissed = self
            .visible()
            .map(|prediction| (prediction.id.clone(), prediction.state));
    }

    /// Drops one that is over and moves the countdown on. Whether that changed something.
    pub(super) fn tick(&mut self, now_ms: i64) -> bool {
        let Some(prediction) = &self.prediction else {
            return false;
        };
        if prediction.expires_ms().is_some_and(|at| at <= now_ms) {
            self.prediction = None;
            self.left = None;
            return true;
        }
        let left = prediction
            .voting_ends_ms
            .filter(|&ends| prediction.state == State::Active && ends > now_ms)
            .map(|ends| countdown(ends - now_ms));
        let changed = left != self.left;
        self.left = left;
        changed
    }
}

impl ChatWindow {
    pub(super) fn toggle_prediction(&mut self, slug: &str, cx: &mut Context<Self>) {
        if let Some(shown) = self.kick.prediction_mut(slug) {
            shown.toggle();
            cx.notify();
        }
    }

    pub(super) fn prediction_banner(&self, slug: &str) -> Option<Div> {
        let shown = self.kick.prediction(slug)?;
        let prediction = shown.visible()?;
        let scale = self.appearance.scale;
        let points = |points: f32| px(points * PX_PER_POINT * scale);
        let text = self.color("messages.textColors.regular");
        let total = prediction.points();
        let over = prediction.state == State::Resolved;
        let bars = prediction.outcomes.iter().zip(COLORS.iter().cycle());
        let bars = bars.map(|(outcome, &color)| {
            let won = prediction.won(outcome);
            let dimmed = prediction.state == State::Cancelled || (over && !won);
            let alpha = match (dimmed, won) {
                (true, _) => 55,
                (false, true) => 190,
                (false, false) => 120,
            };
            let share = outcome.share(total) as f32;
            div()
                .relative()
                .h(px((22.0 * scale).trunc()))
                .flex()
                .items_center()
                .gap(px(6.0))
                .px(px(6.0))
                .rounded(px(3.0))
                .overflow_hidden()
                .bg(gpui::Rgba {
                    a: 28.0 / 255.0,
                    ..text
                })
                .text_size(points(9.5))
                .text_color(gpui::Rgba {
                    a: if dimmed { 140.0 / 255.0 } else { text.a },
                    ..text
                })
                .when(won, |bar| bar.font_weight(FontWeight::BOLD))
                .when(share > 0.0, |bar| {
                    bar.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(relative(share.min(1.0)))
                            .rounded(px(3.0))
                            .bg(rgba((color << 8) | alpha)),
                    )
                })
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(outcome.title.clone()),
                )
                .child(div().relative().flex_none().child(outcome.summary(total)))
        });
        let bars: Vec<Div> = bars.collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .px(px(8.0))
                .py(px(5.0))
                .border_t_1()
                .border_b_1()
                .border_color(self.color("splits.header.border"))
                .bg(self.color("splits.header.background"))
                .text_color(text)
                .child(
                    div()
                        .flex()
                        .gap(px(4.0))
                        .text_size(points(9.5))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(prediction.heading()),
                        )
                        .children(shown.left.as_ref().map(|left| {
                            div()
                                .flex_none()
                                .text_color(rgb(0xad_ad_b8))
                                .child(format!("locks in {left}"))
                        })),
                )
                .when(!prediction.title.is_empty(), |banner| {
                    let title = prediction.title.clone();
                    banner.child(div().text_size(points(11.0)).child(title))
                })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .pt(px(2.0))
                        .children(bars),
                ),
        )
    }

    /// The header's button, while the channel has a prediction.
    pub(super) fn prediction_button(
        &self,
        slug: &str,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let shown = self.kick.prediction(slug).filter(|shown| shown.any())?;
        let tint = if shown.visible().is_some() {
            self.color("accent")
        } else {
            self.icon_tint()
        };
        let icon = self
            .sized_icon_button(
                "toggle-prediction",
                "buttons/predictions.svg",
                "Toggle prediction",
                tint,
                18.0,
            )
            .p(self.scaled(2.0));
        let slug = slug.to_owned();
        Some(
            self.header_button("header-prediction", icon, (2.0, 2.0), 2.0)
                .debug_selector(|| "header-prediction".to_owned())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.toggle_prediction(&slug, cx);
                })),
        )
    }
}
