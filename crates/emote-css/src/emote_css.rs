// SPDX-License-Identifier: MIT
//! `DggEmoteCss` itself: the parsed stylesheet and `resolve()`.

use std::collections::{BTreeMap, HashMap};

use crate::compute::compute_style;
use crate::layers::apply_image_layers;
use crate::lex::{
    for_each_block, parse_declarations, parse_number, split_top_level, strip_comments, to_lower,
    trim,
};
use crate::matching::{DggEmoteContext, build_dom, match_chain};
use crate::props::{
    Keyframes, MAX_GLOW_MARGIN, MAX_POSE_MARGIN, Props, finalize_animation_shorthand, resolve_vars,
    set_property,
};
use crate::pseudo::apply_pseudo_elements;
use crate::selector::{KeyframeStop, Rule, analyse_selector};
use crate::sprite::{Margins, Point, Size, drop_shadow_reach, overlay_reach, pose_reach};
use crate::style::DggEmoteStyle;

/// Counts of what [`DggEmoteCss::parse`] made of a stylesheet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Rules (selectors, really) that can be evaluated.
    pub rules: usize,
    /// `:hover` rules. Understood, but nothing is drawn on hover.
    pub hover_rules: usize,
    /// Rules with a selector that isn't supported.
    pub unsupported_rules: usize,
    /// `@keyframes` blocks.
    pub keyframes: usize,
    /// Emotes with at least one rule.
    pub emotes: usize,
}

/// The part of DGG's `emotes.css` that decides what an emote looks like: which part of its image
/// is shown, how big, in which animation, for whom.
///
/// Immutable after [`parse`](Self::parse), so it can be shared between threads.
#[derive(Debug, Clone, Default)]
pub struct DggEmoteCss {
    rules: HashMap<String, Vec<Rule>>,
    keyframes: Keyframes,
    unsupported: BTreeMap<String, usize>,
    stats: Stats,
}

/// Returns the name of a supported keyframes at-rule. At-keyword matching is ASCII
/// case-insensitive, but the animation name itself retains its original spelling.
fn keyframes_name(prelude: &str) -> Option<String> {
    let lower = prelude.to_ascii_lowercase();
    let keyword_len = if lower.starts_with("@-webkit-keyframes") {
        "@-webkit-keyframes".len()
    } else if lower.starts_with("@keyframes") {
        "@keyframes".len()
    } else {
        return None;
    };
    let rest = prelude.get(keyword_len..)?;
    if !rest
        .as_bytes()
        .first()
        .is_some_and(|byte| crate::lex::is_space(*byte))
    {
        return None;
    }
    let fields = crate::text::split_space(rest);
    (fields.len() == 1 && !fields[0].is_empty()).then(|| fields[0].to_owned())
}

impl DggEmoteCss {
    /// An empty stylesheet: every emote resolves to an invalid style.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Never fails: what isn't understood is skipped (and counted).
    #[must_use]
    pub fn parse(css: &str) -> Self {
        let mut out = Self::default();
        let text = strip_comments(css);
        let mut order: i32 = 0;

        for_each_block(&text, |prelude, body| {
            if let Some(name) = keyframes_name(prelude) {
                let mut stops: Vec<KeyframeStop> = Vec::new();
                for_each_block(body, |selector, stop_body| {
                    let decls = parse_declarations(stop_body);
                    for part in split_top_level(selector, b',') {
                        let key = to_lower(trim(&part));
                        let percent = if key == "from" {
                            0.0
                        } else if key == "to" {
                            100.0
                        } else if let Some(number) = key.strip_suffix('%') {
                            match parse_number(number) {
                                Some(n) if (0.0..=100.0).contains(&n) => n,
                                _ => continue,
                            }
                        } else {
                            continue;
                        };
                        stops.push(KeyframeStop {
                            percent,
                            decls: decls.clone(),
                        });
                    }
                });
                out.keyframes.insert(name, stops);
                return;
            }

            if prelude.starts_with('@') {
                // @supports, @media, ... aren't looked into
                *out.unsupported.entry("at-rule".to_owned()).or_insert(0) += 1;
                out.stats.unsupported_rules += 1;
                return;
            }

            let decls = parse_declarations(body);
            for selector in split_top_level(prelude, b',') {
                let analysis = analyse_selector(trim(&selector));
                if !analysis.rejected.is_empty() {
                    *out.unsupported.entry(analysis.rejected).or_insert(0) += 1;
                    out.stats.unsupported_rules += 1;
                    continue;
                }
                if analysis.hover {
                    out.stats.hover_rules += 1;
                    continue;
                }

                order += 1;
                let rule = Rule {
                    parts: analysis.parts,
                    specificity: analysis.specificity,
                    order,
                    depends_on_context: analysis.depends_on_context,
                    pseudo: analysis.pseudo,
                    decls: decls.clone(),
                };
                out.rules.entry(analysis.emote).or_default().push(rule);
                out.stats.rules += 1;
            }
        });

        out.stats.keyframes = out.keyframes.len();
        out.stats.emotes = out.rules.len();
        out
    }

    /// Whether there are no rules.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// What was parsed.
    #[must_use]
    pub const fn stats(&self) -> &Stats {
        &self.stats
    }

    /// "reason: count" for every kind of selector that was skipped, most common first. For debug
    /// logs.
    #[must_use]
    pub fn describe_unsupported(&self) -> Vec<String> {
        let mut sorted: Vec<(&String, &usize)> = self.unsupported.iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(a.1)); // stable
        sorted
            .into_iter()
            .map(|(reason, count)| format!("{reason}: {count}"))
            .collect()
    }

    /// Whether the stylesheet has a rule for the emote.
    #[must_use]
    pub fn has_emote(&self, emote: &str) -> bool {
        self.rules.contains_key(emote)
    }

    /// Whether some rule of the emote can give a different result for different users or
    /// messages. If not, `resolve()` gives the same style for every context, and it only needs to
    /// be evaluated once.
    #[must_use]
    pub fn depends_on_context(&self, emote: &str) -> bool {
        self.rules
            .get(emote)
            .is_some_and(|rules| rules.iter().any(|rule| rule.depends_on_context))
    }

    /// Evaluates the stylesheet for one emote. `sheet_size` is the size of the emote's image
    /// (from the manifest), which `background-position` keywords and percentages are relative to;
    /// pass an empty size if it's not known.
    #[must_use]
    pub fn resolve(
        &self,
        emote: &str,
        context: &DggEmoteContext,
        sheet_size: Size,
    ) -> DggEmoteStyle {
        let Some(rules) = self.rules.get(emote) else {
            return DggEmoteStyle::default();
        };

        let dom = build_dom(emote, context);
        let mut matched: Vec<&Rule> = rules
            .iter()
            .filter(|rule| {
                !rule.parts.is_empty()
                    && match_chain(&rule.parts, rule.parts.len() - 1, &dom, dom.emote)
            })
            .collect();
        if matched.is_empty() {
            return DggEmoteStyle::default();
        }

        // The cascade: higher specificity wins, later rules win ties, and `!important` beats
        // both.
        matched.sort_by(|a, b| {
            a.specificity
                .cmp(&b.specificity)
                .then(a.order.cmp(&b.order))
        });

        let mut props = Props::new();
        for important in [false, true] {
            for rule in &matched {
                if rule.pseudo != 0 {
                    continue;
                }
                for decl in &rule.decls {
                    if decl.important == important {
                        set_property(&mut props, &decl.name, &decl.value);
                    }
                }
            }
        }

        // Custom properties are resolved at computed-value time, after every declaration has
        // participated in the cascade, regardless of declaration order.
        finalize_animation_shorthand(&mut props);

        // `::before` and `::after`: their own properties, but custom properties are inherited
        // (NoTears' `--t-NoTears` is set on the emote and used by its `::before`)
        let mut pseudo_props: [Props; 2] = [Props::new(), Props::new()];
        let mut has_pseudo = [false, false];
        for important in [false, true] {
            for rule in &matched {
                if rule.pseudo == 0 {
                    continue;
                }
                let index = usize::from(rule.pseudo) - 1;
                if index > 1 {
                    continue;
                }
                if !has_pseudo[index] {
                    has_pseudo[index] = true;
                    for (key, value) in &props {
                        if key.starts_with("--") {
                            pseudo_props[index].insert(key.clone(), value.clone());
                        }
                    }
                }
                for decl in &rule.decls {
                    if decl.important == important {
                        set_property(&mut pseudo_props[index], &decl.name, &decl.value);
                    }
                }
            }
        }
        for pseudo in &mut pseudo_props {
            finalize_animation_shorthand(pseudo);
        }
        let before = has_pseudo[0].then_some(&pseudo_props[0]);
        let after = has_pseudo[1].then_some(&pseudo_props[1]);

        let mut style = compute_style(&props, &self.keyframes, sheet_size);
        // combo lines whose box is made of several copies of the image
        let layered = context.combo_message
            && style.valid
            && apply_image_layers(&props, before, after, sheet_size, &mut style);
        if !layered && style.valid && (has_pseudo[0] || has_pseudo[1]) {
            apply_pseudo_elements(&props, before, after, &self.keyframes, &mut style);
        }
        if style.valid && style.sprite.canvas_size.is_empty() {
            // room around the frame for the glow of a drop-shadow(), and for poses that move
            // the picture out of the emote's box (GIGARAP slides RapThis across GIGACHAD)
            let mut reach = drop_shadow_reach(&style.sprite.filters);
            for pose in &style.sprite.poses {
                reach = reach.max(drop_shadow_reach(&pose.filters));
            }
            reach = reach.max(drop_shadow_reach(&style.sprite.rest_pose.filters));
            let glow = reach.min(MAX_GLOW_MARGIN);
            // With no overflow declaration, keep pseudo-elements inside the emote frame.
            let clips = props
                .get("overflow")
                .and_then(|raw| resolve_vars(raw, &props))
                .map_or(true, |value| {
                    let value = value.trim();
                    value.eq_ignore_ascii_case("hidden") || value.eq_ignore_ascii_case("clip")
                });
            let poses = (!style.sprite.clip_to_frame).then(|| {
                style
                    .sprite
                    .poses
                    .iter()
                    .chain(std::iter::once(&style.sprite.rest_pose))
            });
            let overlays = (!clips).then(|| style.sprite.overlays.iter().flatten());
            let moved = poses
                .into_iter()
                .flatten()
                .map(|pose| pose_reach(pose, style.frame_size))
                .chain(
                    overlays
                        .into_iter()
                        .flatten()
                        .map(|overlay| overlay_reach(overlay, style.frame_size)),
                )
                .max()
                .unwrap_or(0);
            style.sprite.glow_margin = if moved > 0 {
                moved.saturating_add(glow).min(MAX_POSE_MARGIN)
            } else {
                glow
            };
        }
        if style.valid
            && style.sheet_overhang != Margins::default()
            && style.sprite.canvas_size.is_empty()
            && style.sprite.glow_margin == 0
            && !style.sprite.has_poses()
            && !style.sprite.has_overlays()
            && !style.sprite.has_image_layers()
            && style.sprite.offsets.len() > 1
        {
            // the frames are wider than the emote (YEEHAW rides across over the emote before it,
            // PARDNER shoots over the one after it): the part outside of the emote's box is drawn
            // too, the layout lets it reach over the neighbours
            let o = style.sheet_overhang;
            style.sprite.canvas_size =
                Size::new(style.frame_size.w + o.left + o.right, style.frame_size.h);
            style.sprite.canvas_image_pos = Point::new(o.left, 0);
            style.sprite.canvas_from_sheet = true;
        }
        style
    }
}
