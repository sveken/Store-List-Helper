use eframe::egui::{
    Button, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Stroke, TextStyle, Ui, vec2,
};

pub const NAVY: Color32 = Color32::from_rgb(23, 43, 61);
pub const INK: Color32 = Color32::from_rgb(30, 47, 64);
pub const MUTED: Color32 = Color32::from_rgb(84, 104, 123);
pub const LINE: Color32 = Color32::from_rgb(211, 220, 229);
pub const CANVAS: Color32 = Color32::from_rgb(239, 243, 247);
pub const TEAL: Color32 = Color32::from_rgb(0, 105, 97);
pub const TINT: Color32 = Color32::from_rgb(222, 244, 239);
pub const WHITE: Color32 = Color32::WHITE;
pub const AMBER: Color32 = Color32::from_rgb(130, 80, 13);
pub const WARNING_BG: Color32 = Color32::from_rgb(255, 247, 231);
pub const ERROR: Color32 = Color32::from_rgb(166, 43, 31);

pub fn configure(ctx: &Context) {
    ctx.set_theme(eframe::egui::Theme::Light);
    let mut fonts = FontDefinitions::default();
    let family = FontFamily::Proportional;
    let bold = FontFamily::Name("semibold".into());
    fonts
        .families
        .insert(bold.clone(), fonts.families[&family].clone());
    // Use the system typeface when available. Keep egui's bundled fonts for fallback glyphs.
    if let Some(windows) = std::env::var_os("WINDIR") {
        let dir = std::path::Path::new(&windows).join("Fonts");
        for (name, family) in [("segoeui.ttf", family), ("seguisb.ttf", bold)] {
            if let Ok(bytes) = std::fs::read(dir.join(name)) {
                fonts
                    .font_data
                    .insert(name.into(), FontData::from_owned(bytes).into());
                fonts
                    .families
                    .get_mut(&family)
                    .unwrap()
                    .insert(0, name.into());
            }
        }
    }
    ctx.set_fonts(fonts);
    ctx.style_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(15.0));
        style.text_styles.insert(TextStyle::Button, semibold(14.0));
        style.text_styles.insert(TextStyle::Heading, semibold(21.0));
        style.spacing.item_spacing = vec2(9.0, 7.0);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.icon_width = 18.0;
        style.spacing.scroll.bar_width = 8.0;
        let v = &mut style.visuals;
        v.panel_fill = CANVAS;
        v.window_fill = WHITE;
        v.window_corner_radius = 10.into();
        v.window_stroke = Stroke::new(1.0_f32, LINE);
        v.extreme_bg_color = WHITE;
        v.selection.bg_fill = Color32::from_rgb(162, 222, 210);
        v.selection.stroke = Stroke::new(1.5_f32, TEAL);
        v.hyperlink_color = TEAL;
        v.widgets.noninteractive.fg_stroke.color = INK;
        v.widgets.noninteractive.bg_stroke.color = LINE;
        for (widget, background, border) in [
            (&mut v.widgets.inactive, WHITE, LINE),
            (&mut v.widgets.hovered, CANVAS, TEAL),
            (&mut v.widgets.active, TINT, TEAL),
            (&mut v.widgets.open, TINT, TEAL),
        ] {
            widget.fg_stroke.color = INK;
            widget.weak_bg_fill = background;
            widget.bg_fill = background;
            widget.bg_stroke = Stroke::new(1.0_f32, border);
            widget.corner_radius = 5.into();
            widget.expansion = 0.0;
        }
    });
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(semibold(size))
}

pub fn caption(text: impl Into<String>) -> RichText {
    RichText::new(text).size(13.0).color(MUTED)
}

pub fn pack_count(n: u64) -> String {
    if n == 1 {
        "1 pack".into()
    } else {
        format!("{n} packs")
    }
}

pub fn line_count(n: usize) -> String {
    if n == 1 {
        "1 line".into()
    } else {
        format!("{n} lines")
    }
}

pub fn primary(label: &str) -> Button<'_> {
    Button::new(strong(label, 14.0).color(WHITE))
        .fill(TEAL)
        .stroke(Stroke::NONE)
        .min_size(vec2(0.0, 34.0))
}

pub fn tab(ui: &mut Ui, text: &str, selected: bool) -> bool {
    let mut button = Button::new(strong(text, 14.0).color(if selected { TEAL } else { MUTED }))
        .min_size(vec2(0.0, 32.0));
    if selected {
        button = button.fill(TINT).stroke(Stroke::new(1.0_f32, TEAL));
    }
    ui.add(button).clicked()
}

pub fn card() -> Frame {
    Frame::new()
        .fill(WHITE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(9)
        .inner_margin(Margin::symmetric(18, 15))
}
