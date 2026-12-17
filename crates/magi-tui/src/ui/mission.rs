//! A mission, page by page: the request, where it stands, and five pages
//! (activity, plan, files, review, diff). At the end, the decision.

use super::text::{ends, fit, spans, truncate, wrap};
use super::widgets::{badge, key, rule, scrolled, section, short_path, spinner};
use super::{View, page_title};
use crate::theme::*;
use magi_app::view::markdown;
use magi_app::{Mission, Stage, Tab};
use magi_council::seele;
use magi_mission::diff::{DiffKind, DiffLine};
use magi_mission::{FileStat, Report, Severity, Verdict};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::time::Duration;

/// What the mission is doing, in one word.
pub(super) fn doing(s: Stage) -> &'static str {
    match s {
        Stage::Preparing => "preparing",
        Stage::Casting => "assigning the roles",
        Stage::Planning => "planning",
        Stage::Writing => "writing",
        Stage::Reviewing => "reviewing",
        Stage::Supervising => "SEELE is looking",
        Stage::Ready => "ready",
    }
}

pub(super) fn clock(d: Duration) -> String {
    format!("{:02}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
}

/// `● roles ━ ● plan ━ ◐ write ━ ○ review ━ ○ decide`
pub(super) fn steps(v: &View, m: &Mission, compact: bool) -> Line<'static> {
    let skipped = m.casting.as_ref().is_some_and(|c| c.crew.planner.is_none());
    let all = [
        ("roles", Stage::Casting),
        ("plan", Stage::Planning),
        ("write", Stage::Writing),
        ("review", Stage::Reviewing),
        ("decide", Stage::Ready),
    ];
    // SEELE looks between the review and the decision.
    let now = if m.stage == Stage::Supervising { Stage::Reviewing } else { m.stage.max(Stage::Casting) };
    let mut out = Vec::new();
    for (i, (name, stage)) in all.into_iter().enumerate() {
        let skip = skipped && stage == Stage::Planning;
        let (mark, style) = if skip {
            ("–", fg(DIM))
        } else if stage < now {
            ("●", fg(TEAL))
        } else if stage == now {
            (if m.running() { spinner(v) } else { "◆" }, bold(AMBER))
        } else {
            ("○", fg(DIM))
        };
        if i > 0 {
            let link = if compact { " " } else { " ━━ " };
            out.push(Span::styled(link, fg(if stage <= now { mix(BG, TEAL, 0.6) } else { RULE })));
        }
        let mut label = name.to_string();
        if !compact && stage == Stage::Writing && m.round > 1 {
            label = format!("write {}/{}", m.round, m.rounds);
        }
        out.push(Span::styled(format!("{mark} {label}"), style));
    }
    Line::from(out)
}

/// Returns how far the page can scroll.
pub(super) fn draw(f: &mut Frame, v: &View, area: Rect) -> usize {
    let Some(m) = &v.app.mission else { return 0 };
    let width = area.width as usize;
    let mut brief = wrap(vec![Span::styled(m.brief.clone(), fg(TEXT))], width, 0);
    if brief.len() > 3 {
        brief.truncate(3);
        if let Some(last) = brief.last_mut() {
            *last = Line::styled(truncate(&format!("{last} …"), width), fg(TEXT));
        }
    }
    let [title, request, _, stepper, _, tabs, line, body, line2, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(brief.len() as u16),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(2),
        Constraint::Length(1),
        Constraint::Length(2),
    ])
    .areas(area);
    let time = vec![Span::styled(clock(m.elapsed()), fg(if m.running() { SOFT } else { DIM }))];
    f.render_widget(Paragraph::new(page_title("任務", format!("MISSION #{:04}", m.id), time, title.width)), title);
    f.render_widget(Paragraph::new(brief), request);
    f.render_widget(Paragraph::new(fit(steps(v, m, width < 66), width)), stepper);
    tab_bar(f, m, tabs, line);

    let max = match m.tab {
        // The diff is never wrapped, so only the visible lines are built.
        Tab::Diff if !m.diff.is_empty() => diff(f, m, body),
        tab => {
            let lines = match tab {
                Tab::Activity => activity(m, width),
                Tab::Plan => plan(m, width),
                Tab::Files => files(v, m, width),
                Tab::Review => review(m, width),
                Tab::Diff => vec![Line::styled("The diff appears here when the work is ready.", fg(DIM))],
            };
            scrolled(f, body, lines, m.scroll)
        }
    };
    f.render_widget(Paragraph::new(rule(line2.width)), line2);
    f.render_widget(Paragraph::new(decision(v, m, width)), bottom);
    max
}

/// The pages, with what each one holds; the current one is underlined.
fn tab_bar(f: &mut Frame, m: &Mission, area: Rect, under: Rect) {
    let mut top = Vec::new();
    let mut line = Vec::new();
    for (i, t) in Tab::ALL.into_iter().enumerate() {
        let here = t == m.tab;
        let note = match t {
            Tab::Plan => m.plan.as_ref().map(|p| p.steps.len().to_string()),
            Tab::Files => {
                let n = m.report.as_ref().map_or(m.files.len(), |r| r.snapshot.files.len());
                (n > 0).then(|| n.to_string())
            }
            Tab::Review => m.verdict().map(|v| v.kanji().to_string()),
            Tab::Diff => m.report.as_ref().map(|r| format!("+{} −{}", r.snapshot.added(), r.snapshot.removed())),
            Tab::Activity => None,
        };
        let parts = [
            Span::styled(format!("{} ", i + 1), fg(DIM)),
            Span::styled(t.label(), if here { bold(AMBER) } else { fg(SOFT) }),
            Span::styled(note.map(|n| format!(" {n}")).unwrap_or_default(), fg(if here { SOFT } else { DIM })),
        ];
        let w: usize = parts.iter().map(|s| s.width()).sum();
        line.push(if here {
            Span::styled("━".repeat(w), fg(AMBER))
        } else {
            Span::styled("─".repeat(w), fg(RULE))
        });
        line.push(Span::styled("───", fg(RULE)));
        top.extend(parts);
        top.push(Span::raw("   "));
    }
    let used: usize = line.iter().map(|s| s.width()).sum();
    line.push(Span::styled("─".repeat((under.width as usize).saturating_sub(used)), fg(RULE)));
    f.render_widget(Paragraph::new(fit(Line::from(top), area.width as usize)), area);
    f.render_widget(Paragraph::new(Line::from(line)), under);
}

fn activity(m: &Mission, width: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for entry in &m.timeline {
        let time = chrono::DateTime::<chrono::Local>::from(entry.at).format("%H:%M:%S").to_string();
        let mut line = vec![Span::styled(format!("{time}  "), fg(DIM))];
        line.extend(spans(&entry.row.segs));
        out.extend(wrap(line, width, 10));
    }
    if let Some(copy) = &m.copy {
        out.push(Line::raw(""));
        out.extend(wrap(vec![Span::styled(format!("copy      {}", copy.display()), fg(DIM))], width, 10));
    }
    out
}

fn plan(m: &Mission, width: usize) -> Vec<Line<'static>> {
    let Some(p) = &m.plan else {
        let why = match &m.casting {
            Some(c) if c.crew.planner.is_none() => {
                "The request is small: it went straight to the writer, without a plan."
            }
            _ if m.stage <= Stage::Planning => "The plan appears here as soon as the planner is done.",
            _ => "There is no plan: the writer worked from the request.",
        };
        return vec![Line::styled(why, fg(DIM))];
    };
    let mut out = wrap(vec![Span::styled(p.approach.clone(), fg(TEXT))], width, 0);
    let w = width as u16;
    if !p.steps.is_empty() {
        out.extend([Line::raw(""), section("STEPS", "", w)]);
    }
    for (i, step) in p.steps.iter().enumerate() {
        let mut line = vec![Span::styled(format!("{:>2}  ", i + 1), bold(AMBER))];
        line.extend(spans(&markdown(step).segs));
        out.extend(wrap(line, width, 4));
    }
    if !p.files.is_empty() {
        out.extend([Line::raw(""), section("FILES", "", w)]);
        out.extend(p.files.iter().map(|x| Line::styled(format!("    {}", short_path(x, width - 4)), fg(TEAL))));
    }
    if !p.risks.is_empty() {
        out.extend([Line::raw(""), section("WATCH OUT", "", w)]);
    }
    for r in &p.risks {
        let mut line = vec![Span::styled(" !  ", bold(RED))];
        line.extend(spans(&markdown(r).segs));
        out.extend(wrap(line, width, 4));
    }
    out
}

fn files(v: &View, m: &Mission, width: usize) -> Vec<Line<'static>> {
    let Some(r) = &m.report else {
        if m.files.is_empty() {
            return vec![Line::styled("No file changed yet.", fg(DIM))];
        }
        let mark = if m.stage == Stage::Writing { spinner(v) } else { "✎" };
        return m
            .files
            .iter()
            .map(|p| {
                Line::from(vec![
                    Span::styled(format!("{mark} "), fg(AMBER)),
                    Span::styled(short_path(p, width - 2), fg(TEAL)),
                ])
            })
            .collect();
    };
    let most = r.snapshot.files.iter().map(|x| x.added.unwrap_or(0) + x.removed.unwrap_or(0)).max().unwrap_or(1).max(1);
    r.snapshot.files.iter().map(|x| file_line(x, most, width)).collect()
}

/// `A src/new.rs            +30 −2  ▮▮▮▮▮▮▮▯▯▯`
fn file_line(x: &FileStat, most: u32, width: usize) -> Line<'static> {
    let (mark, color) = match x.status {
        'A' => ("new", TEAL),
        'D' => ("del", RED),
        _ => ("mod", AMBER),
    };
    let mut right = Vec::new();
    match (x.added, x.removed) {
        _ if x.symlink => right.push(Span::styled("symbolic link", fg(RED))),
        (Some(a), Some(d)) => {
            right.push(Span::styled(format!("+{a}"), fg(TEAL)));
            right.push(Span::styled(format!(" −{d}  "), fg(RED)));
            let cells = |n: u32| ((n as f32 / most as f32) * 10.0).ceil() as usize;
            let plus = cells(a).min(10);
            let minus = cells(d).min(10 - plus);
            right.push(Span::styled("▮".repeat(plus), fg(TEAL)));
            right.push(Span::styled("▮".repeat(minus), fg(RED)));
            right.push(Span::styled("▯".repeat(10 - plus - minus), fg(RULE)));
        }
        _ => right.push(Span::styled("binary", fg(DIM))),
    }
    let path = magi_app::view::Row::one(x.path.clone(), magi_app::view::Ink::Text).text();
    let room = width.saturating_sub(5 + right.iter().map(|s| s.width()).sum::<usize>() + 2);
    let left = vec![
        Span::styled(format!("{mark}  "), bold(color)),
        Span::styled(short_path(&path.replace(char::is_control, " "), room), fg(TEXT)),
    ];
    ends(left, right, width)
}

pub(super) fn verdict_color(v: Verdict) -> Color {
    match v {
        Verdict::Approve => TEAL,
        Verdict::Changes => AMBER,
        Verdict::Reject => RED,
    }
}

fn review(m: &Mission, width: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let w = width as u16;
    if let Some(r) = &m.report
        && let Some(note) = &r.note
    {
        out.extend(wrap(vec![Span::styled(note.clone(), fg(AMBER))], width, 0));
        out.push(Line::raw(""));
    }
    if let Some(ruling) = &m.ruling {
        let color = if ruling.is_veto() { CRIMSON } else { TEAL };
        out.push(section("SEELE", &seele::describe(&m.alarms), w));
        let head = Span::styled(format!("{} {}  ", ruling.kanji(), ruling.label().to_lowercase()), bold(color));
        out.extend(wrap(vec![head, Span::styled(ruling.reason().to_string(), fg(SOFT))], width, 0));
        out.push(Line::raw(""));
    }
    let name = m.casting.as_ref().map_or("reviewer", |c| c.crew.reviewer.id.name());
    for (round, r) in m.reviews.iter().rev() {
        out.push(section(&format!("ROUND {round}"), name, w));
        let head = Span::styled(
            format!("{} {}  ", r.verdict.kanji(), r.verdict.label().to_lowercase()),
            bold(verdict_color(r.verdict)),
        );
        out.extend(wrap(vec![head, Span::styled(r.summary.clone(), fg(SOFT))], width, 0));
        for i in &r.issues {
            let color = match i.severity {
                Severity::High => RED,
                Severity::Medium => AMBER,
                Severity::Low => DIM,
            };
            out.push(Line::raw(""));
            out.push(fit(
                Line::from(vec![badge(i.severity.label(), color), Span::styled(format!(" {}", i.place()), bold(TEXT))]),
                width,
            ));
            let mut line = vec![Span::raw("  ")];
            line.extend(spans(&markdown(&i.problem).segs));
            out.extend(wrap(line, width, 2));
        }
        out.push(Line::raw(""));
    }
    if let Some(r) = &m.report {
        out.push(section("WHAT THE WRITER SAYS", r.crew.writer.id.name(), w));
        for l in r.summary.lines().filter(|l| !l.trim_start().starts_with("```")) {
            let row = markdown(l);
            out.extend(wrap(spans(&row.segs), width, row.hang as usize));
        }
    }
    if out.is_empty() {
        out.push(Line::styled("The review appears here when the reviewer is done.", fg(DIM)));
    }
    out
}

fn diff(f: &mut Frame, m: &Mission, area: Rect) -> usize {
    let height = area.height as usize;
    let max = m.diff.len().saturating_sub(height);
    let at = m.scroll.min(max);
    let lines: Vec<Line<'static>> =
        m.diff.iter().skip(at).take(height).map(|d| diff_line(d, area.width as usize)).collect();
    f.render_widget(Paragraph::new(lines), area);
    if max > 0 {
        super::widgets::scrollbar(f, area, m.diff.len(), at);
    }
    max
}

fn diff_line(d: &DiffLine, width: usize) -> Line<'static> {
    let full = |mut line: Line<'static>, bg: Color| {
        let pad = width.saturating_sub(line.width());
        line.spans.push(Span::raw(" ".repeat(pad)));
        line.patch_style(Style::new().bg(bg))
    };
    let number = |n: Option<u32>| n.map_or("     ".to_string(), |n| format!("{n:>4} "));
    let body = |sign: &str, color: Color| {
        Line::from(vec![
            Span::styled(format!("{}{}", number(d.old), number(d.new)), fg(DIM)),
            Span::styled(format!("{sign} "), bold(color)),
            Span::styled(truncate(&d.text, width.saturating_sub(12)), fg(if color == DIM { SOFT } else { TEXT })),
        ])
    };
    match d.kind {
        DiffKind::File => {
            full(Line::styled(format!(" {}", short_path(&d.text, width.saturating_sub(2))), bold(AMBER)), RAISED)
        }
        DiffKind::Hunk => {
            let at = d.new.unwrap_or(0);
            fit(Line::styled(format!("          ⋯ line {at} {}", d.text), fg(VIOLET)), width)
        }
        DiffKind::Added => full(body("+", TEAL), mix(BG, TEAL, 0.13)),
        DiffKind::Removed => full(body("−", RED), mix(BG, RED, 0.15)),
        DiffKind::Context => body(" ", DIM),
        DiffKind::Note => Line::styled(format!("          {}", truncate(&d.text, width.saturating_sub(10))), fg(DIM)),
    }
}

/// Two lines: how it went (or what is going on), and the keys.
fn decision(v: &View, m: &Mission, width: usize) -> Vec<Line<'static>> {
    let mut keys = Vec::new();
    let state = match &m.report {
        None => {
            if m.cancelling() {
                vec![Span::styled("cancelling: stopping the CLI and removing the copy…", fg(RED))]
            } else {
                keys.extend(if m.confirm {
                    key("x", "press again to cancel: the copy goes away", RED)
                } else {
                    key("x", "cancel", DIM)
                });
                working(v, m)
            }
        }
        Some(r) => {
            if m.confirm {
                keys.extend(key("x", "press again to discard the work", RED));
            } else {
                keys.extend(if r.clean_approval() {
                    key("a", "apply to the project", TEAL)
                } else {
                    key("!", "apply anyway", RED)
                });
                keys.extend(key("k", "keep the copy", DIM));
                keys.extend(key("x", "discard", DIM));
            }
            if m.refused {
                let who = if m.ruling.as_ref().is_some_and(|x| x.is_veto()) {
                    "SEELE vetoed it"
                } else {
                    "the reviewer did not approve it"
                };
                vec![Span::styled(format!("not applied: {who}. Press ! if you want it anyway"), bold(RED))]
            } else {
                verdicts(r)
            }
        }
    };
    let hide = if m.running() { "hide" } else { "later" };
    keys.extend(key("Esc", hide, DIM));
    vec![fit(Line::from(state), width), fit(Line::from(keys), width)]
}

fn working(v: &View, m: &Mission) -> Vec<Span<'static>> {
    let crew = m.casting.as_ref().map(|c| &c.crew);
    let who = match m.stage {
        Stage::Planning => crew.and_then(|c| c.planner.as_ref()),
        Stage::Writing => crew.map(|c| &c.writer),
        Stage::Reviewing => crew.map(|c| &c.reviewer),
        _ => None,
    };
    let mut out = vec![Span::styled(format!("{} ", spinner(v)), bold(AMBER))];
    if let Some(n) = who {
        out.push(Span::styled(n.id.name(), bold(node_color(n.id))));
        out.push(Span::styled(format!(" ({}) is ", n.backend.label()), fg(SOFT)));
    }
    out.push(Span::styled(doing(m.stage), fg(SOFT)));
    if m.stage == Stage::Writing && !m.files.is_empty() {
        let n = m.files.len();
        out.push(Span::styled(format!(" · {n} file{} changed", if n == 1 { "" } else { "s" }), fg(DIM)));
    }
    out
}

fn verdicts(r: &Report) -> Vec<Span<'static>> {
    let mut out = match &r.review {
        Some(x) => vec![
            Span::styled(format!("{} ", x.verdict.kanji()), bold(verdict_color(x.verdict))),
            Span::styled(r.crew.reviewer.id.name(), bold(node_color(r.crew.reviewer.id))),
            Span::styled(format!(" {}", x.verdict.label().to_lowercase()), fg(verdict_color(x.verdict))),
        ],
        None => vec![Span::styled("nobody reviewed this", bold(RED))],
    };
    match &r.ruling {
        Some(s) if s.is_veto() => out.push(Span::styled(" · SEELE vetoes it", bold(CRIMSON))),
        Some(_) => out.push(Span::styled(" · SEELE does not object", fg(TEAL))),
        None => {}
    }
    out.push(Span::styled(format!(" · {}", r.stat()), fg(SOFT)));
    out.push(Span::styled(" · applying never commits", fg(DIM)));
    out
}
