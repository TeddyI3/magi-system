//! La finestra della missione (F3): la richiesta, scrittore e revisore come due
//! esagoni, la cronologia, i file che cambiano mentre lo scrittore lavora (poi
//! i problemi trovati dal revisore), il giudizio di SEELE e le scelte.

use super::View;
use super::widgets::{hexagon, line, spinner, truncate};
use crate::theme::*;
use magi_app::mission::Confirm;
use magi_app::{Mission, Stage};
use magi_council::seele;
use magi_mission::{Report, Severity, Verdict};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

pub(super) fn draw(f: &mut Frame, v: &View, screen: Rect) {
    let Some(m) = v.app.mission.as_ref().filter(|m| m.open) else { return };
    let w = screen.width.saturating_sub(4).min(124);
    let h = screen.height.saturating_sub(2).min(36);
    let area =
        Rect { x: screen.x + (screen.width - w) / 2, y: screen.y + (screen.height - h) / 2, width: w, height: h };
    f.render_widget(Clear, area);
    let edge = match m.report.as_ref() {
        Some(r) if r.clean_approval() => TEAL,
        Some(_) => CRIMSON,
        None => AMBER,
    };
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .border_style(Style::new().fg(edge))
        .style(Style::new().bg(PANEL))
        .title(Line::from(vec![
            Span::styled(" 任務 ", Style::new().fg(RED).add_modifier(Modifier::BOLD)),
            Span::styled(format!("MISSIONE #{:04} ", m.id), Style::new().fg(AMBER).add_modifier(Modifier::BOLD)),
        ]))
        .title_bottom(Line::styled(bottom(v, m), Style::new().fg(DIM)));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };

    // La richiesta intera, fino a quattro righe (più l'etichetta).
    let brief_rows = ((m.brief.chars().count() + 2) / inner.width.max(1) as usize + 1).min(4) as u16;
    let [stripe, brief, crew, body, watcher, options] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1 + brief_rows),
        Constraint::Length(6),
        Constraint::Min(6),
        Constraint::Length(2),
        Constraint::Length(2),
    ])
    .areas(inner);
    f.render_widget(Paragraph::new(Line::styled("▚".repeat(stripe.width as usize), Style::new().fg(AMBER))), stripe);
    request(f, m, brief);
    team(f, v, m, crew);
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(58), Constraint::Percentage(42)]).spacing(2).areas(body);
    timeline(f, m, left);
    match &m.report {
        Some(r) => findings(f, r, right),
        None => live_files(f, m, right),
    }
    supervisor(f, v, m, watcher);
    choices(f, m, options);
}

fn bottom(v: &View, m: &Mission) -> String {
    let home = &v.app.session.home;
    let copy = m.copy.as_ref().map(|p| {
        let p = p.display().to_string();
        match p.strip_prefix(home.as_str()) {
            Some(rest) if !home.is_empty() => format!("~{rest}"),
            _ => p,
        }
    });
    match (&m.report, copy) {
        (Some(r), Some(c)) => format!(" copia: {c} · {} ", r.stat()),
        (None, Some(c)) => format!(" copia: {c} · nessun commit, niente nel progetto finché non decidi "),
        _ => " preparo la copia del progetto ".to_string(),
    }
}

fn request(f: &mut Frame, m: &Mission, area: Rect) {
    let lines = vec![
        Line::styled("RICHIESTA", Style::new().fg(DIM)),
        Line::from(vec![
            Span::styled("❯ ", Style::new().fg(AMBER)),
            Span::styled(m.brief.clone(), Style::new().fg(TEXT).add_modifier(Modifier::BOLD)),
        ]),
    ];
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

/// Scrittore → revisore, con il giro e il tempo al centro.
fn team(f: &mut Frame, v: &View, m: &Mission, area: Rect) {
    let [left, mid, right] =
        Layout::horizontal([Constraint::Ratio(2, 5), Constraint::Ratio(1, 5), Constraint::Ratio(2, 5)]).areas(area);
    let spin = spinner(v);
    // Il verdetto si vede appena arriva, anche mentre SEELE esamina; a missione pronta conta il rapporto.
    let verdict = match &m.report {
        Some(r) => r.review.as_ref().map(|r| r.verdict),
        None => m.verdict,
    };
    let writer_state = match m.stage {
        Stage::Writing if m.round > 1 => Line::styled(format!("{spin} corregge"), Style::new().fg(AMBER)),
        Stage::Writing => Line::styled(format!("{spin} scrive"), Style::new().fg(AMBER)),
        Stage::Preparing => Line::styled("○ in attesa", Style::new().fg(DIM)),
        _ => Line::styled("✎ fatto", Style::new().fg(SOFT)),
    };
    let reviewer_state = match (m.stage, verdict) {
        (Stage::Reviewing, _) => Line::styled(format!("{spin} rivede"), Style::new().fg(AMBER)),
        (_, Some(v)) => Line::styled(
            format!("{} {}", v.kanji(), v.label()),
            Style::new().fg(verdict_color(v)).add_modifier(Modifier::BOLD),
        ),
        (Stage::Ready, None) => Line::styled("✕ nessun giudizio", Style::new().fg(RED)),
        _ => Line::styled("○ in attesa", Style::new().fg(DIM)),
    };
    let mut hex = |node: &magi_council::Node, role: &str, state: Line<'static>, area: Rect, busy: bool| {
        let hw = area.width.min(30);
        let area = Rect { x: area.x + (area.width - hw) / 2, width: hw, ..area };
        let color = node_color(node.id);
        let content = vec![
            Line::styled(node.id.title(), Style::new().fg(color).add_modifier(Modifier::BOLD)),
            Line::styled(format!("{role} · {}", node.backend.label()), Style::new().fg(DIM)),
            state,
            Line::styled(node.backend.place_label(), Style::new().fg(DIM)),
        ];
        let edge = if busy && (v.tick / 4).is_multiple_of(2) { AMBER } else { color };
        f.render_widget(Paragraph::new(hexagon(hw as usize, edge, content)), area);
    };
    hex(&m.crew.writer, "scrittore", writer_state, left, m.stage == Stage::Writing);
    hex(&m.crew.reviewer, "revisore", reviewer_state, right, m.stage == Stage::Reviewing);

    let secs = m.started.elapsed().as_secs();
    let flow = if m.running() {
        let n = (v.tick / 3) as usize % 4;
        format!("{}▶{}", "━".repeat(n), "─".repeat(3 - n))
    } else {
        "━━━▶".to_string()
    };
    let lines = vec![
        Line::raw(""),
        Line::styled(format!("giro {}/{}", m.round.max(1), m.crew.rounds), Style::new().fg(SOFT)).centered(),
        Line::styled(flow, Style::new().fg(AMBER)).centered(),
        Line::styled(format!("{:02}:{:02}", secs / 60, secs % 60), Style::new().fg(DIM)).centered(),
    ];
    f.render_widget(Paragraph::new(lines), mid);
}

fn timeline(f: &mut Frame, m: &Mission, area: Rect) {
    let room = area.height.saturating_sub(1) as usize;
    let mut items = vec![Line::styled("CRONOLOGIA", Style::new().fg(DIM))];
    // Le voci lunghe vanno a capo: si contano dal fondo finché entrano.
    let width = area.width.max(1) as usize;
    let mut shown: Vec<Line<'static>> = Vec::new();
    let mut used = 0;
    for entry in m.timeline.iter().rev() {
        let time = chrono::DateTime::<chrono::Local>::from(entry.at).format("%H:%M:%S").to_string();
        let mut spans = vec![Span::styled(format!("{time} "), Style::new().fg(DIM))];
        spans.extend(line(&entry.row).spans);
        let l = Line::from(spans);
        let rows = l.width().div_ceil(width).max(1);
        if used + rows > room {
            break;
        }
        used += rows;
        shown.push(l);
    }
    items.extend(shown.into_iter().rev());
    f.render_widget(Paragraph::new(items).wrap(Wrap { trim: false }), area);
}

fn live_files(f: &mut Frame, m: &Mission, area: Rect) {
    let room = area.height.saturating_sub(1) as usize;
    let mut items = vec![Line::styled(format!("FILE CAMBIATI · {}", m.files.len()), Style::new().fg(DIM))];
    let more = m.files.len().saturating_sub(room);
    for path in m.files.iter().take(room.saturating_sub((more > 0) as usize)) {
        items.push(Line::styled(truncate(path, area.width as usize), Style::new().fg(TEAL)));
    }
    if more > 0 {
        items.push(Line::styled(format!("… e altri {}", more + 1), Style::new().fg(DIM)));
    }
    if m.files.is_empty() {
        items.push(Line::styled("nessuno, per ora", Style::new().fg(DIM)));
    }
    f.render_widget(Paragraph::new(items), area);
}

/// A missione finita: i problemi trovati dal revisore e i file toccati.
fn findings(f: &mut Frame, r: &Report, area: Rect) {
    let mut items: Vec<Line<'static>> = Vec::new();
    match &r.review {
        Some(review) => {
            items.push(Line::styled(format!("PROBLEMI · {}", review.issues.len()), Style::new().fg(DIM)));
            if review.issues.is_empty() {
                items.push(Line::styled("nessuno segnalato", Style::new().fg(TEAL)));
            }
            for i in &review.issues {
                let color = match i.severity {
                    Severity::High => RED,
                    Severity::Medium => AMBER,
                    Severity::Low => SOFT,
                };
                items.push(Line::from(vec![
                    Span::styled(
                        format!("[{}] ", i.severity.label()),
                        Style::new().fg(color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(i.place(), Style::new().fg(TEXT)),
                ]));
                items.push(Line::styled(format!("  {}", i.problem), Style::new().fg(SOFT)));
            }
        }
        None => items.push(Line::styled("NESSUN GIUDIZIO DEL REVISORE", Style::new().fg(RED))),
    }
    if let Some(note) = &r.note {
        items.push(Line::styled(note.clone(), Style::new().fg(AMBER)));
    }
    items.push(Line::raw(""));
    items.push(Line::styled(format!("FILE · {}", r.stat()), Style::new().fg(DIM)));
    for file in &r.snapshot.files {
        items.push(Line::styled(magi_mission::diff::stat_line(file), Style::new().fg(TEAL)));
    }
    f.render_widget(Paragraph::new(items).wrap(Wrap { trim: true }), area);
}

fn supervisor(f: &mut Frame, v: &View, m: &Mission, area: Rect) {
    let lines = match (&m.report, m.stage) {
        (_, Stage::Supervising) => vec![Line::styled(
            format!("SEELE {} si è svegliato · esamina il diff", spinner(v)),
            Style::new().fg(CRIMSON).add_modifier(Modifier::BOLD),
        )],
        (Some(r), _) => match &r.ruling {
            Some(ruling) => vec![
                Line::from(vec![
                    Span::styled(
                        format!("SEELE {} {} ", ruling.kanji(), ruling.label()),
                        Style::new().fg(if ruling.is_veto() { CRIMSON } else { TEAL }).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(ruling.reason().to_string(), Style::new().fg(SOFT)),
                ]),
                Line::styled(seele::describe(&r.alarms), Style::new().fg(DIM)),
            ],
            None => vec![Line::styled("SEELE ◌ dorme · nessun allarme sul diff", Style::new().fg(DIM))],
        },
        (None, _) => vec![Line::styled("SEELE ◌ dorme · controllerà il diff alla fine", Style::new().fg(DIM))],
    };
    f.render_widget(Paragraph::new(lines), area);
}

fn choices(f: &mut Frame, m: &Mission, area: Rect) {
    let key =
        |k: &str, bg: Color| Span::styled(format!(" {k} "), Style::new().bg(bg).fg(INK).add_modifier(Modifier::BOLD));
    let text = |t: &str, fg: Color| Span::styled(format!(" {t}   "), Style::new().fg(fg));
    let mut opts: Vec<Span<'static>> = Vec::new();
    match &m.report {
        None if m.cancelling() => opts.push(text("annullamento in corso…", RED)),
        None if m.confirm == Some(Confirm::Cancel) => {
            opts.push(key("x", RED));
            opts.push(text("di nuovo per annullare: la copia verrà tolta", RED));
        }
        None => {
            opts.push(key("x", DIM));
            opts.push(text("annulla la missione", DIM));
        }
        Some(r) => {
            if r.clean_approval() {
                opts.push(key("a", TEAL));
                opts.push(text("applica ai file del progetto", TEAL));
            } else {
                opts.push(key("!", RED));
                opts.push(text("applica comunque", RED));
            }
            opts.push(key("d", AMBER));
            opts.push(text("diff", AMBER));
            opts.push(key("t", DIM));
            opts.push(text("tieni la copia", DIM));
            opts.push(key("r", DIM));
            opts.push(text("scarta", DIM));
        }
    }
    opts.push(key("Esc", DIM));
    opts.push(Span::styled(if m.running() { " nascondi (continua sotto)" } else { " nascondi" }, Style::new().fg(DIM)));
    f.render_widget(Paragraph::new(Line::from(opts)).wrap(Wrap { trim: false }), area);
}

fn verdict_color(v: Verdict) -> Color {
    match v {
        Verdict::Approve => TEAL,
        Verdict::Changes => AMBER,
        Verdict::Reject => RED,
    }
}
