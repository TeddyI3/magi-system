//! The MAGI palette: warm black, amber, alarm red, one colour per node, crimson
//! for SEELE. Text colours stay readable on the background (≥ 4.5:1). Here the
//! app's semantic inks become colours.

use magi_app::view::Ink;
use magi_council::NodeId;
use magi_council::engine::Responder;
use ratatui::style::{Color, Modifier, Style};

pub const BG: Color = Color::Rgb(8, 8, 9);
/// Bars and the council panel.
pub const PANEL: Color = Color::Rgb(14, 12, 11);
/// Boxes that stand out from the background.
pub const RAISED: Color = Color::Rgb(24, 20, 17);
pub const RULE: Color = Color::Rgb(62, 48, 34);
pub const AMBER: Color = Color::Rgb(255, 154, 31);
pub const RED: Color = Color::Rgb(255, 90, 60);
pub const TEAL: Color = Color::Rgb(127, 227, 208);
pub const VIOLET: Color = Color::Rgb(183, 156, 255);
/// SEELE: the black monoliths with the red writing.
pub const CRIMSON: Color = Color::Rgb(240, 71, 94);
pub const TEXT: Color = Color::Rgb(236, 230, 216);
pub const SOFT: Color = Color::Rgb(203, 195, 179);
pub const DIM: Color = Color::Rgb(150, 139, 121);
pub const INK: Color = Color::Rgb(18, 10, 2);

/// `amount` of `over` laid on `base` (0 = base, 1 = over).
pub fn mix(base: Color, over: Color, amount: f32) -> Color {
    let (Color::Rgb(r, g, b), Color::Rgb(r2, g2, b2)) = (base, over) else { return over };
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * amount.clamp(0.0, 1.0)).round() as u8;
    Color::Rgb(m(r, r2), m(g, g2), m(b, b2))
}

pub fn fg(c: Color) -> Style {
    Style::new().fg(c)
}

pub fn bold(c: Color) -> Style {
    Style::new().fg(c).add_modifier(Modifier::BOLD)
}

pub fn node_color(id: NodeId) -> Color {
    match id {
        NodeId::Melchior => AMBER,
        NodeId::Balthasar => VIOLET,
        NodeId::Casper => TEAL,
    }
}

pub fn responder(r: Responder) -> Color {
    match r {
        Responder::Node(id) => node_color(id),
        Responder::Seele => CRIMSON,
    }
}

pub fn ink(i: Ink) -> Color {
    match i {
        Ink::Text => TEXT,
        Ink::Soft => SOFT,
        Ink::Muted => DIM,
        Ink::Accent => AMBER,
        Ink::Alert => RED,
        Ink::Good | Ink::Code => TEAL,
        Ink::Privacy => VIOLET,
        Ink::Seele => CRIMSON,
        Ink::Who(r) => responder(r),
    }
}

pub fn style(i: Ink, strong: bool) -> Style {
    let mut s = fg(ink(i));
    if i == Ink::Code {
        s = s.bg(RAISED);
    }
    if strong { s.add_modifier(Modifier::BOLD) } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG contrast ratio.
    fn contrast(a: Color, b: Color) -> f64 {
        let lum = |c: Color| {
            let Color::Rgb(r, g, b) = c else { panic!() };
            let f = |v: u8| {
                let v = v as f64 / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_is_readable_on_every_surface() {
        for surface in [BG, PANEL, RAISED] {
            for c in [AMBER, RED, TEAL, VIOLET, CRIMSON, TEXT, SOFT, DIM] {
                assert!(contrast(c, surface) >= 4.5, "{c:?} on {surface:?}: {:.2}", contrast(c, surface));
            }
        }
        for badge in [AMBER, RED, TEAL, VIOLET, CRIMSON, DIM] {
            assert!(contrast(INK, badge) >= 4.5, "ink on {badge:?}: {:.2}", contrast(INK, badge));
        }
    }

    #[test]
    fn mixing_goes_from_base_to_over() {
        assert_eq!(mix(BG, AMBER, 0.0), BG);
        assert_eq!(mix(BG, AMBER, 1.0), AMBER);
    }
}
