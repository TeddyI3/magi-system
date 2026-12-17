//! The council deciding on a command, on the whole screen.
//!
//! - [`council`]: the hazard tape, the command that was caught, three large
//!   hexagons with the verdicts, the reasons, the outcome and the choices;
//! - [`watcher`]: SEELE awake, in crimson: the votes as a list, the alarms, its
//!   monolith and its ruling;
//! - [`compact`]: the same things for a small terminal.

use super::glyphs::{KANJI_SIZE, hazard, large};
use super::text::{ends, fit, wrap};
use super::widgets::{badge, boxed, button, gauge, hexagon, key, pulse, rule, spaced, spinner, verdict_color};
use super::{View, page_title};
use crate::theme::*;
use magi_app::{Deliberation, Watch};
use magi_council::{NodeId, Outcome, Verdict, seele};
use magi_router::RiskClass;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

pub(super) fn draw(f: &mut Frame, v: &View, area: Rect) {
    let Some(d) = &v.app.deliberation else { return };
    let awake = match &d.seele {
        Watch::Quiet => false,
        Watch::Reviewing(_) => true,
        Watch::Ruled(_, r) => r.is_veto(),
    };
    if area.width < 96 || area.height < 28 {
        compact(f, v, d, Rect { x: area.x + 2, width: area.width - 4, ..area });
    } else if awake {
        watcher(f, v, d, area);
    } else {
        council(f, v, d, area);
    }
}

fn class_color(d: &Deliberation) -> Color {
    if d.risk.class == RiskClass::Irreversible { RED } else { AMBER }
}

/// Tape, title and the facts of the request: the top of both large pages.
fn top(f: &mut Frame, d: &Deliberation, area: Rect, kanji: &str, title: &str, colors: (Color, Color), tape: Color) {
    let [stripe, head, under] = Layout::vertical([Constraint::Length(1); 3]).areas(area);
    f.render_widget(Paragraph::new(hazard(stripe.width, tape)), stripe);
    let right = vec![
        Span::styled(format!("request #{:04} · class ", d.id), fg(DIM)),
        Span::styled(d.risk.class.label(), bold(class_color(d))),
        Span::styled(format!(" · quorum: {}  ", d.risk.class.quorum()), fg(DIM)),
    ];
    let left = vec![Span::styled(format!("  {kanji}  "), bold(colors.0)), Span::styled(spaced(title), bold(colors.1))];
    f.render_widget(Paragraph::new(ends(left, right, head.width as usize)).style(Style::new().bg(PANEL)), head);
    f.render_widget(Paragraph::new(rule(under.width)), under);
}

/// The command in its box, and why it was caught. Returns the rows it takes.
fn caught(f: &mut Frame, d: &Deliberation, area: Rect) -> u16 {
    let width = area.width.saturating_sub(4) as usize;
    let mut cmd =
        wrap(vec![Span::styled("❯ ", bold(AMBER)), Span::styled(d.cmd.replace('\n', " ↵ "), bold(TEXT))], width, 2);
    cmd.truncate(3);
    let rows = cmd.len() as u16 + 2;
    f.render_widget(Paragraph::new(Line::styled("COMMAND INTERCEPTED", fg(DIM))), Rect { height: 1, ..area });
    let frame = Rect { y: area.y + 1, height: rows, ..area };
    let inner = boxed(f, frame, "", class_color(d), mix(BG, class_color(d), 0.06));
    f.render_widget(Paragraph::new(cmd), inner);
    let why = Line::styled(format!("detected: {}", d.risk.reasons.join(" · ")), fg(DIM));
    f.render_widget(Paragraph::new(fit(why, area.width as usize)), Rect { y: frame.bottom(), height: 1, ..area });
    rows + 2
}

fn inset(area: Rect) -> Rect {
    Rect { x: area.x + 2, width: area.width.saturating_sub(4), ..area }
}

fn council(f: &mut Frame, v: &View, d: &Deliberation, area: Rect) {
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(10), Constraint::Length(5)]).areas(area);
    let (kanji, title) = if d.outcome.is_some() { ("決議", "RESOLUTION") } else { ("審議中", "DELIBERATION") };
    top(f, d, head, kanji, title, (RED, AMBER), AMBER);

    let body = inset(body);
    let used = caught(f, d, body) + 1;
    let rest = Rect { y: body.y + used, height: body.height.saturating_sub(used), ..body };
    let columns = Layout::horizontal([Constraint::Ratio(1, 3); 3]).spacing(3).split(rest);
    // Large kanji need a hexagon of twelve rows and five more for the reasons.
    let tall = rest.height >= 17 && columns.iter().all(|c| c.width >= KANJI_SIZE.0 + 10);
    let rows = if tall { 12 } else { 6 };
    for (id, column) in NodeId::ALL.into_iter().zip(columns.iter()) {
        let hex = Rect { height: rows.min(column.height), ..*column };
        node(f, v, d, id, hex, tall);
        let below = Rect { y: column.y + rows, height: column.height.saturating_sub(rows), ..*column };
        reason(f, v, d, id, below);
    }
    bottom(f, v, d, foot);
}

/// One node: its name and its verdict, as large as the screen allows.
fn node(f: &mut Frame, v: &View, d: &Deliberation, id: NodeId, area: Rect, tall: bool) {
    let own = node_color(id);
    let vote = d.votes[id.index()].as_ref();
    // A refusal turns the whole hexagon red; otherwise it keeps the node's colour.
    let edge = match vote.map(|x| x.verdict) {
        Some(Verdict::Deny) => RED,
        Some(_) => own,
        None => mix(own, TEXT, pulse(v) * 0.5),
    };
    let fill = mix(BG, edge, if vote.is_some() { 0.065 } else { 0.03 + pulse(v) * 0.07 });
    let mut content = vec![Line::styled(id.title(), bold(own))];
    match vote {
        None => {
            content.push(Line::styled(format!("{} · {}", id.role(), v.app.node(id).backend.label()), fg(SOFT)));
            if tall {
                content.extend([Line::raw(""), Line::raw("")]);
            }
            content.push(Line::styled(format!("{} {}", spinner(v), spaced("VOTING")), bold(AMBER)));
        }
        Some(x) => {
            let color = verdict_color(x.verdict);
            if tall {
                content.extend(large(x.verdict.kanji(), color, 2));
            } else {
                content.push(Line::styled(spaced_wide(x.verdict.kanji()), bold(color)));
            }
            content.push(Line::styled(spaced(x.verdict.label()), bold(color)));
            if !tall {
                content.push(Line::from(gauge(x.confidence, color)));
            }
        }
    }
    f.render_widget(
        Paragraph::new(hexagon(area.width as usize, area.height as usize, edge, Some(fill), content)),
        area,
    );
}

fn spaced_wide(kanji: &str) -> String {
    kanji.chars().map(String::from).collect::<Vec<_>>().join(" ")
}

fn reason(f: &mut Frame, v: &View, d: &Deliberation, id: NodeId, area: Rect) {
    let Some(x) = &d.votes[id.index()] else { return };
    let denied = x.verdict == Verdict::Deny;
    let width = area.width.saturating_sub(4) as usize;
    let about =
        format!("{} · {} · confidence {:.2}", id.role().to_uppercase(), v.app.node(id).backend.label(), x.confidence);
    let mut lines = vec![fit(Line::styled(about, fg(DIM)), width)];
    lines.extend(wrap(vec![Span::styled(x.reason.clone(), fg(if denied { TEXT } else { SOFT }))], width, 0));
    // The proposal that `s` would take is already at the bottom of the page.
    if let Some(s) = x.safer.as_ref().filter(|s| d.safer.as_ref() != Some(s)) {
        let cmd = Span::styled(s.replace('\n', " ↵ "), fg(TEAL));
        lines.extend(wrap(vec![Span::styled("proposes ", fg(DIM)), cmd], width, 2));
    }
    let frame = Rect { height: (lines.len() as u16 + 2).min(area.height), ..area };
    let (edge, fill) = if denied { (RED, mix(BG, RED, 0.06)) } else { (RULE, BG) };
    let inner = boxed(f, frame, "", edge, fill);
    f.render_widget(Paragraph::new(lines), inner);
}

/// The outcome on the left, the choices as buttons on the right, a note below.
fn bottom(f: &mut Frame, v: &View, d: &Deliberation, area: Rect) {
    let (text, color) = verdict(v, d);
    let vetoed = matches!(&d.seele, Watch::Ruled(_, r) if r.is_veto());
    let tape = Rect { height: 1, ..area };
    f.render_widget(Paragraph::new(Line::styled("━".repeat(area.width as usize), fg(color))), tape);
    let rest = Rect { y: area.y + 1, height: area.height - 1, ..area };
    f.render_widget(Block::new().style(Style::new().bg(PANEL)), rest);
    let row = inset(Rect { height: 3, ..rest });

    // The buttons from the right edge inwards.
    let mut buttons = vec![("Esc", "Cancel", DIM, false)];
    if d.outcome.is_some() {
        buttons.push(("y", "Run anyway", RED, false));
        if d.safer.is_some() {
            buttons.push(("s", "Safer version", TEAL, true));
        }
    }
    let mut right = row.right();
    for (k, label, c, solid) in buttons {
        let width = (k.len() + label.len() + 7) as u16;
        button(f, Rect { x: right - width, width, ..row }, k, label, c, solid);
        right -= width + 2;
    }
    let label = if vetoed { "FINAL OUTCOME" } else { "OUTCOME" };
    let left = Rect { width: right.saturating_sub(row.x), ..row };
    let lines = vec![Line::styled(label, fg(DIM)), fit(Line::styled(text, bold(color)), left.width as usize)];
    f.render_widget(Paragraph::new(lines), left);

    let note = inset(Rect { y: rest.y + 3, height: 1, ..rest });
    let (left, right) = match (&d.seele, &d.safer) {
        (Watch::Quiet, safer) => (
            safer.as_ref().map_or(Vec::new(), |s| {
                vec![Span::styled("safer version: ", fg(DIM)), Span::styled(s.replace('\n', " ↵ "), fg(TEAL))]
            }),
            vec![Span::styled("SEELE", bold(CRIMSON)), Span::styled(" ◌ asleep · no alarm", fg(DIM))],
        ),
        (Watch::Ruled(_, r), _) if !r.is_veto() => (
            vec![Span::styled("SEELE 異議なし ", bold(TEAL)), Span::styled(r.reason().to_string(), fg(SOFT))],
            Vec::new(),
        ),
        (_, Some(s)) => (
            vec![Span::styled("safer version: ", fg(DIM)), Span::styled(s.replace('\n', " ↵ "), fg(TEAL))],
            vec![Span::styled("SEELE can only stop: it never approves", fg(DIM))],
        ),
        _ => (
            vec![Span::styled("SEELE can only stop: it never approves. Without an answer, you decide.", fg(DIM))],
            Vec::new(),
        ),
    };
    f.render_widget(Paragraph::new(ends(left, right, note.width as usize)), note);
}

/// How it stands, in a few words, and its colour.
fn verdict(v: &View, d: &Deliberation) -> (String, Color) {
    let voted = d.votes.iter().flatten().count();
    let yes = d.votes.iter().flatten().filter(|x| x.verdict == Verdict::Approve).count();
    match (d.outcome, &d.seele) {
        (None, _) => (format!("{} {} · {voted}/3", spinner(v), spaced("WAITING FOR THE VOTES")), AMBER),
        (Some(_), Watch::Reviewing(_)) => (format!("{} · SEELE is looking", spaced("SUSPENDED")), CRIMSON),
        (Some(_), Watch::Ruled(_, r)) if r.is_veto() => {
            (format!("{} · your vote decides", spaced("STOPPED BY SEELE")), CRIMSON)
        }
        (Some(Outcome::Approved), _) => (format!("{} · {yes}/3", spaced("APPROVED")), TEAL),
        (Some(Outcome::Blocked), _) => (format!("{} · {yes}/3 · your vote decides", spaced("BLOCKED")), RED),
        (Some(Outcome::Conditional), _) => (format!("{} · {yes}/3 · your vote decides", spaced("CONDITIONAL")), AMBER),
    }
}

// ── SEELE ─────────────────────────────────────────────────────────────────

fn watcher(f: &mut Frame, v: &View, d: &Deliberation, area: Rect) {
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(10), Constraint::Length(5)]).areas(area);
    let (alarms, ruling) = match &d.seele {
        Watch::Ruled(a, r) => (a, Some(r)),
        Watch::Reviewing(a) => (a, None),
        Watch::Quiet => return,
    };
    let (kanji, title) = if ruling.is_some() { ("拒否", "SEELE · VETO") } else { ("審査中", "SEELE · AWAKE") };
    top(f, d, head, kanji, title, (CRIMSON, CRIMSON), CRIMSON);
    let [left, right] = Layout::horizontal([Constraint::Min(40), Constraint::Length(46)]).spacing(3).areas(inset(body));

    // What the council said, as a list: the stage is SEELE's now.
    let mut y = left.y + caught(f, d, left) + 1;
    let mut line = |f: &mut Frame, l: Line<'static>| {
        if y < left.bottom() {
            f.render_widget(Paragraph::new(l), Rect { y, height: 1, ..left });
        }
        y += 1;
    };
    line(f, Line::styled("COUNCIL VOTE", fg(DIM)));
    for id in NodeId::ALL {
        let Some(x) = &d.votes[id.index()] else { continue };
        let denied = x.verdict == Verdict::Deny;
        let width = left.width.saturating_sub(4) as usize;
        let says = wrap(
            vec![Span::styled(x.reason.clone(), fg(if denied { TEXT } else { SOFT }))],
            width.saturating_sub(34),
            0,
        );
        let frame = Rect { y, height: says.len() as u16 + 2, ..left };
        if frame.bottom() > left.bottom() {
            break;
        }
        let (edge, fill) = if denied { (RED, mix(BG, RED, 0.06)) } else { (RULE, BG) };
        let inner = boxed(f, frame, "", edge, fill);
        let who = format!("{:<15}", id.title());
        let what = format!("{} {}", x.verdict.kanji(), x.verdict.label());
        let pad = 18usize.saturating_sub(Line::raw(what.clone()).width());
        let rows: Vec<Line> = says
            .into_iter()
            .enumerate()
            .map(|(i, l)| {
                let mut spans = if i == 0 {
                    vec![
                        Span::styled(who.clone(), bold(node_color(id))),
                        Span::styled(what.clone(), bold(verdict_color(x.verdict))),
                        Span::raw(" ".repeat(pad + 1)),
                    ]
                } else {
                    vec![Span::raw(" ".repeat(34))]
                };
                spans.extend(l.spans);
                Line::from(spans)
            })
            .collect();
        f.render_widget(Paragraph::new(rows), inner);
        y = frame.bottom();
    }
    let yes = d.votes.iter().flatten().filter(|x| x.verdict == Verdict::Approve).count();
    let (word, color) = match d.outcome {
        Some(Outcome::Approved) => ("承認 APPROVED", TEAL),
        Some(Outcome::Blocked) => ("否決 BLOCKED", RED),
        _ => ("条件 CONDITIONAL", AMBER),
    };
    let said = Line::from(vec![
        Span::styled("COUNCIL'S OUTCOME  ", fg(DIM)),
        Span::styled(format!("{word} {yes}/3"), bold(color)),
        Span::styled(" → execution suspended", fg(DIM)),
    ]);
    if y < left.bottom() {
        f.render_widget(Paragraph::new(said), Rect { y, height: 1, ..left });
    }
    let frame = Rect { y: y + 2, height: alarms.len() as u16 + 2, ..left };
    if frame.bottom() <= left.bottom() {
        let inner = boxed(f, frame, "ALARMS FIRED · rules in the code", mix(BG, CRIMSON, 0.5), mix(BG, CRIMSON, 0.04));
        let rows: Vec<Line> = alarms
            .iter()
            .map(|a| {
                let name = Span::styled(format!("{} ", a.trigger.label()), bold(CRIMSON));
                fit(Line::from(vec![name, Span::styled(a.detail.clone(), fg(SOFT))]), inner.width as usize)
            })
            .collect();
        f.render_widget(Paragraph::new(rows), inner);
    }

    monolith(f, v, d, right);
    bottom(f, v, d, foot);
}

/// The black slab, and below it what SEELE has to say.
fn monolith(f: &mut Frame, v: &View, d: &Deliberation, area: Rect) {
    let black = Color::Rgb(0, 0, 0);
    let ruling = if let Watch::Ruled(_, r) = &d.seele { Some(r) } else { None };
    let glow = if ruling.is_some() { CRIMSON } else { mix(mix(black, CRIMSON, 0.45), CRIMSON, pulse(v)) };
    let slab = Rect { height: 16.min(area.height), ..area };
    let inner = boxed(f, slab, "", mix(BG, CRIMSON, 0.5), black);
    let mut art = vec![Line::raw("")];
    art.extend(large("SEELE", glow, 2));
    art.push(Line::raw(""));
    art.extend(large("01", glow, 2));
    art.extend([Line::raw(""), Line::styled(spaced("SOUND ONLY"), bold(glow))]);
    let art: Vec<Line> = art.into_iter().map(|l| l.centered()).collect();
    f.render_widget(Paragraph::new(art), inner);

    let below = Rect { y: slab.bottom() + 1, height: area.height.saturating_sub(slab.height + 1), ..area };
    let width = below.width as usize;
    let seele = &v.app.supervisor.seele;
    let mut lines = match ruling {
        Some(r) => {
            let mut l = vec![Line::from(vec![
                Span::styled("拒否  ", bold(CRIMSON)),
                Span::styled(spaced("VETO"), bold(CRIMSON)),
            ])];
            l.push(Line::raw(""));
            l.extend(wrap(vec![Span::styled(r.reason().to_string(), fg(TEXT))], width, 0));
            l
        }
        None => vec![Line::styled(format!("{} {}", spinner(v), spaced("REVIEWING")), bold(CRIMSON))],
    };
    lines.push(Line::raw(""));
    lines.push(Line::styled(format!("{} · {}", seele.label(), seele.place_label()), fg(DIM)));
    f.render_widget(Paragraph::new(lines), below);
}

// ── small terminals ───────────────────────────────────────────────────────

fn compact(f: &mut Frame, v: &View, d: &Deliberation, area: Rect) {
    // The outcome and the choices never scroll away: the cards give up room first.
    let mut fixed = Vec::new();
    outcome(v, d, area.width as usize, &mut fixed);
    fixed.truncate(6);
    fixed.extend(choices(d, area.width as usize));
    let [title, body, line, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
        Constraint::Length(fixed.len() as u16),
    ])
    .areas(area);
    let right = vec![
        Span::styled(format!("{}  ", d.risk.class.quorum()), fg(DIM)),
        badge(d.risk.class.label(), class_color(d)),
    ];
    f.render_widget(
        Paragraph::new(page_title("審議", format!("COUNCIL VOTE #{:04}", d.id), right, title.width)),
        title,
    );

    let width = body.width as usize;
    let mut lines =
        wrap(vec![Span::styled("❯ ", bold(AMBER)), Span::styled(d.cmd.replace('\n', " ↵ "), bold(TEXT))], width, 2);
    lines.extend(wrap(
        vec![Span::styled("detected: ", fg(DIM)), Span::styled(d.risk.reasons.join(" · "), fg(RED))],
        width,
        2,
    ));
    lines.push(Line::raw(""));
    for id in NodeId::ALL {
        card(v, d, id, width, &mut lines);
    }
    f.render_widget(Paragraph::new(lines), body);
    f.render_widget(Paragraph::new(rule(line.width)), line);
    f.render_widget(Paragraph::new(fixed), bottom);
}

/// One node's vote, with its colour on the left edge.
fn card(v: &View, d: &Deliberation, id: NodeId, width: usize, out: &mut Vec<Line<'static>>) {
    let vote = d.votes[id.index()].as_ref();
    let edge = vote.map_or(RULE, |x| verdict_color(x.verdict));
    let who = vec![
        Span::styled(id.name(), bold(node_color(id))),
        Span::styled(format!("  {}", v.app.node(id).backend.label()), fg(DIM)),
    ];
    let mut lines = Vec::new();
    match vote {
        None => lines.push(ends(who, vec![Span::styled(format!("{} voting", spinner(v)), bold(AMBER))], width - 2)),
        Some(x) => {
            let color = verdict_color(x.verdict);
            let mut right = vec![Span::styled(format!("{} {}  ", x.verdict.kanji(), x.verdict.label()), bold(color))];
            right.extend(gauge(x.confidence, color));
            lines.push(ends(who, right, width - 2));
            lines.extend(wrap(vec![Span::styled(x.reason.clone(), fg(SOFT))], width - 2, 0));
            if let Some(s) = &x.safer {
                let cmd = Span::styled(s.replace('\n', " ↵ "), fg(TEAL));
                lines.extend(wrap(vec![Span::styled("proposes ", fg(DIM)), cmd], width - 2, 9));
            }
        }
    }
    for mut l in lines {
        l.spans.insert(0, Span::styled("▌ ", fg(edge)));
        out.push(l);
    }
}

fn outcome(v: &View, d: &Deliberation, width: usize, out: &mut Vec<Line<'static>>) {
    let voted = d.votes.iter().flatten().count();
    let (kanji, text, color): (&str, &str, Color) = match (d.outcome, &d.seele) {
        (None, _) => {
            out.push(Line::styled(format!("{} waiting for the votes · {voted}/3", spinner(v)), fg(DIM)));
            return;
        }
        (Some(Outcome::Approved), Watch::Ruled(_, r)) if r.is_veto() => {
            ("拒否", "STOPPED BY SEELE · your vote decides", CRIMSON)
        }
        (Some(Outcome::Approved), Watch::Reviewing(_)) => ("承認", "APPROVED · waiting for SEELE", AMBER),
        (Some(Outcome::Approved), _) => ("承認", "APPROVED", TEAL),
        (Some(Outcome::Blocked), _) => ("否決", "BLOCKED · your vote decides", RED),
        (Some(Outcome::Conditional), _) => ("条件", "CONDITIONAL · your vote decides", AMBER),
    };
    let label = format!(" {kanji} {text}");
    let fill = width.saturating_sub(Line::raw(label.clone()).width());
    out.push(Line::styled(format!("{label}{}", " ".repeat(fill)), bold(INK).bg(color)));
    match &d.seele {
        Watch::Quiet => {}
        Watch::Reviewing(alarms) => {
            let text = format!("SEELE {} reviews: {}", spinner(v), seele::describe(alarms));
            out.extend(wrap(vec![Span::styled(text, fg(CRIMSON))], width, 6));
        }
        Watch::Ruled(_, r) => {
            let head = Span::styled(
                format!("SEELE {} {} ", r.kanji(), r.label().to_lowercase()),
                bold(if r.is_veto() { CRIMSON } else { TEAL }),
            );
            out.extend(wrap(vec![head, Span::styled(r.reason().to_string(), fg(SOFT))], width, 6));
        }
    }
}

fn choices(d: &Deliberation, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut opts = Vec::new();
    if d.outcome.is_some() {
        if let Some(s) = &d.safer {
            let mut l = key("s", "put on the command line:", TEAL);
            l.push(Span::styled(s.replace('\n', " ↵ "), bold(TEAL)));
            lines.push(fit(Line::from(l), width));
        }
        opts.extend(key("y", "run anyway", RED));
    }
    opts.extend(key("Esc", "cancel", DIM));
    lines.push(fit(Line::from(opts), width));
    lines
}
