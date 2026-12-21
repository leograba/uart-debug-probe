//! Design tokens for the desktop app. Values follow the semantic tokens of
//! the design system used by the user guide (user-docs/assets/site.css), at
//! its dense application scale: 32 and 36 px controls, 14 px text, 8 px
//! control radius. Style widgets with these roles, not with raw colors.
use eframe::egui::{
    self, Color32 as C, CornerRadius, FontFamily, FontId, Response, RichText, Stroke, TextStyle,
    Theme, Ui,
};

pub const CONTROL_SM: f32 = 32.;
pub const CONTROL_MD: f32 = 36.;
pub const SIDENAV: f32 = 276.;
const RADIUS_CONTROL: u8 = 8;
const RADIUS_CONTAINER: u8 = 12;

fn stroke(width: f32, color: C) -> Stroke {
    Stroke::new(width, color)
}
const fn hex(v: u32) -> C {
    C::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub struct Tokens {
    pub canvas: C,
    pub surface: C,
    pub selected: C,
    pub muted: C,
    pub text: C,
    pub text_secondary: C,
    pub text_disabled: C,
    pub border: C,
    pub border_strong: C,
    pub border_hover: C,
    pub focus: C,
    pub icon_brand: C,
    /// Background at rest, hovered and pressed.
    pub primary: [C; 3],
    pub primary_fg: C,
    pub danger: [C; 3],
    pub danger_fg: C,
    pub secondary: [C; 3],
    pub secondary_border: C,
    pub disabled: C,
    pub danger_text: C,
    pub warning_text: C,
    pub success_text: C,
    /// Tinted backgrounds of badges and alerts.
    pub danger_bg: C,
    pub warning_bg: C,
    pub success_bg: C,
}
pub const fn tokens(dark: bool) -> Tokens {
    if dark {
        Tokens {
            canvas: hex(0x0d0d0d),
            surface: hex(0x191919),
            selected: hex(0x00172e),
            muted: hex(0x333333),
            text: hex(0xf2f2f2),
            text_secondary: hex(0xb3b3b3),
            text_disabled: hex(0x666666),
            border: hex(0x333333),
            border_strong: hex(0x808080),
            border_hover: hex(0x999999),
            focus: hex(0x4dacff),
            icon_brand: hex(0x4dacff),
            primary: [hex(0x4dacff), hex(0x7cc4ff), hex(0xa9daff)],
            primary_fg: hex(0x0d0d0d),
            danger: [hex(0xfa6c65), hex(0xff9188), hex(0xffb4ad)],
            danger_fg: hex(0x0d0d0d),
            secondary: [hex(0x191919), hex(0x262626), hex(0x333333)],
            secondary_border: hex(0x4d4d4d),
            disabled: hex(0x333333),
            danger_text: hex(0xff9188),
            warning_text: hex(0xffb680),
            success_text: hex(0x7fdcaa),
            danger_bg: hex(0x3a0a0d),
            warning_bg: hex(0x3a2200),
            success_bg: hex(0x06301c),
        }
    } else {
        Tokens {
            canvas: hex(0xf2f2f2),
            surface: hex(0xffffff),
            selected: hex(0xeff8ff),
            muted: hex(0xe5e5e5),
            text: hex(0x191919),
            text_secondary: hex(0x666666),
            text_disabled: hex(0x999999),
            border: hex(0xcccccc),
            border_strong: hex(0x808080),
            border_hover: hex(0x4d4d4d),
            focus: hex(0x0173cb),
            icon_brand: hex(0x0173cb),
            primary: [hex(0x0173cb), hex(0x015599), hex(0x01396a)],
            primary_fg: hex(0xffffff),
            danger: [hex(0xcc3234), hex(0xaa2125), hex(0x881118)],
            danger_fg: hex(0xffffff),
            secondary: [hex(0xffffff), hex(0xf2f2f2), hex(0xe5e5e5)],
            secondary_border: hex(0xb3b3b3),
            disabled: hex(0xe5e5e5),
            danger_text: hex(0xaa2125),
            warning_text: hex(0xa85800),
            success_text: hex(0x085c36),
            danger_bg: hex(0xffeceb),
            warning_bg: hex(0xfff1e2),
            success_bg: hex(0xe7f8ee),
        }
    }
}
pub fn of(ui: &Ui) -> Tokens {
    tokens(ui.visuals().dark_mode)
}
/// The terminal keeps one dark surface in both themes, like the guide's figures.
pub const TERMINAL_BG: C = hex(0x191919);
pub const TERMINAL_FG: C = hex(0xf2f2f2);
pub const TERMINAL_CURSOR: C = hex(0x4dacff);

/// Inter for the interface, its semi-bold cut for emphasis, Roboto Mono for
/// serial data. egui has no font weights, so emphasis is a family of its own.
/// The bundled egui fonts stay as fallback for symbols these files lack.
fn fonts() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (name, bytes) in [
        ("Inter", &include_bytes!("../fonts/Inter-Regular.ttf")[..]),
        (
            "Inter SemiBold",
            &include_bytes!("../fonts/Inter-SemiBold.ttf")[..],
        ),
        (
            "Roboto Mono",
            &include_bytes!("../fonts/RobotoMono-Regular.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), egui::FontData::from_static(bytes).into());
    }
    let first = |fonts: &mut egui::FontDefinitions, family, name: &str| {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, name.to_owned())
    };
    first(&mut fonts, FontFamily::Proportional, "Inter");
    first(&mut fonts, FontFamily::Monospace, "Roboto Mono");
    fonts.families.insert(strong_family(), fallback);
    first(&mut fonts, strong_family(), "Inter SemiBold");
    fonts
}
fn strong_family() -> FontFamily {
    FontFamily::Name("strong".into())
}
/// Emphasized text: titles, main actions, section labels.
pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text).family(strong_family())
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    for theme in [Theme::Light, Theme::Dark] {
        let t = tokens(theme == Theme::Dark);
        ctx.style_mut_of(theme, |style| {
            let s = &mut style.spacing;
            s.item_spacing = egui::vec2(8., 8.);
            s.button_padding = egui::vec2(12., 6.);
            s.interact_size.y = CONTROL_SM;
            s.icon_width = 16.;
            s.icon_spacing = 8.;
            for (name, size, family) in [
                (TextStyle::Body, 14., FontFamily::Proportional),
                (TextStyle::Button, 14., FontFamily::Proportional),
                (TextStyle::Small, 12., FontFamily::Proportional),
                (TextStyle::Heading, 20., strong_family()),
                (TextStyle::Monospace, 14., FontFamily::Monospace),
            ] {
                style.text_styles.insert(name, FontId::new(size, family));
            }
            let v = &mut style.visuals;
            v.override_text_color = None;
            v.panel_fill = t.canvas;
            v.window_fill = t.surface;
            v.extreme_bg_color = t.surface;
            v.faint_bg_color = t.muted;
            v.code_bg_color = t.muted;
            v.hyperlink_color = t.focus;
            v.warn_fg_color = t.warning_text;
            v.error_fg_color = t.danger_text;
            v.window_stroke = stroke(1., t.border);
            v.window_corner_radius = CornerRadius::same(RADIUS_CONTAINER);
            v.menu_corner_radius = CornerRadius::same(RADIUS_CONTROL);
            // Selected rows take the tint and the brand color. A focused field takes the ring.
            v.selection.bg_fill = t.selected;
            v.selection.stroke = stroke(2., t.focus);
            let radius = CornerRadius::same(RADIUS_CONTROL);
            let w = &mut v.widgets;
            w.noninteractive.bg_fill = t.surface;
            w.noninteractive.weak_bg_fill = t.surface;
            w.noninteractive.bg_stroke = stroke(1., t.border);
            w.noninteractive.fg_stroke = stroke(1., t.text);
            for (state, fill, border) in [
                (&mut w.inactive, t.secondary[0], t.secondary_border),
                (&mut w.hovered, t.secondary[1], t.border_hover),
                (&mut w.active, t.secondary[2], t.border_hover),
                (&mut w.open, t.secondary[1], t.border_hover),
            ] {
                state.bg_fill = fill;
                state.weak_bg_fill = fill;
                state.bg_stroke = stroke(1., border);
                state.fg_stroke = stroke(1.5, t.text);
                state.expansion = 0.;
            }
            for state in [
                &mut w.noninteractive,
                &mut w.inactive,
                &mut w.hovered,
                &mut w.active,
                &mut w.open,
            ] {
                state.corner_radius = radius;
            }
        });
    }
}

/// Section title in a side panel: sentence case, secondary text.
pub fn section(ui: &mut Ui, title: &str) {
    ui.label(strong(title).size(12.).color(of(ui).text_secondary));
}

fn filled(ui: &mut Ui, label: &str, enabled: bool, width: Option<f32>, danger: bool) -> Response {
    let t = of(ui);
    let (fills, fg) = if danger {
        (t.danger, t.danger_fg)
    } else {
        (t.primary, t.primary_fg)
    };
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (state, fill) in [
            (&mut w.inactive, fills[0]),
            (&mut w.hovered, fills[1]),
            (&mut w.active, fills[2]),
        ] {
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke.color = fg;
        }
        // Disabled actions are flat gray, never a faded brand color.
        w.noninteractive.weak_bg_fill = t.disabled;
        w.noninteractive.bg_stroke = Stroke::NONE;
        let text = strong(label).color(fg);
        let text = if enabled {
            text
        } else {
            text.color(t.text_disabled)
        };
        let button = egui::Button::new(text);
        let button = if enabled {
            button
        } else {
            button.fill(t.disabled)
        };
        let response = match width {
            Some(w) => {
                ui.add_enabled_ui(enabled, |ui| ui.add_sized([w, CONTROL_MD], button))
                    .inner
            }
            None => ui.add_enabled(enabled, button.min_size(egui::vec2(0., CONTROL_MD))),
        };
        focus_ring(ui, &response);
        response
    })
    .inner
}
/// The one main action of a view.
pub fn primary(ui: &mut Ui, label: &str, width: Option<f32>) -> Response {
    filled(ui, label, true, width, false)
}
/// Confirms a destructive action. The label names the object.
pub fn danger(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    filled(ui, label, enabled, None, true)
}

fn text_selection(t: &Tokens) -> egui::style::Selection {
    egui::style::Selection {
        bg_fill: t.primary[0],
        stroke: stroke(2., t.primary_fg),
    }
}

/// Single-line field: surface fill, strong border, stronger on hover, ring on focus.
pub fn input(ui: &mut Ui, edit: egui::TextEdit<'_>) -> Response {
    let t = of(ui);
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.bg_stroke = stroke(1., t.border_strong);
        w.hovered.bg_stroke = stroke(1., t.border_hover);
        // egui uses the selected text color for the focus ring too.
        ui.visuals_mut().selection = text_selection(&t);
        let response = ui.add(edit.margin(egui::Margin::symmetric(8, 7)));
        if response.has_focus() {
            ui.painter().rect_stroke(
                response.rect,
                RADIUS_CONTROL,
                stroke(2., t.focus),
                egui::StrokeKind::Inside,
            );
        }
        response
    })
    .inner
}

/// Checkbox: 16 px box that fills with the action color when checked.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let t = of(ui);
    let font = TextStyle::Body.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, t.text);
    let size = egui::vec2(16. + 8. + galley.size().x, galley.size().y.max(24.));
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *checked, label)
    });
    let square = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 8., rect.center().y),
        egui::Vec2::splat(16.),
    );
    let painter = ui.painter();
    let state = if response.is_pointer_button_down_on() {
        2
    } else {
        usize::from(response.hovered())
    };
    if *checked {
        painter.rect_filled(square, 4, t.primary[state]);
        let p = |x: f32, y: f32| square.min + egui::vec2(x, y);
        painter.add(egui::Shape::line(
            vec![p(3.5, 8.5), p(6.5, 11.5), p(12.5, 5.)],
            stroke(2., t.primary_fg),
        ));
    } else {
        let border = if state == 0 {
            t.border_strong
        } else {
            t.border_hover
        };
        painter.rect(
            square,
            4,
            t.surface,
            stroke(2., border),
            egui::StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        painter.rect_stroke(
            square.expand(3.),
            6,
            stroke(2., t.focus),
            egui::StrokeKind::Outside,
        );
    }
    painter.galley(
        egui::pos2(square.right() + 8., rect.center().y - galley.size().y / 2.),
        galley,
        t.text,
    );
    response
}

/// A button that is neither the main action nor destructive, at the height of a main action.
pub fn secondary(ui: &mut Ui, label: &str, enabled: bool) -> Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(label).min_size(egui::vec2(0., CONTROL_MD)),
    );
    focus_ring(ui, &response);
    response
}

/// Keyboard focus is always visible: a ring just outside the control.
fn focus_ring(ui: &Ui, response: &Response) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.),
            RADIUS_CONTROL + 2,
            stroke(2., of(ui).focus),
            egui::StrokeKind::Outside,
        );
    }
}

/// Multi-line field with the borders and focus ring of `input`.
pub fn textarea(ui: &mut Ui, edit: egui::TextEdit<'_>) -> Response {
    input(ui, edit.desired_width(f32::INFINITY))
}

/// Label above a field. Optional fields say so in the label, never with an asterisk.
pub fn field_label(ui: &mut Ui, label: &str) {
    ui.label(strong(label).size(13.));
}

/// One entry of the side navigation. Exactly one is current.
pub fn nav_item(ui: &mut Ui, current: bool, label: &str, count: usize) -> Response {
    let t = of(ui);
    let size = egui::vec2(ui.available_width(), CONTROL_MD);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, current, label)
    });
    let fill = if current {
        Some(t.selected)
    } else if response.is_pointer_button_down_on() {
        Some(t.secondary[2])
    } else if response.hovered() {
        Some(t.secondary[1])
    } else {
        None
    };
    let painter = ui.painter();
    if let Some(fill) = fill {
        painter.rect_filled(rect, RADIUS_CONTROL, fill);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect,
            RADIUS_CONTROL,
            stroke(2., t.focus),
            egui::StrokeKind::Inside,
        );
    }
    let color = if current { t.focus } else { t.text };
    let family = if current {
        strong_family()
    } else {
        FontFamily::Proportional
    };
    painter.text(
        egui::pos2(rect.left() + 12., rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::new(14., family),
        color,
    );
    if count > 0 {
        let text = count.to_string();
        let width = 12. + 8. * text.len() as f32;
        let pill = egui::Rect::from_center_size(
            egui::pos2(rect.right() - 12. - width / 2., rect.center().y),
            egui::vec2(width, 20.),
        );
        painter.rect_filled(pill, 10, t.primary[0]);
        painter.text(
            pill.center(),
            egui::Align2::CENTER_CENTER,
            text,
            FontId::new(12., strong_family()),
            t.primary_fg,
        );
    }
    response
}

/// Title and one sentence at the top of a view.
pub fn page_header(ui: &mut Ui, title: &str, description: &str) {
    ui.add_space(14.);
    ui.heading(strong(title).size(24.));
    ui.label(RichText::new(description).color(of(ui).text_secondary));
    ui.add_space(8.);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Neutral,
    Info,
    Success,
    Warning,
    Danger,
}
fn tone(t: &Tokens, tone: Tone) -> (C, C) {
    match tone {
        Tone::Neutral => (t.muted, t.text),
        Tone::Info => (t.selected, t.focus),
        Tone::Success => (t.success_bg, t.success_text),
        Tone::Warning => (t.warning_bg, t.warning_text),
        Tone::Danger => (t.danger_bg, t.danger_text),
    }
}

/// Small status label: a state, never an action.
pub fn badge(ui: &mut Ui, text: &str, kind: Tone) {
    let t = of(ui);
    let (bg, fg) = tone(&t, kind);
    egui::Frame::NONE
        .fill(bg)
        .corner_radius(10)
        .inner_margin(egui::Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(strong(text).size(12.).color(fg));
        });
}

/// Inline message that stays while it applies: what happened and what to do.
pub fn alert(ui: &mut Ui, kind: Tone, title: &str, message: &str) {
    let t = of(ui);
    let (bg, fg) = tone(&t, kind);
    egui::Frame::NONE
        .fill(bg)
        .stroke(stroke(1., fg))
        .corner_radius(RADIUS_CONTROL)
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(strong(title).color(fg));
            }
            if !message.is_empty() {
                ui.label(RichText::new(message).color(t.text));
            }
        });
}

/// What a view shows when there is nothing to show: the situation, then why or what to do.
pub fn empty_state(ui: &mut Ui, title: &str, description: &str) {
    let t = of(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(28.);
        ui.label(strong(title).size(16.));
        ui.label(RichText::new(description).color(t.text_secondary));
        ui.add_space(28.);
    });
}

/// Bordered container for one object or one group of fields.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let t = of(ui);
    egui::Frame::NONE
        .fill(t.surface)
        .stroke(stroke(1., t.border))
        .corner_radius(RADIUS_CONTAINER)
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Read-only data from a device, a file or a request, in the data font.
pub fn code_block(ui: &mut Ui, id: &str, text: &str, max_height: f32) {
    let t = of(ui);
    egui::Frame::NONE
        .fill(t.muted)
        .corner_radius(RADIUS_CONTROL)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::both()
                .id_salt(id)
                .max_height(max_height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(text).monospace().size(13.).color(t.text))
                            .wrap_mode(egui::TextWrapMode::Extend)
                            .selectable(true),
                    );
                });
        });
}

/// Asks before an action that cannot be undone. Returns the answer once given.
/// The title is a question naming the object, the confirm label a verb plus object.
/// Focus starts on Cancel and stays on the two buttons. Escape or a click outside declines.
pub fn confirm(ctx: &egui::Context, title: &str, message: &str, action: &str) -> Option<bool> {
    let mut answer = None;
    let frame = egui::Frame::popup(&ctx.style()).inner_margin(egui::Margin::same(20));
    let modal = egui::Modal::new(egui::Id::new("confirm-dialog"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(420.);
            ui.label(strong(title).size(18.));
            ui.add_space(4.);
            ui.label(message);
            ui.add_space(12.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let confirm = danger(ui, action, true);
                let cancel = secondary(ui, "Cancel", true);
                if confirm.clicked() {
                    answer = Some(true);
                } else if cancel.clicked() {
                    answer = Some(false);
                } else if !confirm.has_focus() && !cancel.has_focus() {
                    cancel.request_focus();
                }
            });
        });
    if answer.is_none() && modal.should_close() {
        answer = Some(false);
    }
    answer
}

/// The link as the guide names it.
pub fn link(via: tznprobe_core::Via) -> &'static str {
    match via {
        tznprobe_core::Via::Usb => "USB",
        tznprobe_core::Via::Wifi => "Wi-Fi",
        tznprobe_core::Via::Auto => "Auto",
    }
}

/// Date and time of a recording or request in this computer's time zone,
/// from microseconds since 1970.
pub fn timestamp(us: i64) -> String {
    format_time(us, &chrono::Local)
}
/// Time of day only, for something that happens today.
pub fn clock(us: i64) -> String {
    chrono::DateTime::from_timestamp_micros(us)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}
fn format_time<Z: chrono::TimeZone>(us: i64, zone: &Z) -> String
where
    Z::Offset: std::fmt::Display,
{
    chrono::DateTime::from_timestamp_micros(us)
        .map(|t| {
            t.with_timezone(zone)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "unknown time".into())
}

/// Product mark: the crossing lines of the guide's logo on the brand color.
pub fn logo(ui: &mut Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
    let pt = |x: f32, y: f32| rect.min + size * egui::vec2(x, y);
    let paint = ui.painter();
    paint.rect_filled(rect, size * 0.24, tokens(false).icon_brand);
    for y in [0.34, 0.66] {
        paint.add(egui::Shape::line(
            vec![pt(0.20, y), pt(0.35, y), pt(0.65, 1. - y), pt(0.80, 1. - y)],
            stroke(size * 0.075, C::WHITE),
        ));
    }
}

#[test]
fn bundled_fonts_lead_their_families() {
    let ctx = egui::Context::default();
    apply(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label("Probe");
            ui.label(strong("UART0"));
            ui.monospace("115200 8N1");
        });
    });
    let fonts = fonts();
    for (family, name) in [
        (FontFamily::Proportional, "Inter"),
        (strong_family(), "Inter SemiBold"),
        (FontFamily::Monospace, "Roboto Mono"),
    ] {
        let list = &fonts.families[&family];
        assert_eq!(list[0], name);
        assert!(list.len() > 1, "{name} needs a fallback for symbols");
        assert!(fonts.font_data.contains_key(name));
    }
}

#[test]
fn themes_keep_text_readable() {
    // WCAG contrast of body text on the two main surfaces, in both themes.
    fn luminance(c: C) -> f32 {
        let f = |v: u8| {
            let v = v as f32 / 255.;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    fn ratio(a: C, b: C) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    for dark in [false, true] {
        let t = tokens(dark);
        let selection = text_selection(&t);
        assert!(ratio(selection.bg_fill, t.surface) >= 3.);
        assert!(ratio(selection.stroke.color, selection.bg_fill) >= 4.5);
        for (fg, bg) in [
            (t.text, t.canvas),
            (t.text, t.surface),
            (t.text_secondary, t.surface),
            (t.focus, t.selected),
            (t.primary_fg, t.primary[0]),
            (t.danger_fg, t.danger[0]),
            (t.text, t.muted),
            (t.success_text, t.success_bg),
            (t.warning_text, t.warning_bg),
            (t.danger_text, t.danger_bg),
            (t.text, t.danger_bg),
            (t.text, t.warning_bg),
        ] {
            assert!(ratio(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
        }
    }
}

#[test]
fn timestamps_are_calendar_dates() {
    let utc = chrono::Utc;
    assert_eq!(format_time(0, &utc), "1970-01-01 00:00:00");
    assert_eq!(
        format_time(951_782_400_000_000, &utc),
        "2000-02-29 00:00:00"
    );
    assert_eq!(
        format_time(1_797_851_233_063_182, &utc),
        "2026-12-21 11:07:13"
    );
    let plus2 = chrono::FixedOffset::east_opt(7200).unwrap();
    assert_eq!(
        format_time(1_797_851_233_063_182, &plus2),
        "2026-12-21 13:07:13"
    );
    assert_eq!(format_time(i64::MAX, &utc), "unknown time");
}
