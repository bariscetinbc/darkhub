// SPDX-License-Identifier: GPL-2.0-or-later
// Copyright (C) 2026 ZapDark contributors
//! Colours: a darker "Midnight" palette (the default), the classic dark one and a light one.

use crate::config::ThemeChoice;
pub use ecolor::Color32;
#[cfg(not(target_os = "linux"))]
use eframe::egui::{self, CornerRadius, Stroke, Visuals};

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub window: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub surface_active: Color32,
    pub outline: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub dim: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub chat: Color32,
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    pub doodle: Color32,
    pub bubble_out: Color32,
    pub dark: bool,
}

pub const ACCENTS: &[(&str, Color32, Color32)] = &[
    ("Teal", Color32::from_rgb(0x00, 0xa8, 0x84), Color32::from_rgb(0x06, 0xcf, 0x9c)),
    ("Sky", Color32::from_rgb(0x53, 0xbd, 0xeb), Color32::from_rgb(0x7c, 0xcf, 0xf2)),
    ("Violet", Color32::from_rgb(0x9d, 0x7b, 0xf5), Color32::from_rgb(0xb8, 0x9e, 0xff)),
    ("Amber", Color32::from_rgb(0xf5, 0xa6, 0x23), Color32::from_rgb(0xff, 0xc0, 0x4d)),
    ("Rose", Color32::from_rgb(0xf2, 0x6b, 0x8a), Color32::from_rgb(0xff, 0x8f, 0xa9)),
];

/// Avatar colour pairs (background, foreground).
pub const AVATARS: &[(Color32, Color32)] = &[
    (Color32::from_rgb(0x1f, 0x6f, 0x5c), Color32::from_rgb(0x9f, 0xf0, 0xd5)),
    (Color32::from_rgb(0x5b, 0x3f, 0x8c), Color32::from_rgb(0xe0, 0xcb, 0xff)),
    (Color32::from_rgb(0x2b, 0x5a, 0x8a), Color32::from_rgb(0xbf, 0xe3, 0xff)),
    (Color32::from_rgb(0x8a, 0x4b, 0x2b), Color32::from_rgb(0xff, 0xd9, 0xbf)),
    (Color32::from_rgb(0x7a, 0x2f, 0x52), Color32::from_rgb(0xff, 0xc4, 0xdc)),
    (Color32::from_rgb(0x4d, 0x6b, 0x24), Color32::from_rgb(0xe0, 0xf5, 0xb5)),
];

/// The palette when the system's light/dark preference comes from an egui window.
#[cfg(not(target_os = "linux"))]
pub fn palette_for(choice: ThemeChoice, accent: usize, ctx: &egui::Context) -> Palette {
    palette(choice, accent, system_prefers_dark(ctx))
}

#[cfg(not(target_os = "linux"))]
fn system_prefers_dark(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.raw.system_theme) != Some(egui::Theme::Light)
}

pub fn palette(choice: ThemeChoice, accent: usize, system_dark: bool) -> Palette {
    let choice = match choice {
        ThemeChoice::Automatic => {
            if system_dark {
                ThemeChoice::Midnight
            } else {
                ThemeChoice::Light
            }
        }
        c => c,
    };
    let (_, acc, acc_hover) = ACCENTS[accent.min(ACCENTS.len() - 1)];
    match choice {
        ThemeChoice::Light => Palette {
            window: Color32::from_rgb(0xf0, 0xf2, 0xf5),
            panel: Color32::from_rgb(0xff, 0xff, 0xff),
            surface: Color32::from_rgb(0xf0, 0xf2, 0xf5),
            surface_hover: Color32::from_rgb(0xe6, 0xe9, 0xec),
            surface_active: Color32::from_rgb(0xd9, 0xdd, 0xe1),
            outline: Color32::from_rgb(0xe2, 0xe6, 0xe9),
            text: Color32::from_rgb(0x11, 0x1b, 0x21),
            secondary: Color32::from_rgb(0x51, 0x5f, 0x67),
            dim: Color32::from_rgb(0x63, 0x6b, 0x72),
            accent: if accent == 0 { Color32::from_rgb(0x00, 0x80, 0x69) } else { acc },
            accent_hover: if accent == 0 { Color32::from_rgb(0x00, 0x6e, 0x5a) } else { acc_hover },
            on_accent: Color32::WHITE,
            danger: Color32::from_rgb(0xea, 0x00, 0x38),
            warning: Color32::from_rgb(0xa0, 0x6b, 0x00),
            chat: Color32::from_rgb(0xef, 0xea, 0xe2),
            doodle: Color32::from_rgba_unmultiplied(0x6b, 0x5e, 0x4a, 22),
            bubble_out: Color32::from_rgb(0xd9, 0xfd, 0xd3),
            dark: false,
        },
        ThemeChoice::Amoled => Palette {
            window: Color32::from_rgb(0x00, 0x00, 0x00),
            panel: Color32::from_rgb(0x00, 0x00, 0x00),
            surface: Color32::from_rgb(0x0e, 0x0f, 0x10),
            surface_hover: Color32::from_rgb(0x16, 0x18, 0x19),
            surface_active: Color32::from_rgb(0x20, 0x23, 0x25),
            outline: Color32::from_rgb(0x17, 0x19, 0x1a),
            text: Color32::from_rgb(0xe6, 0xe8, 0xe9),
            secondary: Color32::from_rgb(0x92, 0x99, 0x9d),
            dim: Color32::from_rgb(0x6a, 0x71, 0x75),
            accent: acc,
            accent_hover: acc_hover,
            on_accent: Color32::BLACK,
            danger: Color32::from_rgb(0xf1, 0x5c, 0x6d),
            warning: Color32::from_rgb(0xff, 0xd2, 0x79),
            chat: Color32::BLACK,
            doodle: Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 6),
            bubble_out: Color32::from_rgb(0x00, 0x3d, 0x32),
            dark: true,
        },
        ThemeChoice::Dark => Palette {
            window: Color32::from_rgb(0x0b, 0x14, 0x1a),
            panel: Color32::from_rgb(0x11, 0x1b, 0x21),
            surface: Color32::from_rgb(0x20, 0x2c, 0x33),
            surface_hover: Color32::from_rgb(0x2a, 0x39, 0x42),
            surface_active: Color32::from_rgb(0x35, 0x44, 0x4d),
            outline: Color32::from_rgb(0x22, 0x2d, 0x34),
            text: Color32::from_rgb(0xe9, 0xed, 0xef),
            secondary: Color32::from_rgb(0x97, 0xa5, 0xae),
            dim: Color32::from_rgb(0x8a, 0x98, 0x9f),
            accent: acc,
            accent_hover: acc_hover,
            on_accent: Color32::from_rgb(0x0b, 0x14, 0x1a),
            danger: Color32::from_rgb(0xf1, 0x5c, 0x6d),
            warning: Color32::from_rgb(0xff, 0xd2, 0x79),
            chat: Color32::from_rgb(0x0b, 0x14, 0x1a),
            doodle: Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 10),
            bubble_out: Color32::from_rgb(0x00, 0x5c, 0x4b),
            dark: true,
        },
        // Midnight: a step darker than the classic dark theme everywhere.
        _ => Palette {
            window: Color32::from_rgb(0x05, 0x09, 0x0c),
            panel: Color32::from_rgb(0x09, 0x10, 0x14),
            surface: Color32::from_rgb(0x13, 0x1c, 0x21),
            surface_hover: Color32::from_rgb(0x1a, 0x25, 0x2c),
            surface_active: Color32::from_rgb(0x22, 0x30, 0x38),
            outline: Color32::from_rgb(0x16, 0x20, 0x26),
            text: Color32::from_rgb(0xe4, 0xe9, 0xec),
            secondary: Color32::from_rgb(0x8d, 0x9b, 0xa3),
            dim: Color32::from_rgb(0x6c, 0x7a, 0x82),
            accent: acc,
            accent_hover: acc_hover,
            on_accent: Color32::from_rgb(0x05, 0x09, 0x0c),
            danger: Color32::from_rgb(0xf1, 0x5c, 0x6d),
            warning: Color32::from_rgb(0xff, 0xd2, 0x79),
            chat: Color32::from_rgb(0x05, 0x09, 0x0c),
            doodle: Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, 7),
            bubble_out: Color32::from_rgb(0x00, 0x4a, 0x3c),
            dark: true,
        },
    }
}

#[cfg(not(target_os = "linux"))]
pub fn apply(ctx: &egui::Context, p: &Palette, scale: f32) {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.panel;
    v.window_fill = p.panel;
    v.extreme_bg_color = p.surface;
    v.faint_bg_color = p.surface;
    v.code_bg_color = p.surface;
    v.override_text_color = Some(p.text);
    v.hyperlink_color = Color32::from_rgb(0x53, 0xbd, 0xeb);
    v.selection.bg_fill = p.accent.gamma_multiply(0.45);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.window_stroke = Stroke::new(1.0, p.outline);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    let r = CornerRadius::same(10);
    v.widgets.noninteractive.bg_fill = p.panel;
    v.widgets.noninteractive.weak_bg_fill = p.panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.outline);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.noninteractive.corner_radius = r;
    v.widgets.inactive.bg_fill = p.surface;
    v.widgets.inactive.weak_bg_fill = p.surface;
    v.widgets.inactive.bg_stroke = Stroke::NONE;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.inactive.corner_radius = r;
    v.widgets.hovered.bg_fill = p.surface_hover;
    v.widgets.hovered.weak_bg_fill = p.surface_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.surface_active);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.hovered.corner_radius = r;
    v.widgets.active.bg_fill = p.surface_active;
    v.widgets.active.weak_bg_fill = p.surface_active;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.active.corner_radius = r;
    v.widgets.open = v.widgets.active;
    ctx.set_visuals(v);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        use egui::{FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.5));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
    });
    ctx.set_zoom_factor(scale.clamp(0.75, 2.0));
}

/// The CSS that makes WhatsApp Web itself darker, matching the Midnight palette.
/// WhatsApp's own variable names change over time, so this sets the ones known to
/// exist and falls back to plain element colours (estimated, not verified against
/// every WhatsApp release).
pub fn whatsapp_css(p: &Palette) -> String {
    let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    format!(
        r#"
html.zapdark-dark, html.zapdark-dark body, body.dark {{
  --background-default: {win} !important;
  --background-default-hover: {hover} !important;
  --background-default-active: {active} !important;
  --app-background: {win} !important;
  --app-background-stripe: {win} !important;
  --panel-background: {panel} !important;
  --panel-background-colored: {panel} !important;
  --panel-header-background: {panel} !important;
  --conversation-panel-background: {win} !important;
  --conversation-header-background: {panel} !important;
  --compose-input-background: {surface} !important;
  --compose-input-border: {surface} !important;
  --rich-text-panel-background: {panel} !important;
  --search-container-background: {panel} !important;
  --search-input-background: {surface} !important;
  --chat-list-background: {panel} !important;
  --incoming-background: {surface} !important;
  --incoming-background-deeper: {hover} !important;
  --outgoing-background: {out} !important;
  --dropdown-background: {surface} !important;
  --modal-background: {panel} !important;
  --drawer-background: {panel} !important;
  --drawer-section-background: {panel} !important;
  --intro-background: {win} !important;
  --startup-background: {win} !important;
  --navbar-background: {panel} !important;
  --border-list: {outline} !important;
  --border-panel: {outline} !important;
  --border-stronger: {outline} !important;
  --primary: {text} !important;
  --primary-strong: {text} !important;
  --secondary: {secondary} !important;
  --WDS-surface-default: {panel} !important;
  --WDS-surface-emphasized: {surface} !important;
  --WDS-background-wash-plain: {win} !important;
  --WDS-background-wash-inset: {win} !important;
}}
html.zapdark-dark, html.zapdark-dark body {{ background: {win} !important; }}
html.zapdark-dark #app, html.zapdark-dark #app > div {{ background-color: {win}; }}
html.zapdark-dark ::-webkit-scrollbar {{ width: 8px; height: 8px; background: transparent; }}
html.zapdark-dark ::-webkit-scrollbar-thumb {{ background: {active}; border-radius: 4px; }}
/* WhatsApp's login (QR) page is always light: turn it dark, and turn the code back so it still scans. */
html.zapdark-dark.zd-landing {{ background: {win} !important; }}
html.zapdark-dark.zd-landing body {{ filter: invert(0.96) hue-rotate(180deg) !important; }}
html.zapdark-dark.zd-landing body canvas, html.zapdark-dark.zd-landing body img, html.zapdark-dark.zd-landing body video {{ filter: invert(1) hue-rotate(180deg) !important; }}
"#,
        win = hex(p.window),
        panel = hex(p.panel),
        surface = hex(p.surface),
        hover = hex(p.surface_hover),
        active = hex(p.surface_active),
        outline = hex(p.outline),
        text = hex(p.text),
        secondary = hex(p.secondary),
        out = hex(p.bubble_out),
    )
}

/// The colours WhatsApp's own dark backgrounds are swapped for, by brightness tier.
/// Only the darker themes do this; the classic Dark theme keeps WhatsApp's colours.
pub fn remap_json(p: &Palette, s: &crate::config::Settings) -> serde_json::Value {
    use crate::config::ThemeChoice;
    if !s.darken_whatsapp || !matches!(s.theme, ThemeChoice::Amoled | ThemeChoice::Midnight | ThemeChoice::Automatic) {
        return serde_json::Value::Null;
    }
    let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    serde_json::json!({
        "t1": hex(p.window),
        "t2": hex(p.surface),
        "t3": hex(p.surface_hover),
        "out": hex(p.bubble_out),
    })
}


/// Keeps ZapFast (the native WhatsApp window) in this app's colours: it reads the palette from
/// a `ZapDark.json` theme file and reloads it by itself when the file changes. The first time,
/// when ZapFast has no settings yet, that theme is also chosen for it.
pub fn sync_native_theme(p: &Palette) {
    let Some(dir) = crate::config::native_config_dir() else { return };
    let themes = dir.join("themes");
    let _ = std::fs::create_dir_all(&themes);
    let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    let theme = serde_json::json!({
        "base": if p.dark { "dark" } else { "light" },
        "colors": {
            "window": hex(p.window), "panel": hex(p.panel), "surface": hex(p.surface),
            "surface_hover": hex(p.surface_hover), "surface_active": hex(p.surface_active),
            "outline": hex(p.outline), "text": hex(p.text), "secondary": hex(p.secondary), "dim": hex(p.dim),
            "accent": hex(p.accent), "accent_hover": hex(p.accent_hover), "on_accent": hex(p.on_accent),
            "danger": hex(p.danger), "warning": hex(p.warning), "overlay": hex(p.panel),
            "chat": hex(p.chat), "bubble_in": hex(p.surface), "bubble_out": hex(p.bubble_out),
        }
    });
    let file = themes.join("ZapDark.json");
    let text = serde_json::to_string_pretty(&theme).unwrap_or_default();
    if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
        let _ = std::fs::write(&file, text);
    }
    let settings = dir.join("settings.json");
    if !settings.exists() {
        let _ = std::fs::write(settings, "{\n  \"custom_theme\": \"ZapDark.json\"\n}\n");
    }
}
