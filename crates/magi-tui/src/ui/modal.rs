//! La finestra di deliberazione: comando intercettato, i tre voti con le
//! motivazioni, l'esito, il giudizio di SEELE e le scelte dell'utente.

use super::View;
use super::widgets::{hexagon, spinner, status_line, verdict_color, verdict_line};
use crate::theme::*;
use magi_app::{Deliberation, Watch};
use magi_council::seele;
use magi_council::{NodeId, Outcome};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

pub(super) fn draw(f: &mut Frame, v: &View, screen: Rect) {
    let Some(d) = &v.app.deliberation else { return };
    let w = screen.width.saturating_sub(4).min(120);
    let h = screen.height.saturating_sub(2).min(30);
    let area =
        Rect { x: screen.x + (screen.width - w) / 2, y: screen.y + (screen.height - h) / 2, width: w, height: h };
    f.render_widget(Clear, area);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .border_style(Style::new().fg(RED))
        .style(Style::new().bg(PANEL))
        .title(Line::from(vec![
            Span::styled(" 審議中 ", Style::new().fg(RED).add_modifier(Modifier::BOLD)),
            Span::styled("DELIBERAZIONE ", Style::new().fg(AMBER).add_modifier(Modifier::BOLD)),
        ]))
        .title_bottom(Line::styled(
            format!(" richiesta #{:04} · {} · quorum: {} ", d.id, d.risk.class.label(), d.risk.class.quorum()),
            Style::new().fg(DIM),
        ));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };

    let [stripe, cmd, cols, outcome, watcher, options] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Min(8),
        Constraint::Length(2),
        Constraint::Length(2),
        Constraint::Length(2),
    ])
    .areas(inner);

    f.render_widget(Paragraph::new(Line::styled("▚".repeat(stripe.width as usize), Style::new().fg(AMBER))), stripe);
    command(f, d, cmd);
    votes(f, v, d, cols);
    verdict(f, d, outcome);
    seele_watch(f, v, d, watcher);
    choices(f, d, options);
}

fn command(f: &mut Frame, d: &Deliberation, area: Rect) {
    let lines = vec![
        Line::styled("COMANDO INTERCETTATO", Style::new().fg(DIM)),
        Line::from(vec![
            Span::styled("❯ ", Style::new().fg(AMBER)),
            Span::styled(d.cmd.replace('\n', " ↵ "), Style::new().fg(TEXT).add_modifier(Modifier::BOLD)),
        ]),
        Line::styled(format!("rilevato: {}", d.risk.reasons.join(" · ")), Style::new().fg(RED)),
    ];
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

fn votes(f: &mut Frame, v: &View, d: &Deliberation, area: Rect) {
    let columns = Layout::horizontal([Constraint::Ratio(1, 3); 3]).spacing(2).split(area);
    for (i, id) in NodeId::ALL.into_iter().enumerate() {
        let col = columns[i];
        let [hex_area, text] = Layout::vertical([Constraint::Length(6), Constraint::Min(1)]).areas(col);
        let hw = col.width.min(30);
        let hex_area = Rect { x: col.x + (col.width - hw) / 2, width: hw, ..hex_area };
        let node = v.app.node(id);
        let vote = d.votes[id.index()].as_ref();
        let color = node_color(id);
        let content = vec![
            Line::styled(id.title(), Style::new().fg(color).add_modifier(Modifier::BOLD)),
            Line::styled(format!("{} · {}", id.role(), node.backend.label()), Style::new().fg(DIM)),
            vote.map(|x| verdict_line(x.verdict)).unwrap_or_else(|| status_line(v, id)),
            Line::styled(
                vote.map(|x| format!("fiducia {:.2}", x.confidence)).unwrap_or_default(),
                Style::new().fg(DIM),
            ),
        ];
        let edge = vote.map(|x| verdict_color(x.verdict)).unwrap_or(color);
        f.render_widget(Paragraph::new(hexagon(hw as usize, edge, content)), hex_area);
        let mut body = vec![Line::raw("")];
        if let Some(x) = vote {
            body.push(Line::styled(x.reason.clone(), Style::new().fg(SOFT)));
            if let Some(s) = &x.safer {
                body.push(Line::raw(""));
                body.push(Line::from(vec![
                    Span::styled("propone: ", Style::new().fg(DIM)),
                    Span::styled(s.replace('\n', " ↵ "), Style::new().fg(TEAL)),
                ]));
            }
        }
        f.render_widget(Paragraph::new(body).wrap(Wrap { trim: true }), text);
    }
}

fn verdict(f: &mut Frame, d: &Deliberation, area: Rect) {
    let voted = d.votes.iter().filter(|v| v.is_some()).count();
    let vetoed = matches!(&d.seele, Watch::Ruled(_, r) if r.is_veto());
    let reviewing = matches!(d.seele, Watch::Reviewing(_));
    let (label, color) = match d.outcome {
        None => (format!("IN ATTESA DEI VOTI · {voted}/3"), AMBER),
        Some(Outcome::Approved) if vetoed => {
            ("承認 APPROVATO DAL CONSIGLIO · fermato da SEELE · serve il tuo voto".into(), CRIMSON)
        }
        Some(Outcome::Approved) if reviewing => ("承認 APPROVATO · in attesa di SEELE".into(), AMBER),
        Some(Outcome::Approved) => ("承認 APPROVATO".into(), TEAL),
        Some(Outcome::Blocked) => ("否決 BLOCCATO · serve il tuo voto".into(), RED),
        Some(Outcome::Conditional) => ("条件 CONDIZIONATO · serve il tuo voto".into(), AMBER),
    };
    f.render_widget(
        Paragraph::new(vec![
            Line::styled("ESITO", Style::new().fg(DIM)),
            Line::styled(label, Style::new().fg(color).add_modifier(Modifier::BOLD)),
        ]),
        area,
    );
}

fn seele_watch(f: &mut Frame, v: &View, d: &Deliberation, area: Rect) {
    let lines = match &d.seele {
        Watch::Quiet => vec![Line::styled("SEELE ◌ dorme · nessun allarme", Style::new().fg(DIM))],
        Watch::Reviewing(alarms) => vec![
            Line::styled(
                format!("SEELE {} si è svegliato · esamina", spinner(v)),
                Style::new().fg(CRIMSON).add_modifier(Modifier::BOLD),
            ),
            Line::styled(seele::describe(alarms), Style::new().fg(DIM)),
        ],
        Watch::Ruled(alarms, r) => vec![
            Line::from(vec![
                Span::styled(
                    format!("SEELE {} {} ", r.kanji(), r.label()),
                    Style::new().fg(if r.is_veto() { CRIMSON } else { TEAL }).add_modifier(Modifier::BOLD),
                ),
                Span::styled(r.reason().to_string(), Style::new().fg(SOFT)),
            ]),
            Line::styled(seele::describe(alarms), Style::new().fg(DIM)),
        ],
    };
    f.render_widget(Paragraph::new(lines), area);
}

fn choices(f: &mut Frame, d: &Deliberation, area: Rect) {
    let key = |k: &str, bg| Span::styled(format!(" {k} "), Style::new().bg(bg).fg(INK).add_modifier(Modifier::BOLD));
    let mut opts: Vec<Span<'static>> = Vec::new();
    if d.outcome.is_some() {
        if let Some(s) = &d.safer {
            opts.push(key("s", TEAL));
            opts.push(Span::styled(
                format!(" inserisci la versione sicura: {}   ", s.replace('\n', " ↵ ")),
                Style::new().fg(TEAL),
            ));
        }
        opts.push(key("y", RED));
        opts.push(Span::styled(" esegui comunque   ", Style::new().fg(RED)));
    }
    opts.push(key("Esc", DIM));
    opts.push(Span::styled(" annulla", Style::new().fg(DIM)));
    f.render_widget(Paragraph::new(Line::from(opts)).wrap(Wrap { trim: false }), area);
}
