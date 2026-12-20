//! A mission, page by page: the request, where it stands, and six pages (activity,
//! angels, plan, files, review, diff). At the end, the decision.

use super::text::{ends, fit, spans, truncate, wrap};
use super::widgets::{badge, key, rule, scrolled, section, short_path, spinner};
use super::{View, page_title};
use crate::theme::*;
use magi_angels::Angel;
use magi_app::view::markdown;
use magi_app::{Mission, Stage, Tab};
use magi_council::{NodeId, seele};
use magi_mission::diff::{DiffKind, DiffLine};
use magi_mission::{FileStat, Report, Severity, Verdict};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::time::Duration;

/// What the mission is doing, in one word: the archangels at work say it best.
pub(super) fn doing(m: &Mission) -> &'static str {
    match m.stage {
        Stage::Preparing => "preparing",
        Stage::Casting => "giving out the archangels",
        Stage::Supervising => "SEELE is looking",
        Stage::Ready => "ready",
        _ => m.at_work().last().map_or("working", |a| a.angel.doing()),
    }
}

/// What an archangel has done, once it is back.
pub(super) fn did(a: Angel) -> &'static str {
    match a {
        Angel::Uriel => "explored",
        Angel::Gabriel => "planned",
        Angel::Michael => "written",
        Angel::Raphael => "fixed",
        Angel::Remiel => "tested",
        Angel::Raguel => "reviewed",
    }
}

pub(super) fn clock(d: Duration) -> String {
    format!("{:02}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
}

/// `● roles ━━ ● explore ━━ ● plan ━━ ◐ write ━━ ○ test ━━ ○ review ━━ ○ decide`, or only
/// the marks and the current step if there is no room.
pub(super) fn steps(v: &View, m: &Mission, width: usize) -> Line<'static> {
    let crew = m.casting.as_ref().map(|c| &c.crew);
    let skips = |s: Stage| match s {
        Stage::Exploring => crew.is_some_and(|c| c.uriel.is_empty()),
        Stage::Planning => crew.is_some_and(|c| c.gabriel.is_none()),
        Stage::Testing => crew.is_some_and(|c| c.remiel.is_none()),
        _ => false,
    };
    let all = [
        ("roles", Stage::Casting),
        ("explore", Stage::Exploring),
        ("plan", Stage::Planning),
        ("write", Stage::Writing),
        ("test", Stage::Testing),
        ("review", Stage::Reviewing),
        ("decide", Stage::Ready),
    ];
    // SEELE looks between the review and the decision.
    let now = if m.stage == Stage::Supervising { Stage::Reviewing } else { m.stage.max(Stage::Casting) };
    let line = |link: &'static str, names: bool| {
        let mut out = Vec::new();
        for (i, (name, stage)) in all.into_iter().enumerate() {
            let (mark, style) = if skips(stage) {
                ("–", fg(DIM))
            } else if stage < now {
                ("●", fg(TEAL))
            } else if stage == now {
                (if m.running() { spinner(v) } else { "◆" }, bold(AMBER))
            } else {
                ("○", fg(DIM))
            };
            if i > 0 {
                out.push(Span::styled(link, fg(if stage <= now { mix(BG, TEAL, 0.6) } else { RULE })));
            }
            let again = names && stage == Stage::Writing && m.round > 1;
            out.push(Span::styled(
                match (names, again) {
                    (true, true) => format!("{mark} {name} {}/{}", m.round, m.rounds),
                    (true, false) => format!("{mark} {name}"),
                    _ => mark.to_string(),
                },
                style,
            ));
        }
        if !names && let Some((name, _)) = all.iter().find(|(_, s)| *s == now) {
            out.push(Span::styled(format!("  {name}"), bold(AMBER)));
        }
        Line::from(out)
    };
    [line(" ━━ ", true), line(" ", true)].into_iter().find(|l| l.width() <= width).unwrap_or_else(|| line("━", false))
}

/// Returns how far the page can scroll.
pub(super) fn draw(f: &mut Frame, v: &View, area: Rect) -> usize {
    let Some(m) = v.app.shown() else { return 0 };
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
    f.render_widget(Paragraph::new(page_title("任務", format!("MISSION {}", m.label()), time, title.width)), title);
    f.render_widget(Paragraph::new(brief), request);
    f.render_widget(Paragraph::new(fit(steps(v, m, width), width)), stepper);
    tab_bar(f, m, tabs, line);

    let max = match m.tab {
        // The diff is never wrapped, so only the visible lines are built.
        Tab::Diff if !m.diff.is_empty() => diff(f, m, body),
        tab => {
            let lines = match tab {
                Tab::Activity => activity(m, width),
                Tab::Angels => angels(v, m, width, body.height as usize),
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
            Tab::Angels => (!m.agents.is_empty()).then(|| m.agents.len().to_string()),
            Tab::Plan => m.plan.as_ref().map(|p| p.steps().to_string()),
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
    if !m.record.is_empty() {
        return record(m, width);
    }
    let mut out = Vec::new();
    for entry in &m.timeline {
        let time = chrono::DateTime::<chrono::Local>::from(entry.at).format("%H:%M:%S").to_string();
        let mut line = vec![Span::styled(format!("{time}  "), fg(DIM))];
        line.extend(spans(&entry.row.segs));
        out.extend(wrap(line, width, 10));
    }
    if let Some(copy) = m.copy.as_ref().filter(|_| m.closed.is_none()) {
        out.push(Line::raw(""));
        out.extend(wrap(vec![Span::styled(format!("copy      {}", copy.display()), fg(DIM))], width, 10));
    }
    out
}

/// A mission of an earlier session: its report as the archive keeps it, in Markdown.
fn record(m: &Mission, width: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    for line in &m.record {
        let span = if let Some(title) = line.strip_prefix("## ").or_else(|| line.strip_prefix("### ")) {
            Span::styled(title.to_string(), bold(AMBER))
        } else if let Some(title) = line.strip_prefix("# ") {
            Span::styled(title.to_string(), bold(TEXT))
        } else {
            Span::styled(line.clone(), fg(SOFT))
        };
        out.extend(wrap(vec![span], width, 2));
    }
    out
}

/// Every archangel with the agents that played it: where, on what, for how long. The
/// blank lines go if without them everything is in sight.
fn angels(v: &View, m: &Mission, width: usize, height: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let w = width as u16;
    let room = width.saturating_sub(2 + 2 + 13 + 14 + 7);
    let row = |mark: Span<'static>, id: NodeId, model: &str, task: &str, time: String| {
        let left = vec![
            Span::raw("  "),
            mark,
            Span::styled(format!(" {:<13}", id.name()), bold(node_color(id))),
            Span::styled(format!("{:<14}", truncate(model, 13)), fg(SOFT)),
            Span::styled(truncate(task, room), fg(TEXT)),
        ];
        ends(left, vec![Span::styled(time, fg(DIM))], width)
    };
    for angel in Angel::ALL {
        out.push(section(angel.name(), &format!("{} · {}", angel.kana(), angel.trade()), w));
        let runs: Vec<_> = m.agents.iter().filter(|a| a.angel == angel).collect();
        for a in &runs {
            let mark = match (&a.error, a.at_work()) {
                (_, true) => Span::styled(spinner(v), bold(AMBER)),
                (Some(_), _) => Span::styled("✕", bold(RED)),
                _ => Span::styled("✓", bold(TEAL)),
            };
            out.push(row(mark, a.node, &a.model, &a.task, clock(a.elapsed())));
            if let Some(e) = &a.error {
                out.extend(wrap(vec![Span::raw("    "), Span::styled(e.clone(), fg(RED))], width, 4));
            }
        }
        let cast: Vec<_> =
            m.casting.iter().flat_map(|c| c.crew.all()).filter(|a| a.angel == angel && runs.is_empty()).collect();
        for a in &cast {
            let note = match (angel, m.running()) {
                (Angel::Raphael, true) => "comes only if something is wrong",
                (Angel::Raphael, false) => "nothing to fix",
                (_, true) => "waiting",
                _ => "not called",
            };
            out.push(row(Span::styled("○", fg(DIM)), a.id(), &a.node.backend.label(), note, String::new()));
        }
        if runs.is_empty() && cast.is_empty() {
            let why = if m.casting.is_some() { "  not needed for this request" } else { "  not chosen yet" };
            out.push(Line::styled(why, fg(DIM)));
        }
        out.push(Line::raw(""));
    }
    out.pop();
    if out.len() > height {
        out.retain(|l| l.width() > 0);
    }
    out
}

/// `    path: why it matters`, with the path in evidence.
fn file_note(text: &str, width: usize) -> Vec<Line<'static>> {
    let (path, why) = text.split_once(": ").unwrap_or((text, ""));
    let mut line = vec![Span::raw("    "), Span::styled(path.to_string(), fg(TEAL))];
    if !why.is_empty() {
        line.push(Span::styled(format!("  {why}"), fg(SOFT)));
    }
    wrap(line, width, 6)
}

/// What Uriel found.
fn findings(m: &Mission, width: usize, out: &mut Vec<Line<'static>>) {
    for x in &m.findings {
        if !out.is_empty() {
            out.push(Line::raw(""));
        }
        out.push(section(
            &format!("WHAT {} FOUND", Angel::Uriel.name()),
            &format!("{} · {}", x.focus, x.by.name()),
            width as u16,
        ));
        out.extend(wrap(spans(&markdown(&x.summary).segs), width, 0));
        x.files.iter().for_each(|f| out.extend(file_note(f, width)));
        for n in &x.notes {
            let mut line = vec![Span::styled("  · ", fg(DIM))];
            line.extend(spans(&markdown(n).segs));
            out.extend(wrap(line, width, 4));
        }
    }
}

fn plan(m: &Mission, width: usize) -> Vec<Line<'static>> {
    let Some(p) = &m.plan else {
        let why = match &m.casting {
            Some(c) if c.crew.gabriel.is_none() => {
                "The request is small: it went straight to the writer, without a plan."
            }
            _ if m.stage <= Stage::Planning => "The plan appears here as soon as Gabriel is done.",
            _ => "There is no plan: the writer worked from the request.",
        };
        let mut out = vec![Line::styled(why, fg(DIM))];
        findings(m, width, &mut out);
        return out;
    };
    let mut out = wrap(vec![Span::styled(p.approach.clone(), fg(TEXT))], width, 0);
    let w = width as u16;
    let mut n = 0;
    for (i, part) in p.parts.iter().enumerate() {
        let title = if p.parts.len() > 1 { format!("PART {}", i + 1) } else { "STEPS".to_string() };
        out.extend([Line::raw(""), section(&title, if p.parts.len() > 1 { &part.title } else { "" }, w)]);
        for step in &part.steps {
            n += 1;
            let mut line = vec![Span::styled(format!("{n:>2}  "), bold(AMBER))];
            line.extend(spans(&markdown(step).segs));
            out.extend(wrap(line, width, 4));
        }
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
    findings(m, width, &mut out);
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
        'R' => ("mov", TEAL),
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
        _ if x.from.is_some() => right.push(Span::styled("moved", fg(DIM))),
        _ => right.push(Span::styled("binary", fg(DIM))),
    }
    let shown = match &x.from {
        Some(from) => format!("{from} → {}", x.path),
        None => x.path.clone(),
    };
    let path = magi_app::view::Row::one(shown, magi_app::view::Ink::Text).text();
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
    for p in m.report.iter().flat_map(|r| &r.problems) {
        out.extend(wrap(vec![Span::styled(p.clone(), fg(AMBER))], width, 0));
        out.push(Line::raw(""));
    }
    if let Some(ruling) = &m.ruling {
        let color = if ruling.is_veto() { CRIMSON } else { TEAL };
        out.push(section("SEELE", &seele::describe(&m.alarms), w));
        let head = Span::styled(format!("{} {}  ", ruling.kanji(), ruling.label().to_lowercase()), bold(color));
        out.extend(wrap(vec![head, Span::styled(ruling.reason().to_string(), fg(SOFT))], width, 0));
        out.push(Line::raw(""));
    }
    if let Some(t) = &m.trial {
        let color = match (t.ran, t.passed) {
            (false, _) => AMBER,
            (true, true) => TEAL,
            (true, false) => RED,
        };
        out.push(section("TESTS", Angel::Remiel.name(), w));
        let head = Span::styled(format!("{}  ", t.label()), bold(color));
        out.extend(wrap(vec![head, Span::styled(t.summary.clone(), fg(SOFT))], width, 0));
        for x in &t.failures {
            out.extend(wrap(vec![Span::styled("  ✕ ", bold(RED)), Span::styled(x.clone(), fg(SOFT))], width, 4));
        }
        out.push(Line::raw(""));
    }
    for (round, by, r) in m.reviews.iter().rev() {
        out.push(section(&format!("ROUND {round}"), &format!("{} of {}", Angel::Raguel.name(), by.name()), w));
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
    for said in m.report.iter().flat_map(|r| r.said.iter().rev()) {
        out.push(section(&format!("WHAT {} SAYS", said.angel.name()), said.by.name(), w));
        for l in said.text.lines().filter(|l| !l.trim_start().starts_with("```")) {
            let row = markdown(l);
            out.extend(wrap(spans(&row.segs), width, row.hang as usize));
        }
        out.push(Line::raw(""));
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
    if let Some(outcome) = &m.closed {
        let mut state = vec![Span::styled(format!("{outcome} · "), bold(AMBER))];
        match &m.report {
            Some(r) => state.extend(verdicts(r)),
            None => state.push(Span::styled("read from the archive", fg(DIM))),
        }
        keys.extend(key("Esc", "back", DIM));
        keys.push(Span::styled("   :missions lists them all", fg(DIM)));
        return vec![fit(Line::from(state), width), fit(Line::from(keys), width)];
    }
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
            if let Some(why) = r.objection().filter(|_| m.refused) {
                vec![Span::styled(format!("not applied: {why}. Press ! if you want it anyway"), bold(RED))]
            } else {
                verdicts(r)
            }
        }
    };
    let hide = if m.running() { "hide" } else { "later" };
    keys.extend(key("Esc", hide, DIM));
    vec![fit(Line::from(state), width), fit(Line::from(keys), width)]
}

/// Who is at work, and on what.
fn working(v: &View, m: &Mission) -> Vec<Span<'static>> {
    let mut out = vec![Span::styled(format!("{} ", spinner(v)), bold(AMBER))];
    let agents: Vec<_> = m.at_work().collect();
    for (i, a) in agents.iter().enumerate() {
        if i > 0 {
            out.push(Span::styled(" · ", fg(DIM)));
        }
        out.push(Span::styled(a.angel.name(), bold(node_color(a.node))));
        out.push(Span::styled(format!(" ({})", a.model), fg(SOFT)));
    }
    match agents.as_slice() {
        [] => out.push(Span::styled(doing(m), fg(SOFT))),
        [a] => out.push(Span::styled(format!(" is {}: {}", a.angel.doing(), a.task), fg(SOFT))),
        _ => out.push(Span::styled(format!(" are {}", doing(m)), fg(SOFT))),
    }
    if m.stage == Stage::Writing && !m.files.is_empty() {
        let n = m.files.len();
        out.push(Span::styled(format!(" · {n} file{} changed", if n == 1 { "" } else { "s" }), fg(DIM)));
    }
    out
}

fn verdicts(r: &Report) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    for (by, x) in &r.reviews {
        let color = verdict_color(x.verdict);
        out.push(Span::styled(format!("{} ", x.verdict.kanji()), bold(color)));
        out.push(Span::styled(by.name(), bold(node_color(*by))));
        out.push(Span::styled(format!(" {} · ", x.verdict.label().to_lowercase()), fg(color)));
    }
    if r.reviews.is_empty() {
        out.push(Span::styled("nobody reviewed this · ", bold(RED)));
    }
    if let Some(t) = &r.trial {
        let color = if t.failed() {
            RED
        } else if t.ran {
            TEAL
        } else {
            AMBER
        };
        out.push(Span::styled(format!("{} · ", t.label()), fg(color)));
    }
    match &r.ruling {
        Some(s) if s.is_veto() => out.push(Span::styled("SEELE vetoes it · ", bold(CRIMSON))),
        Some(_) => out.push(Span::styled("SEELE does not object · ", fg(TEAL))),
        None => {}
    }
    out.push(Span::styled(r.stat(), fg(SOFT)));
    out.push(Span::styled(" · applying never commits", fg(DIM)));
    out
}
