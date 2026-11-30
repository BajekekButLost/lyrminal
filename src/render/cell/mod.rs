pub mod layout;

use std::collections::HashMap;
use std::sync::Arc;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use self::layout::{Group, Layout, LayoutOptions, Row, RowKind, build, row_x};
use super::effects::{self, EdgeWord, bloom, spring};
use super::interlude::InterludeSpace;
use super::lineanim::{LineAnims, LineLook};
use super::scroll::{ScrollInput, Scroller};
use super::{FrameInfo, FrameInput, Hit, LinkSpan};
use crate::anim::{Rgb, lerp};
use crate::config::{Alignment, Background, ClickSeek, VisualStyle};
use crate::lyrics::process::{self, ItemKind, Prepared, State};
use crate::lyrics::{SyncKind, VocalGroup};

const BLOOM_FADE_COLS: f64 = 2.0;

#[derive(Default)]
pub struct CellRenderer {
    layout: Option<(usize, LayoutOptions, Arc<Layout>)>,
    scroller: Scroller,
    anims: LineAnims,
    space: InterludeSpace,
    prepared_id: usize,
}

#[derive(Clone, Copy)]
struct Ink {
    alpha: f32,
    glow: f32,
    bold: bool,
    italic: bool,
    underline: bool,
}

impl Ink {
    fn new(alpha: f32) -> Self {
        Self {
            alpha,
            glow: 0.0,
            bold: false,
            italic: false,
            underline: false,
        }
    }
}

fn group_of<'a>(prepared: &'a Prepared, line: usize, group: Group) -> Option<&'a VocalGroup> {
    let l = prepared.lyrics.lines.get(line)?;
    match group {
        Group::Lead => Some(&l.lead),
        Group::Bg(i) => l.background.get(i),
    }
}

fn row_edge_words(row: &Row, group: &VocalGroup) -> Vec<EdgeWord> {
    let mut words: Vec<EdgeWord> = Vec::new();
    let mut current: Option<(usize, EdgeWord)> = None;
    for g in row.glyphs.iter().filter(|g| !g.space) {
        let s = &group.syllables[g.syl.min(group.syllables.len() - 1)];
        match current.as_mut() {
            Some((w, ew)) if *w == g.word => {
                ew.w = (g.col + g.width) as f64 - ew.x;
                ew.start = ew.start.min(s.start);
                ew.end = ew.end.max(s.end);
                ew.letters += 1;
            }
            _ => {
                if let Some((_, ew)) = current.take() {
                    words.push(ew);
                }
                current = Some((
                    g.word,
                    EdgeWord {
                        x: g.col as f64,
                        w: g.width as f64,
                        start: s.start,
                        end: s.end,
                        letters: 1,
                    },
                ));
            }
        }
    }
    if let Some((_, ew)) = current {
        words.push(ew);
    }
    words
}

struct WordTiming {
    start: f64,
    end: f64,
    letters: usize,
    emphasized: bool,
}

fn word_timings(group: &VocalGroup, background: bool) -> HashMap<usize, WordTiming> {
    process::words(group)
        .into_iter()
        .enumerate()
        .map(|(i, w)| {
            let emphasized = process::bloom_emphasis(group, &w, background);
            (
                i,
                WordTiming {
                    start: w.start,
                    end: w.end,
                    letters: w.letters,
                    emphasized,
                },
            )
        })
        .collect()
}

impl CellRenderer {
    pub fn reset(&mut self) {
        self.layout = None;
        self.scroller.reset();
        self.anims.reset();
        self.space.reset();
    }

    pub fn is_animating(&self) -> bool {
        self.scroller.is_animating() || self.space.is_animating()
    }

    fn layout_for(&mut self, prepared: &Prepared, prepared_id: usize, opts: LayoutOptions) -> Arc<Layout> {
        if prepared_id != self.prepared_id {
            self.prepared_id = prepared_id;
            self.scroller.reset();
            self.space.reset();
        }
        if let Some((id, o, l)) = &self.layout
            && *id == prepared_id
            && *o == opts
        {
            return l.clone();
        }
        let l = Arc::new(build(prepared, opts));
        self.layout = Some((prepared_id, opts, l.clone()));
        l
    }

    pub fn render(&mut self, input: &FrameInput, prepared_id: usize, area: Rect, buf: &mut Buffer) -> FrameInfo {
        let mut info = FrameInfo::default();
        if area.width < 8 || area.height < 3 {
            return info;
        }
        let margin = (area.width / 12).clamp(2, 8);
        let content_w = area.width.saturating_sub(margin * 2).min(100);
        let x0 = area.x + (area.width - content_w) / 2;
        let opts = LayoutOptions {
            width: content_w,
            romanization: input.lyrics.romanization,
            translation: input.lyrics.translation,
            background: input.lyrics.background_vocals,
            gap: input.appearance.line_gap,
            center: input.appearance.alignment == Alignment::Center,
            header: input.appearance.show_header,
        };
        let layout = self.layout_for(input.prepared, prepared_id, opts);
        let prepared = input.prepared;
        let kind = prepared.lyrics.kind;
        let style = input.style();
        let t = if style == VisualStyle::Bloom { input.t - bloom::CLOCK_LAG } else { input.t };
        let anchor = (area.height as f64 * 0.4).floor();
        let (target, silence) = input.scroll_target(t);
        let mut spacing = self.space.settle(
            prepared,
            &layout.item_tops,
            layout.items_end,
            t,
            target,
            input.wall,
            input.lyrics.reserve_interlude_space,
        );
        let auto_desired = if kind == SyncKind::Static {
            let extent = layout.blocks.iter().rev().find(|b| !b.rows.is_empty()).map(|b| b.top + b.rows.len()).unwrap_or(0);
            input.unsynced_offset(extent as f64, layout.total as f64, area.height as f64, 1.0)
        } else {
            spacing.tops.get(target).copied().unwrap_or(0.0) - anchor
        };
        let manual = input.follow.manual;
        let desired = if manual { input.follow.offset } else { auto_desired };
        self.scroller.update(ScrollInput {
            now: input.wall,
            dt: input.dt,
            desired,
            target,
            tops: &spacing.tops,
            mode: input.scroll_mode(),
            silence,
            viewport: area.height as f64,
            manual,
            speed: input.scroll.speed,
        });
        if self.scroller.jumped() {
            self.space.snap();
        }
        self.space.show(&mut spacing, input.wall);
        let base = self.scroller.base();
        info.base = if manual { input.follow.offset } else { auto_desired };
        info.total = layout.total as f64 - spacing.hidden_total();
        info.viewport = area.height as f64;

        let cursor_item = if input.follow.manual {
            let probe = base + anchor;
            spacing
                .tops
                .iter()
                .enumerate()
                .filter(|(i, _)| spacing.is_open(*i))
                .min_by(|a, b| {
                    (a.1 - probe)
                        .abs()
                        .partial_cmp(&(b.1 - probe).abs())
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(i, _)| i)
        } else {
            None
        };
        info.cursor_item = cursor_item;

        let all_sung = prepared.all_sung(t);
        let mut timing_cache: HashMap<(usize, Group), HashMap<usize, WordTiming>> = HashMap::new();
        let mut any_active = false;
        self.anims.begin_frame();

        let mut last_item = None;
        for block in &layout.blocks {
            last_item = block.item.or(last_item);
            let item_offset = last_item.map(|i| self.scroller.item_offset(i, input.wall)).unwrap_or(0.0);
            let shift = spacing.shift(block.item.unwrap_or(usize::MAX));
            let block_y = block.top as f64 - shift - base + item_offset;
            if block_y > area.height as f64 + 1.0 || block_y + (block.rows.len() as f64) < -1.0 {
                continue;
            }
            let item = block.item.and_then(|i| prepared.items.get(i).map(|it| (i, *it)));
            let item_state = item
                .map(|(_, it)| {
                    if kind == SyncKind::Static {
                        State::Active
                    } else {
                        process::state(t, it.start, it.end)
                    }
                })
                .unwrap_or(State::NotSung);
            if item_state == State::Active && kind != SyncKind::Static {
                any_active = true;
            }
            let distance = item.map(|(i, _)| i.abs_diff(target)).unwrap_or(0);
            let depth_target = if input.appearance.depth_dimming && !manual && item_state != State::Active && kind != SyncKind::Static {
                1.0 - 0.09 * distance.min(5) as f64
            } else {
                1.0
            };
            let active_target = if kind == SyncKind::Static || item_state == State::Active { 1.0 } else { 0.0 };
            let look = match item {
                Some((i, _)) => self.anims.step(i, active_target, depth_target, input.dt),
                None => LineLook {
                    active: active_target,
                    depth: depth_target,
                    settled: true,
                },
            };
            if !look.settled {
                any_active = true;
            }
            let depth = look.depth as f32;
            let active_amount = look.active as f32;
            let rest_state = if item_state == State::Active { State::NotSung } else { item_state };
            let fade = if input.appearance.fade_previous && !manual {
                match item {
                    Some((i, it)) if item_state == State::Sung && i < target => {
                        1.0 - ((t - it.end) / 0.4).clamp(0.0, 1.0) as f32
                    }
                    _ => 1.0,
                }
            } else {
                1.0
            };

            for (ri, row) in block.rows.iter().enumerate() {
                let y = (block_y + ri as f64).round();
                if y < 0.0 || y >= area.height as f64 {
                    continue;
                }
                let sy = area.y + y as u16;
                let bg = if input.theme.paint != Background::None {
                    Some(input.theme.bg_at(sy, input.screen_height))
                } else {
                    None
                };
                let base_bg = bg.unwrap_or(input.theme.base);
                let rx = x0 + row_x(row, content_w);

                if row.kind == RowKind::Interlude {
                    if let Some((_, it)) = item
                        && item_state == State::Active
                        && let ItemKind::Interlude { start, end } = it.kind
                    {
                        let dots = if style == VisualStyle::Bloom {
                            effects::bloom_dots(t, start, end)
                        } else {
                            effects::spring_dots(t, start, end)
                        };
                        for (di, d) in dots.iter().enumerate() {
                            let symbol = if d.scale < 0.6 {
                                if d.opacity < 0.05 { " " } else { "·" }
                            } else if d.scale < 0.88 {
                                "·"
                            } else if d.scale < 1.08 {
                                "•"
                            } else {
                                "●"
                            };
                            let alpha = if style == VisualStyle::Bloom {
                                d.opacity as f32
                            } else {
                                (d.opacity * (0.55 + 0.4 * d.fill)) as f32
                            };
                            let mut ink = Ink::new(alpha);
                            if input.appearance.glow {
                                ink.glow = d.glow as f32 * 0.6;
                            }
                            let x = rx + di as u16 * 2;
                            put(buf, x, sy, symbol, ink, input, base_bg, bg);
                        }
                    }
                    continue;
                }

                let line_idx = match item.map(|(_, it)| it.kind) {
                    Some(ItemKind::Line(li)) => Some(li),
                    _ => None,
                };
                let link_row = matches!(row.kind, RowKind::Credit { .. }) && !row.links.is_empty();
                let mut link_text = vec![String::new(); row.links.len()];
                let mut link_ink: Vec<Option<Ink>> = vec![None; row.links.len()];

                let bloom_edge = if style == VisualStyle::Bloom
                    && active_amount > 0.0
                    && kind == SyncKind::Syllable
                    && let (Some(li), RowKind::Lyric(g) | RowKind::Roman { group: g, timed: true }) = (line_idx, &row.kind)
                    && let Some(group) = group_of(prepared, li, *g)
                {
                    Some(effects::bloom_row_edge(&row_edge_words(row, group), t, BLOOM_FADE_COLS))
                } else {
                    None
                };

                for glyph in &row.glyphs {
                    let mut ink_for = |state: State| {
                        Self::glyph_ink(
                            input,
                            prepared,
                            &mut timing_cache,
                            row,
                            glyph,
                            line_idx,
                            item,
                            state,
                            t,
                            bloom_edge,
                            all_sung,
                        )
                    };
                    let mut ink = if active_amount >= 1.0 {
                        ink_for(State::Active)
                    } else if active_amount <= 0.0 {
                        ink_for(rest_state)
                    } else {
                        let lit = ink_for(State::Active);
                        let rest = ink_for(rest_state);
                        Ink {
                            alpha: rest.alpha + (lit.alpha - rest.alpha) * active_amount,
                            glow: lit.glow * active_amount,
                            bold: false,
                            italic: lit.italic || rest.italic,
                            underline: lit.underline || rest.underline,
                        }
                    };
                    ink.alpha *= depth * fade;
                    let x = rx + glyph.col;
                    if x >= area.x + area.width {
                        continue;
                    }
                    if link_row && let Some(li) = row.link_at(glyph.col) {
                        link_text[li].push_str(&glyph.text);
                        ink.underline = true;
                        link_ink[li].get_or_insert(ink);
                    }
                    put(buf, x, sy, &glyph.text, ink, input, base_bg, bg);
                }
                if input.scroll.click_seek != ClickSeek::Off
                    && kind != SyncKind::Static
                    && let (Some(li), Some((_, it))) = (line_idx, item)
                    && !row.glyphs.is_empty()
                {
                    let group_ref = match &row.kind {
                        RowKind::Lyric(g) | RowKind::Roman { group: g, timed: true } => Some(*g),
                        _ => None,
                    };
                    let group = group_ref.and_then(|g| group_of(prepared, li, g));
                    match group {
                        Some(group) if input.scroll.click_seek == ClickSeek::Words && kind == SyncKind::Syllable => {
                            let mut current: Option<(usize, u16, u16, f64)> = None;
                            for g in row.glyphs.iter().filter(|g| !g.space) {
                                let start = group.syllables.get(g.syl).map(|s| s.start).unwrap_or(it.start);
                                match current.as_mut() {
                                    Some((w, _, x1, _)) if *w == g.word => *x1 = rx + g.col + g.width,
                                    _ => {
                                        if let Some((_, x0, x1, time)) = current.take() {
                                            info.hits.push(Hit { y: sy, x0, x1, time });
                                        }
                                        current = Some((g.word, rx + g.col, rx + g.col + g.width, start));
                                    }
                                }
                            }
                            if let Some((_, x0, x1, time)) = current {
                                info.hits.push(Hit { y: sy, x0, x1, time });
                            }
                        }
                        _ => info.hits.push(Hit {
                            y: sy,
                            x0: rx,
                            x1: rx + row.width,
                            time: it.start,
                        }),
                    }
                }
                for ((link, text), ink) in row.links.iter().zip(link_text).zip(link_ink) {
                    let Some(ink) = ink else { continue };
                    let fg = shade(ink, input, base_bg);
                    info.links.push(LinkSpan {
                        x: rx + link.start,
                        y: sy,
                        text,
                        url: link.url.clone(),
                        fg,
                        bg,
                        bold: ink.bold,
                    });
                }
            }

            if input.show_cursor
                && cursor_item.is_some()
                && cursor_item == block.item
            {
                let y = block_y.round();
                if y >= 0.0 && y < area.height as f64 {
                    let sy = area.y + y as u16;
                    let bg = (input.theme.paint != Background::None).then(|| input.theme.bg_at(sy, input.screen_height));
                    let mut ink = Ink::new(1.0);
                    ink.glow = 1.0;
                    put(buf, x0.saturating_sub(2), sy, "▌", ink, input, bg.unwrap_or(input.theme.base), bg);
                }
            }
        }
        info.animating = any_active || self.scroller.is_animating() || self.space.is_animating();
        info
    }

    #[allow(clippy::too_many_arguments)]
    fn glyph_ink(
        input: &FrameInput,
        prepared: &Prepared,
        timing_cache: &mut HashMap<(usize, Group), HashMap<usize, WordTiming>>,
        row: &Row,
        glyph: &layout::Glyph,
        line_idx: Option<usize>,
        item: Option<(usize, process::Item)>,
        item_state: State,
        t: f64,
        bloom_edge: Option<f64>,
        all_sung: bool,
    ) -> Ink {
        let style = input.style();
        let kind = prepared.lyrics.kind;
        let contrast = input.appearance.contrast;
        let finish = |mut ink: Ink| {
            ink.alpha = (ink.alpha * contrast).clamp(0.0, 1.0);
            ink
        };
        match &row.kind {
            RowKind::Credit { emphasis } => {
                let a = if all_sung { 0.8 } else { 0.5 };
                let mut ink = Ink::new(if *emphasis { a } else { a * 0.8 });
                ink.bold = *emphasis && row.link_at(glyph.col).is_some();
                return finish(ink);
            }
            RowKind::Notice => return finish(Ink::new(0.7)),
            RowKind::Translation | RowKind::Roman { timed: false, .. } => {
                let a = match (kind, item_state) {
                    (SyncKind::Static, _) => 0.6,
                    (_, State::Active) => 0.62,
                    (_, State::Sung) => 0.32,
                    _ => 0.26,
                };
                let mut ink = Ink::new(a);
                ink.italic = true;
                return finish(ink);
            }
            RowKind::Interlude => return Ink::new(0.0),
            _ => {}
        }
        let (group_ref, roman) = match &row.kind {
            RowKind::Lyric(g) => (*g, false),
            RowKind::Roman { group, .. } => (*group, true),
            _ => (Group::Lead, false),
        };
        let background = matches!(group_ref, Group::Bg(_))
            || line_idx.is_some_and(|li| prepared.lyrics.lines.get(li).is_some_and(|l| l.background_only));
        let scale_for = |a: f32| if roman { a * 0.82 } else { a };
        let mut ink = Ink::new(0.0);
        ink.italic = background || roman;

        if kind == SyncKind::Static {
            ink.alpha = scale_for(0.9);
            return finish(ink);
        }
        let Some(li) = line_idx else { return finish(Ink::new(0.4)) };
        let Some(group) = group_of(prepared, li, group_ref) else { return finish(Ink::new(0.4)) };
        let (_, it) = item.unwrap();

        match style {
            VisualStyle::Spring => {
                let (unlit, lit) = if background {
                    (spring::BG_UNLIT, spring::BG_LIT)
                } else {
                    (spring::ACTIVE_UNLIT, spring::ACTIVE_LIT)
                };
                match item_state {
                    State::NotSung => ink.alpha = if background { spring::NOT_SUNG * spring::BG_REST } else { spring::NOT_SUNG },
                    State::Sung => ink.alpha = if background { spring::SUNG * spring::BG_REST } else { spring::SUNG },
                    State::Active => {
                        if kind == SyncKind::Line {
                            let p = process::progress(t, it.start, prepared.lyrics.lines[li].end);
                            ink.alpha = lerp(spring::LINE_UNLIT as f64, lit as f64, p) as f32;
                            if input.appearance.glow {
                                ink.glow = (effects::SPLINES.line_glow.at(p) * 0.45) as f32;
                            }
                        } else {
                            let s = &group.syllables[glyph.syl.min(group.syllables.len() - 1)];
                            let emphasized = input.appearance.emphasis && !roman && process::spring_emphasis(s);
                            if emphasized {
                                let n = glyph.syl_len.max(1);
                                let (ws, we) = effects::spring_letter_window(s.start, s.end, n, glyph.index_in_syl);
                                let fill = effects::spring_letter_fill(t, ws, we);
                                ink.alpha = lerp(unlit as f64, lit as f64, fill) as f32;
                                if input.appearance.glow {
                                    if t >= s.start && t < s.end {
                                        let span = (s.end - spring::LETTER_TAIL - s.start).max(0.01) / n as f64;
                                        let active = (((t - s.start) / span).floor() as usize).min(n - 1);
                                        let (as_, ae) = effects::spring_letter_window(s.start, s.end, n, active);
                                        let p_active = process::progress(t, as_, ae);
                                        let d = active.abs_diff(glyph.index_in_syl) as f64;
                                        ink.glow = (effects::glow(p_active) * effects::neighbour_glow(d)) as f32;
                                    } else if t >= s.end {
                                        ink.glow = 0.25;
                                    }
                                }
                            } else if t < s.start {
                                ink.alpha = unlit;
                            } else if t >= s.end {
                                ink.alpha = lit;
                            } else {
                                let p = process::progress(t, s.start, s.end);
                                let x = (glyph.index_in_syl as f64 + 0.5) / glyph.syl_len.max(1) as f64;
                                ink.alpha = lerp(unlit as f64, lit as f64, effects::spring_fill(p, x)) as f32;
                                if input.appearance.glow {
                                    ink.glow = (effects::glow(p) * 0.4) as f32;
                                }
                            }
                        }
                    }
                }
            }
            VisualStyle::Bloom => {
                let lit_tone = if background { bloom::BG_LIT } else { bloom::LIT };
                let unlit = if background { bloom::BG_UNLIT } else { bloom::UNLIT };
                match item_state {
                    State::NotSung => ink.alpha = unlit,
                    State::Sung => {
                        let since = t - prepared.lyrics.lines[li].full_end();
                        ink.alpha = lerp(lit_tone as f64, unlit as f64, effects::bloom_sung_dim(since)) as f32;
                    }
                    State::Active => {
                        if kind == SyncKind::Line {
                            let line = &prepared.lyrics.lines[li];
                            let tone = effects::bloom_line_tone(t, line.start, line.end);
                            ink.alpha = lerp(unlit as f64, lit_tone as f64, tone) as f32;
                        } else {
                            let lit = match bloom_edge {
                                Some(edge) => {
                                    effects::bloom_edge_lit(edge, glyph.col as f64 + glyph.width as f64 / 2.0, BLOOM_FADE_COLS)
                                }
                                None => {
                                    let s = &group.syllables[glyph.syl.min(group.syllables.len() - 1)];
                                    if t >= s.end { 1.0 } else { 0.0 }
                                }
                            };
                            ink.alpha = lerp(unlit as f64, lit_tone as f64, lit) as f32;
                            if input.appearance.emphasis && input.appearance.glow && !roman && !glyph.space {
                                let timings = timing_cache
                                    .entry((li, group_ref))
                                    .or_insert_with(|| word_timings(group, background));
                                if let Some(w) = timings.get(&glyph.word)
                                    && w.emphasized
                                    && t >= w.start
                                {
                                    let amount = effects::bloom_flame(t - w.start, w.end - w.start, w.letters, glyph.letter);
                                    ink.glow = (amount * 0.75 * lit.max(0.4)) as f32;
                                }
                            }
                        }
                    }
                }
            }
        }
        ink.alpha = scale_for(ink.alpha);
        finish(ink)
    }
}

fn shade(ink: Ink, input: &FrameInput, base_bg: Rgb) -> Rgb {
    let fg = base_bg.mix(input.theme.text, ink.alpha);
    if ink.glow > 0.0 {
        let glow_color = input.theme.accent.mix(Rgb::WHITE, 0.45);
        fg.mix(glow_color, ink.glow * 0.55)
    } else {
        fg
    }
}

#[allow(clippy::too_many_arguments)]
fn put(buf: &mut Buffer, x: u16, y: u16, symbol: &str, ink: Ink, input: &FrameInput, base_bg: Rgb, bg: Option<Rgb>) {
    let area = buf.area;
    if x < area.x || x >= area.x + area.width || y < area.y || y >= area.y + area.height {
        return;
    }
    let fg = shade(ink, input, base_bg);
    let mut style = Style::default().fg(fg.to_color());
    if let Some(bg) = bg {
        style = style.bg(bg.to_color());
    }
    let mut m = Modifier::empty();
    if ink.bold {
        m |= Modifier::BOLD;
    }
    if ink.italic {
        m |= Modifier::ITALIC;
    }
    if ink.underline {
        m |= Modifier::UNDERLINED;
    }
    style = style.add_modifier(m);
    buf.set_string(x, y, symbol, style);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppearanceConfig, LyricsConfig, ScrollConfig};
    use crate::lyrics::Credits;
    use crate::lyrics::process::{PrepareOptions, prepare};
    use crate::render::Follow;
    use crate::theme::Theme;

    #[test]
    fn a_single_unsynced_line_keeps_its_top_margin() {
        let credits = Credits {
            provider: crate::providers::lrcmux::NAME.into(),
            ..Default::default()
        };
        let lyrics = crate::lyrics::formats::plain("only line", credits).unwrap();
        let prepared = prepare(&lyrics, PrepareOptions { interludes: false, interlude_threshold: 3.0, extend_lines: false, join_split_words: false, fix_background: false });
        let appearance = AppearanceConfig::default();
        let theme = Theme::build(&appearance, None, None);
        let lyrics_cfg = LyricsConfig::default();
        let scroll_cfg = ScrollConfig::default();
        let follow = Follow::default();
        let area = Rect::new(0, 0, 40, 3);
        let mut buf = Buffer::empty(area);
        let input = FrameInput {
            prepared: &prepared,
            t: 50.0,
            length: 100.0,
            wall: 0.0,
            dt: 1.0 / 60.0,
            theme: &theme,
            appearance: &appearance,
            lyrics: &lyrics_cfg,
            scroll: &scroll_cfg,
            follow: &follow,
            screen_height: 3,
            show_cursor: false,
        };
        let info = CellRenderer::default().render(&input, 1, area, &mut buf);
        assert_eq!(info.base, -1.0);
    }
}
