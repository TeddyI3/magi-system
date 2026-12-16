//! Palette MAGI: fondo nero caldo, ambra, rosso d'allarme, un colore per nodo,
//! cremisi per SEELE. I colori del testo restano leggibili sul fondo (≥ 4.5:1).
//! Qui gli inchiostri semantici dell'app diventano colori.

use magi_app::view::Ink;
use magi_council::NodeId;
use magi_council::engine::Responder;
use ratatui::style::{Color, Modifier, Style};

pub const BG: Color = Color::Rgb(5, 6, 7);
pub const PANEL: Color = Color::Rgb(11, 8, 6);
pub const PANEL_DEEP: Color = Color::Rgb(8, 6, 5);
pub const RULE: Color = Color::Rgb(58, 38, 16);
pub const AMBER: Color = Color::Rgb(255, 154, 31);
pub const RED: Color = Color::Rgb(255, 90, 60);
pub const TEAL: Color = Color::Rgb(127, 227, 208);
pub const VIOLET: Color = Color::Rgb(183, 156, 255);
/// SEELE: i monoliti neri con la scritta rossa.
pub const CRIMSON: Color = Color::Rgb(240, 71, 94);
pub const TEXT: Color = Color::Rgb(232, 225, 210);
pub const SOFT: Color = Color::Rgb(201, 193, 176);
pub const DIM: Color = Color::Rgb(154, 143, 124);
pub const INK: Color = Color::Rgb(18, 10, 2);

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
        Ink::Good => TEAL,
        Ink::Privacy => VIOLET,
        Ink::Seele => CRIMSON,
        Ink::Who(r) => responder(r),
    }
}

pub fn style(i: Ink, bold: bool) -> Style {
    let s = Style::new().fg(ink(i));
    if bold { s.add_modifier(Modifier::BOLD) } else { s }
}
