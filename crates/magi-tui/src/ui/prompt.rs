//! The command line. Its frame says what Enter will do, as you type: a plain
//! command, a question, a mission (and of which sort), or a command the council will
//! vote on.

use super::View;
use super::help::item;
use super::text::{ends, fit, skip_width, spans, truncate};
use super::widgets::{badge, section, spinner};
use crate::theme::*;
use magi_angels::{Course, Want};
use magi_app::commands::Command;
use magi_app::view::duration;
use magi_app::{App, Mode};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use unicode_width::UnicodeWidthStr;

pub(super) fn suggestion(f: &mut Frame, app: &App, area: Rect) {
    let Some(s) = &app.suggestion else { return };
    let cmd = s.cmd.lines().next().unwrap_or("").to_string();
    let more = if s.cmd.lines().count() > 1 { " ↵ …" } else { "" };
    let (left, right) = if s.held.is_some() {
        (
            vec![badge("SEELE", CRIMSON), Span::styled(format!(" {cmd}"), fg(DIM))],
            "held while SEELE reviews it ".to_string(),
        )
    } else {
        (
            vec![badge("Tab", TEAL), Span::styled(format!(" {cmd}{more}"), fg(TEAL))],
            format!("suggested by {} · Esc drops it ", s.by.name()),
        )
    };
    f.render_widget(Paragraph::new(ends(left, vec![Span::styled(right, fg(DIM))], area.width as usize)), area);
}

/// The commands that the name being typed can still become, right above it.
pub(super) fn helper(f: &mut Frame, found: &[&Command], area: Rect) {
    if found.is_empty() {
        return;
    }
    let room = area.height.saturating_sub(1) as usize;
    let shown = if found.len() > room { room.saturating_sub(1) } else { found.len() };
    let mut lines = vec![section("COMMANDS", "", area.width)];
    lines.extend(found[..shown].iter().map(|c| fit(Line::from(item(c.usage, c.what)), area.width as usize)));
    if shown < found.len() {
        lines.push(Line::styled(format!("  … {} more · :h shows them all", found.len() - shown), fg(DIM)));
    }
    f.render_widget(Paragraph::new(lines), area);
}

pub(super) fn draw(f: &mut Frame, v: &View, area: Rect) {
    let app = v.app;
    let (color, title) = frame(v);
    let mut block = Block::bordered().border_type(BorderType::Rounded).border_style(fg(color));
    if let Some(t) = title {
        block = block.title(fit(Line::styled(format!(" {t} "), fg(color)), area.width.saturating_sub(4) as usize));
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };

    let mut line = spans(&app.prompt());
    // A long path gives way to what is being typed.
    let half = inner.width as usize / 2;
    if line.iter().map(|s| s.width()).sum::<usize>() > half {
        let arrow = line.pop().unwrap_or_default();
        line = fit(Line::from(line), half.saturating_sub(arrow.width())).spans;
        line.push(arrow);
    }
    let prefix: usize = line.iter().map(|s| s.width()).sum();
    // Newlines (a suggestion over several lines) are shown as ↵.
    let shown: String = app.editor.text().chars().map(|c| if c == '\n' { '↵' } else { c }).collect();
    let typed = shown.chars().take(app.editor.cursor()).collect::<String>().width();
    let room = (inner.width as usize).saturating_sub(prefix + 1);
    let skip = typed.saturating_sub(room);
    if shown.is_empty() && app.running.is_none() {
        line.push(Span::styled(
            truncate("a command, or ?? and what you want: to know, to run, to make", room),
            fg(DIM),
        ));
    } else {
        line.push(Span::styled(skip_width(&shown, skip), fg(TEXT)));
        if let Some(ghost) = app.editor.ghost() {
            line.push(Span::styled(truncate(ghost, room.saturating_sub(typed)), fg(DIM)));
        }
    }
    f.render_widget(Paragraph::new(Line::from(line)), inner);
    let x = inner.x + (prefix + typed - skip) as u16;
    f.set_cursor_position(Position { x: x.min(inner.right().saturating_sub(1)), y: inner.y });
}

fn frame(v: &View) -> (ratatui::style::Color, Option<String>) {
    let app = v.app;
    if let Some(r) = &app.running {
        let cmd = truncate(&r.cmd.replace('\n', " ↵ "), 40);
        return (TEAL, Some(format!("{} {cmd} · {}", spinner(v), duration(app.running_since.elapsed()))));
    }
    match app.mode() {
        Mode::Command => (RULE, None),
        Mode::Ask(want) => (
            if want == Some(Want::Work) { AMBER } else { VIOLET },
            Some(match want {
                None => "METATRON reads it: a question, a program to start, or work".into(),
                Some(Want::Answer) => "question · whoever answers can read the project, or the web".into(),
                Some(Want::Run) => "a program to start · the command comes here, you run it".into(),
                Some(Want::Resume) => "goes on from where the last mission here stopped".into(),
                Some(Want::Work) => "mission · the archangels do it in a copy, then you decide".into(),
            }),
        ),
        Mode::Mission(None) => (AMBER, Some("mission · the archangels do it in a copy, then you decide".into())),
        Mode::Mission(Some(course)) => (
            AMBER,
            Some(match course {
                Course::Create => "mission · something to make, in a copy; then you decide".into(),
                Course::Test => "test · it is tried and the tests run: a report, nothing is fixed".into(),
                Course::Audit => "audit · the holes, each checked by another model: a report".into(),
            }),
        ),
        Mode::Base => (AMBER, Some("Base Development · magi works on itself, in a copy; then you decide".into())),
        Mode::Dispatch => (TEXT, Some("METATRON · who would do it best, and why; nothing starts".into())),
        Mode::Answer => {
            let asked = app.mission.as_ref().and_then(|m| m.question.as_ref());
            let text = |q: &magi_mission::Question| format!("to {}: {}", q.angel.name(), q.text);
            (AMBER, Some(asked.map_or("nobody has asked anything".into(), text)))
        }
        Mode::Goal => (AMBER, Some("goal · split into missions; you start each one and approve it".into())),
        Mode::Missed => (TEXT, Some("not what you asked · what you say here is read by :base".into())),
        Mode::Note { own: false } => (TEAL, Some("a note for whoever works on this project next".into())),
        Mode::Note { own: true } => (TEAL, Some("a note of yours, for every project".into())),
        Mode::Bypass => (RED, Some("runs without asking the council".into())),
        Mode::Risky(r) => {
            (RED, Some(format!("the council will vote · {}: {}", r.class.label().to_lowercase(), r.reasons.join("; "))))
        }
    }
}
