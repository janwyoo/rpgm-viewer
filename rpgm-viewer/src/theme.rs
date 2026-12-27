use egui::{Color32, CornerRadius, Margin, Shadow, Stroke, Vec2, style::ScrollStyle};
use std::sync::atomic::{AtomicBool, Ordering};

static LIGHT_THEME: AtomicBool = AtomicBool::new(false);

/// True while the persisted light theme is active.  The default full UI uses
/// egui `Visuals`; the custom painted gallery/media widgets consult this small
/// flag (and [`Studio`]) so the chosen theme really covers the whole app.
pub fn is_light() -> bool {
    LIGHT_THEME.load(Ordering::Relaxed)
}

/// Theme-aware colours for the custom painted grid / media surfaces.
/// Dark values are the existing neutral dark design; light values are the
/// lavender-tinted counterpart of the main purple palette.
pub struct Studio {
    pub canvas: Color32,
    pub tile: Color32,
    pub tile_hover: Color32,
    pub tile_focus: Color32,
    pub tile_selected: Color32,
    pub tile_text: Color32,
    pub tile_text_selected: Color32,
    pub accent: Color32,
    pub accent_ink: Color32,
    pub overlay_text: Color32,
    pub toolbar_fill: Color32,
    pub toolbar_stroke: Color32,
    pub header_fill: Color32,
    pub controls_fill: Color32,
    pub controls_stroke: Color32,
    pub control_fill: Color32,
    pub control_selected_fill: Color32,
    pub control_text: Color32,
    pub secondary_fill: Color32,
    pub secondary_active_fill: Color32,
    pub divider: Color32,
}

impl Studio {
    fn dark() -> Self {
        Self {
            canvas: Color32::from_rgb(17, 17, 19),
            tile: Color32::from_rgb(25, 25, 30),
            tile_hover: Color32::from_rgb(36, 32, 48),
            tile_focus: Color32::from_rgb(44, 38, 64),
            tile_selected: Color32::from_rgb(58, 44, 92),
            tile_text: Color32::from_gray(185),
            tile_text_selected: Color32::from_gray(245),
            accent: Color32::from_rgb(96, 205, 255),
            accent_ink: Color32::from_rgb(8, 25, 35),
            overlay_text: Color32::from_gray(235),
            toolbar_fill: Color32::from_black_alpha(150),
            toolbar_stroke: Color32::TRANSPARENT,
            header_fill: Color32::from_black_alpha(158),
            controls_fill: Color32::from_rgba_unmultiplied(22, 24, 30, 238),
            controls_stroke: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
            control_fill: Color32::from_rgb(42, 46, 55),
            control_selected_fill: Color32::from_rgb(96, 205, 255),
            control_text: Color32::from_gray(236),
            secondary_fill: Color32::from_rgb(44, 47, 55),
            secondary_active_fill: Color32::from_rgb(24, 74, 97),
            divider: Color32::from_rgb(36, 38, 46),
        }
    }

    fn light() -> Self {
        Self {
            canvas: Color32::from_rgb(246, 243, 251),
            tile: Color32::from_rgb(255, 255, 255),
            tile_hover: Color32::from_rgb(236, 228, 248),
            tile_focus: Color32::from_rgb(226, 216, 244),
            tile_selected: Color32::from_rgb(207, 190, 239),
            tile_text: Color32::from_rgb(76, 64, 99),
            tile_text_selected: Color32::from_rgb(41, 25, 78),
            accent: Color32::from_rgb(103, 73, 190),
            accent_ink: Color32::WHITE,
            overlay_text: Color32::from_rgb(48, 35, 72),
            toolbar_fill: Color32::from_rgba_unmultiplied(250, 247, 255, 236),
            toolbar_stroke: Color32::from_rgb(201, 186, 222),
            header_fill: Color32::from_rgba_unmultiplied(250, 247, 255, 238),
            controls_fill: Color32::from_rgba_unmultiplied(247, 241, 253, 242),
            controls_stroke: Color32::from_rgb(201, 186, 222),
            control_fill: Color32::from_rgb(231, 221, 245),
            control_selected_fill: Color32::from_rgb(103, 73, 190),
            control_text: Color32::from_rgb(49, 35, 74),
            secondary_fill: Color32::from_rgb(231, 221, 245),
            secondary_active_fill: Color32::from_rgb(207, 190, 239),
            divider: Color32::from_rgb(201, 186, 222),
        }
    }
}

pub fn studio() -> Studio {
    if is_light() { Studio::light() } else { Studio::dark() }
}

/// Primary action used only by the startup welcome call to action.  It stays
/// inside the existing widget purple family (rather than using the luminous
/// accent as a large fill): dark mode reuses the active-widget violet, while
/// light mode uses a muted dusty lavender with white ink.  Both remain clearly
/// actionable without a neon block competing with the calm welcome backdrop.
pub struct PrimaryButton {
    pub fill: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub text: Color32,
    pub stroke: Color32,
}

pub fn primary_button() -> PrimaryButton {
    if is_light() {
        PrimaryButton {
            fill: Color32::from_rgb(117, 96, 159),   // #75609F muted dusty violet
            hover: Color32::from_rgb(128, 107, 173), // gentle lighten, white ink still AA
            pressed: Color32::from_rgb(98, 78, 138), // #624E8A
            text: Color32::WHITE,
            stroke: Color32::from_rgb(102, 83, 143), // #66538F subtle border
        }
    } else {
        PrimaryButton {
            fill: Color32::from_rgb(70, 53, 120),   // #463578 existing active-widget violet
            hover: Color32::from_rgb(84, 66, 139),  // #54428B restrained lift
            pressed: Color32::from_rgb(55, 42, 96), // #372A60
            text: Color32::from_rgb(244, 240, 255), // #F4F0FF soft lavender-white
            stroke: Color32::from_rgb(111, 92, 163), // #6F5CA3 quiet violet border
        }
    }
}

struct Palette {
    bg_extreme: Color32,
    bg_panel: Color32,
    bg_window: Color32,
    bg_widget: Color32,
    bg_widget_hover: Color32,
    bg_widget_active: Color32,
    accent: Color32,
    accent_bright: Color32,
    text: Color32,
    text_dim: Color32,
    stroke_faint: Color32,
    warn: Color32,
    error: Color32,
}

impl Palette {
    fn dark() -> Self {
        Self {
            bg_extreme: Color32::from_rgb(0x0F, 0x0C, 0x18),
            bg_panel: Color32::from_rgb(0x18, 0x14, 0x27),
            bg_window: Color32::from_rgb(0x1D, 0x18, 0x30),
            bg_widget: Color32::from_rgb(0x27, 0x20, 0x3F),
            bg_widget_hover: Color32::from_rgb(0x35, 0x2A, 0x57),
            bg_widget_active: Color32::from_rgb(0x46, 0x35, 0x78),
            accent: Color32::from_rgb(0xA6, 0x7C, 0xFA),
            accent_bright: Color32::from_rgb(0xC8, 0xAC, 0xFF),
            text: Color32::from_rgb(0xEC, 0xE9, 0xF7),
            text_dim: Color32::from_rgb(0xA6, 0x9F, 0xC2),
            stroke_faint: Color32::from_rgb(0x39, 0x30, 0x57),
            warn: Color32::from_rgb(0xF2, 0xC1, 0x4E),
            error: Color32::from_rgb(0xFF, 0x6B, 0x8B),
        }
    }

    fn light() -> Self {
        Self {
            bg_extreme: Color32::from_rgb(243, 239, 250),
            bg_panel: Color32::from_rgb(239, 233, 248),
            bg_window: Color32::from_rgb(251, 248, 255),
            bg_widget: Color32::from_rgb(232, 223, 244),
            bg_widget_hover: Color32::from_rgb(222, 208, 242),
            bg_widget_active: Color32::from_rgb(210, 190, 235),
            accent: Color32::from_rgb(107, 70, 193),
            accent_bright: Color32::from_rgb(81, 47, 154),
            text: Color32::from_rgb(44, 33, 64),
            text_dim: Color32::from_rgb(103, 90, 126),
            stroke_faint: Color32::from_rgb(201, 186, 222),
            warn: Color32::from_rgb(151, 101, 0),
            error: Color32::from_rgb(190, 35, 72),
        }
    }
}

fn visuals(light: bool) -> egui::Visuals {
    let p = if light { Palette::light() } else { Palette::dark() };
    let mut v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };

    v.override_text_color = None;
    v.panel_fill = p.bg_panel;
    v.window_fill = p.bg_window;
    v.window_stroke = Stroke::new(1.0, p.stroke_faint);
    v.extreme_bg_color = p.bg_extreme;
    v.faint_bg_color = p.bg_widget;
    v.code_bg_color = p.bg_extreme;
    v.hyperlink_color = p.accent_bright;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.error;

    v.text_edit_bg_color = Some(p.bg_extreme);

    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);

    v.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: if light {
            Color32::from_rgba_unmultiplied(0x50, 0x35, 0x78, 72)
        } else {
            Color32::from_rgba_unmultiplied(0x1D, 0x18, 0x30, 180)
        },
    };
    v.popup_shadow = v.window_shadow;

    v.selection.bg_fill = if light {
        Color32::from_rgba_unmultiplied(107, 70, 193, 72)
    } else {
        p.accent.linear_multiply(0.55)
    };
    v.selection.stroke = Stroke::new(1.0, p.accent_bright);

    v.widgets.noninteractive.bg_fill = p.bg_panel;
    v.widgets.noninteractive.weak_bg_fill = p.bg_panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.stroke_faint);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_dim);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(10);

    v.widgets.inactive.bg_fill = p.bg_widget;
    v.widgets.inactive.weak_bg_fill = p.bg_widget;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.stroke_faint);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.inactive.corner_radius = CornerRadius::same(9);
    v.widgets.inactive.expansion = 0.0;

    v.widgets.hovered.bg_fill = p.bg_widget_hover;
    v.widgets.hovered.weak_bg_fill = p.bg_widget_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, p.accent_bright);
    v.widgets.hovered.corner_radius = CornerRadius::same(9);
    v.widgets.hovered.expansion = 0.0;

    v.widgets.active.bg_fill = p.bg_widget_active;
    v.widgets.active.weak_bg_fill = p.bg_widget_active;
    v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent_bright);
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.widgets.active.corner_radius = CornerRadius::same(9);
    v.widgets.active.expansion = 0.0;

    v.widgets.open.bg_fill = p.bg_widget_active;
    v.widgets.open.weak_bg_fill = p.bg_widget_active;
    v.widgets.open.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.open.corner_radius = CornerRadius::same(9);
    v.widgets.open.expansion = 0.0;

    v.indent_has_left_vline = false;
    v.striped = true;
    v.slider_trailing_fill = true;
    v.collapsing_header_frame = true;
    v.button_frame = true;
    v.resize_corner_size = 10.0;

    v
}

/// egui's bundled fonts have no CJK glyphs, so Chinese file names and labels
/// would render as boxes. Pull a system CJK font in as a fallback.
fn install_cjk_font(ctx: &egui::Context) {
    const CANDIDATES: &[&str] = &[
        r"C:\Windows\Fonts\Deng.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];

    for path in CANDIDATES {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        if bytes.len() < 64 * 1024 {
            continue;
        }

        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "cjk".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .push("cjk".to_owned());
        }
        ctx.set_fonts(fonts);
        log::info!("Loaded CJK fallback font from {path}");
        return;
    }

    log::warn!("No system CJK font found; Chinese text may render as boxes");
}

pub fn apply(ctx: &egui::Context, light: bool) {
    LIGHT_THEME.store(light, Ordering::Relaxed);
    install_cjk_font(ctx);

    let visuals = visuals(light);

    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();

        style.spacing.item_spacing = Vec2::new(8.0, 8.0);
        style.spacing.button_padding = Vec2::new(10.0, 6.0);
        style.spacing.window_margin = Margin::same(14);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.indent = 18.0;
        style.spacing.icon_spacing = 8.0;

        style.spacing.scroll = ScrollStyle::thin();
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating_allocated_width = 4.0;
        style.spacing.scroll.dormant_background_opacity = 0.3;
        style.spacing.scroll.dormant_handle_opacity = 0.5;

        style.animation_time = 0.12;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_apply_updates_global_and_egui_palette_then_restores_dark() {
        let ctx = egui::Context::default();
        let style_snapshot = |ctx: &egui::Context| {
            let mut result = (Color32::TRANSPARENT, true);
            ctx.all_styles_mut(|style| result = (style.visuals.panel_fill, style.visuals.dark_mode));
            result
        };
        apply(&ctx, true);
        assert!(is_light());
        assert_eq!(studio().canvas, Color32::from_rgb(246, 243, 251));
        assert_eq!(primary_button().fill, Color32::from_rgb(117, 96, 159));
        assert_eq!(primary_button().text, Color32::WHITE);
        assert_eq!(
            style_snapshot(&ctx),
            (Color32::from_rgb(239, 233, 248), false)
        );
        apply(&ctx, false);
        assert!(!is_light());
        assert_eq!(studio().canvas, Color32::from_rgb(17, 17, 19));
        assert_eq!(primary_button().fill, Color32::from_rgb(70, 53, 120));
        assert_eq!(primary_button().text, Color32::from_rgb(244, 240, 255));
        assert_eq!(
            style_snapshot(&ctx),
            (Color32::from_rgb(0x18, 0x14, 0x27), true)
        );
    }
}
