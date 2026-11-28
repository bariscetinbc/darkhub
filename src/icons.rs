// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! Small line icons drawn with shapes, so they look the same with any font.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Search,
    Gear,
    Pencil,
    Sidebar,
    Check,
    Bell,
    BellOff,
    More,
    Reload,
    Phone,
    Send,
    Palette,
    Download,
    Back,
    Warning,
    File,
    Up,
    Down,
    Users,
    Lock,
    Mic,
    Power,
    Bolt,
    Code,
    Keyboard,
    Info,
    Plus,
}

fn arc(c: Pos2, r: f32, a0: f32, a1: f32) -> Vec<Pos2> {
    let n = 24;
    (0..=n).map(|i| c + Vec2::angled(a0 + (a1 - a0) * i as f32 / n as f32) * r).collect()
}

/// Draws `icon` centred on `c`, fitting in a square of side `size`.
pub fn paint(p: &Painter, c: Pos2, icon: Icon, color: Color32, size: f32) {
    let u = size / 20.0; // design grid is 20x20
    let w = (1.7 * u).max(1.2);
    let s = Stroke::new(w, color);
    let at = |x: f32, y: f32| c + Vec2::new(x * u, y * u);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|(x, y)| at(*x, *y)).collect(), s));
    };
    match icon {
        Icon::Search => {
            p.circle_stroke(at(-1.5, -1.5), 5.5 * u, s);
            line(&[(2.5, 2.5), (7.0, 7.0)]);
        }
        Icon::Gear => {
            for k in 0..8 {
                let a = k as f32 * TAU / 8.0;
                p.line_segment([c + Vec2::angled(a) * 5.5 * u, c + Vec2::angled(a) * 8.5 * u], Stroke::new(w * 1.6, color));
            }
            p.circle_stroke(c, 6.0 * u, s);
            p.circle_stroke(c, 2.5 * u, s);
        }
        Icon::Pencil => {
            line(&[(-6.0, 6.0), (-6.0, 3.0), (4.0, -7.0), (7.0, -4.0), (-3.0, 6.0), (-6.0, 6.0)]);
            line(&[(1.5, -4.5), (4.5, -1.5)]);
        }
        Icon::Sidebar => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::new(16.0 * u, 14.0 * u)), CornerRadius::same((2.5 * u) as u8), s, StrokeKind::Middle);
            line(&[(-3.0, -7.0), (-3.0, 7.0)]);
        }
        Icon::Check => {
            line(&[(-7.0, 0.5), (-3.0, 4.5), (7.0, -5.5)]);
        }
        Icon::Bell | Icon::BellOff => {
            let mut pts = vec![at(-6.5, 4.0)];
            pts.extend(arc(at(0.0, -1.5), 5.5 * u, PI, TAU));
            pts.push(at(6.5, 4.0));
            pts.push(at(-6.5, 4.0));
            p.add(Shape::line(pts, s));
            line(&[(-2.0, 6.5), (2.0, 6.5)]);
            line(&[(0.0, -7.0), (0.0, -8.5)]);
            if icon == Icon::BellOff {
                line(&[(-8.0, -8.0), (8.0, 8.0)]);
            }
        }
        Icon::More => {
            for x in [-6.0, 0.0, 6.0] {
                p.circle_filled(at(x, 0.0), 1.8 * u, color);
            }
        }
        Icon::Reload => {
            p.add(Shape::line(arc(c, 6.5 * u, -PI * 0.35, PI * 1.45), s));
            let tip = c + Vec2::angled(-PI * 0.35) * 6.5 * u;
            p.add(Shape::line(vec![tip + Vec2::new(-4.0 * u, -1.0 * u), tip, tip + Vec2::new(0.5 * u, -4.0 * u)], s));
        }
        Icon::Phone => {
            line(&[(-6.0, -7.0), (-3.0, -7.0), (-1.5, -3.0), (-3.5, -1.5), (1.5, 3.5), (3.0, 1.5), (7.0, 3.0), (7.0, 6.0), (5.0, 7.5), (-7.5, -5.0), (-6.0, -7.0)]);
        }
        Icon::Send => {
            let pts = vec![at(-7.0, -7.0), at(8.0, 0.0), at(-7.0, 7.0), at(-4.5, 0.0)];
            p.add(Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Palette => {
            p.circle_stroke(c, 7.5 * u, s);
            for (x, y) in [(-3.0, -3.0), (2.0, -4.0), (4.5, 0.5)] {
                p.circle_filled(at(x, y), 1.4 * u, color);
            }
            p.circle_filled(at(-1.0, 3.5), 2.0 * u, color);
        }
        Icon::Download => {
            line(&[(0.0, -7.0), (0.0, 3.0)]);
            line(&[(-4.0, -1.0), (0.0, 3.0), (4.0, -1.0)]);
            line(&[(-7.0, 4.0), (-7.0, 7.0), (7.0, 7.0), (7.0, 4.0)]);
        }
        Icon::Back => {
            line(&[(7.0, 0.0), (-6.5, 0.0)]);
            line(&[(-1.0, -5.5), (-6.5, 0.0), (-1.0, 5.5)]);
        }
        Icon::Warning => {
            line(&[(0.0, -8.0), (8.5, 7.0), (-8.5, 7.0), (0.0, -8.0)]);
            line(&[(0.0, -2.5), (0.0, 2.0)]);
            p.circle_filled(at(0.0, 4.5), 1.1 * u, color);
        }
        Icon::File => {
            line(&[(-5.5, -8.0), (2.0, -8.0), (6.0, -4.0), (6.0, 8.0), (-5.5, 8.0), (-5.5, -8.0)]);
            line(&[(2.0, -8.0), (2.0, -4.0), (6.0, -4.0)]);
            line(&[(-2.5, 1.0), (3.0, 1.0)]);
            line(&[(-2.5, 4.5), (3.0, 4.5)]);
        }
        Icon::Up => line(&[(-5.0, 3.0), (0.0, -3.0), (5.0, 3.0)]),
        Icon::Down => line(&[(-5.0, -3.0), (0.0, 3.0), (5.0, -3.0)]),
        Icon::Users => {
            p.circle_stroke(at(-2.5, -3.5), 3.2 * u, s);
            p.add(Shape::line(arc(at(-2.5, 8.0), 6.5 * u, PI, TAU), s));
            p.add(Shape::line(arc(at(4.5, -3.0), 2.6 * u, -PI * 0.6, PI * 0.6), s));
            p.add(Shape::line(arc(at(5.5, 8.0), 4.5 * u, PI * 1.35, TAU), s));
        }
        Icon::Lock => {
            p.rect_stroke(Rect::from_center_size(at(0.0, 3.0), Vec2::new(14.0 * u, 10.0 * u)), CornerRadius::same((2.0 * u) as u8), s, StrokeKind::Middle);
            p.add(Shape::line(arc(at(0.0, -3.0), 4.0 * u, PI, TAU), s));
            line(&[(-4.0, -3.0), (-4.0, -2.0)]);
            line(&[(4.0, -3.0), (4.0, -2.0)]);
        }
        Icon::Mic => {
            p.rect_stroke(Rect::from_center_size(at(0.0, -3.0), Vec2::new(6.0 * u, 11.0 * u)), CornerRadius::same((3.0 * u) as u8), s, StrokeKind::Middle);
            p.add(Shape::line(arc(at(0.0, 0.0), 6.0 * u, 0.0, PI), s));
            line(&[(0.0, 6.0), (0.0, 8.5)]);
        }
        Icon::Power => {
            p.add(Shape::line(arc(c, 7.0 * u, -PI * 0.3, PI * 1.3), s));
            line(&[(0.0, -8.5), (0.0, -1.0)]);
        }
        Icon::Bolt => {
            let pts = vec![at(2.0, -9.0), at(-6.0, 1.5), at(-0.5, 1.5), at(-2.0, 9.0), at(6.0, -1.5), at(0.5, -1.5)];
            p.add(Shape::closed_line(pts, s));
        }
        Icon::Code => {
            line(&[(-3.0, -5.0), (-8.0, 0.0), (-3.0, 5.0)]);
            line(&[(3.0, -5.0), (8.0, 0.0), (3.0, 5.0)]);
            line(&[(1.5, -7.0), (-1.5, 7.0)]);
        }
        Icon::Keyboard => {
            p.rect_stroke(Rect::from_center_size(c, Vec2::new(18.0 * u, 12.0 * u)), CornerRadius::same((2.0 * u) as u8), s, StrokeKind::Middle);
            for x in [-5.0, -1.7, 1.7, 5.0] {
                p.circle_filled(at(x, -2.0), 0.9 * u, color);
            }
            line(&[(-4.0, 2.5), (4.0, 2.5)]);
        }
        Icon::Info => {
            p.circle_stroke(c, 8.0 * u, s);
            line(&[(0.0, -0.5), (0.0, 4.5)]);
            p.circle_filled(at(0.0, -3.5), 1.1 * u, color);
        }
        Icon::Plus => {
            line(&[(-7.0, 0.0), (7.0, 0.0)]);
            line(&[(0.0, -7.0), (0.0, 7.0)]);
        }
    }
}

/// An icon followed by text, laid out like a label.
pub fn label(ui: &mut egui::Ui, icon: Icon, text: impl Into<String>, size: f32, color: Color32) -> egui::Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(size + 2.0), egui::Sense::hover());
        paint(ui.painter(), r.center(), icon, color, size);
        ui.label(egui::RichText::new(text.into()).size(size * 0.92).color(color));
    })
    .response
}

#[allow(dead_code)]
pub fn text_fallback(p: &Painter, c: Pos2, t: &str, color: Color32) {
    p.text(c, Align2::CENTER_CENTER, t, FontId::proportional(14.0), color);
}
