//! The six pages of a mission: what happened, who works and why, the plan, the files,
//! what tests, reviews and audits found, the diff.

use super::View;
use super::mission::{clock, verdict_color};
use super::text::{ends, fit, row_lines, spans, truncate, wrap};
use super::widgets::{badge, scrollbar, scrolled, section, short_path, spinner};
use crate::theme::*;
use magi_angels::Angel;
use magi_app::view::markdown;
use magi_app::{AgentRun, Mission, Stage, Tab, dispatch};
use magi_council::{NodeId, seele};
use magi_mission::audit::{self, Audit, Extent, Found};
use magi_mission::diff::{DiffKind, DiffLine};
use magi_mission::memory;
use magi_mission::past::{self, Now, Past};
use magi_mission::{FileStat, Issue, Severity, Trial};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

type Lines = Vec<Line<'static>>;

/// Returns how far the page can scroll.
pub(super) fn draw(f: &mut Frame, v: &View, m: &Mission, area: Rect) -> usize {
    let width = area.width as usize;
    let lines = match m.tab {
        // The diff is never wrapped, so only the visible lines are built.
        Tab::Diff if !m.diff.is_empty() => return diff(f, m, area),
        Tab::Diff if m.stage == Stage::Ready => dim("Nothing changed: there is no diff."),
        Tab::Diff => dim("The diff appears here when the work is ready."),
        Tab::Activity => activity(m, width),
        Tab::Angels => angels(v, m, width),
        Tab::Plan => plan(m, width),
        Tab::Files => files(v, m, width),
        Tab::Review => review(m, width),
    };
    scrolled(f, area, lines, m.scroll)
}

fn dim(text: &'static str) -> Lines {
    vec![Line::styled(text, fg(DIM))]
}

/// A blank line between one thing and the next.
fn gap(out: &mut Lines) {
    if !out.is_empty() {
        out.push(Line::raw(""));
    }
}

/// `src/auth.rs:12 login(): …`: how agents write a fact, with its place in evidence.
fn fact(lead: Span<'static>, text: &str, width: usize) -> Lines {
    let hang = lead.width();
    let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
    let mut line = vec![lead];
    if first.contains(['/', '.']) && first.chars().any(char::is_alphanumeric) && !first.ends_with('.') {
        line.push(Span::styled(format!("{first} "), fg(TEAL)));
        line.extend(spans(&markdown(rest).segs));
    } else {
        line.extend(spans(&markdown(text).segs));
    }
    wrap(line, width, hang)
}

fn activity(m: &Mission, width: usize) -> Lines {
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
fn record(m: &Mission, width: usize) -> Lines {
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

/// Metatron's analysis, then every agent: which archangel, where, on what, at what cost.
fn angels(v: &View, m: &Mission, width: usize) -> Lines {
    let Some(c) = &m.casting else {
        return dim("METATRON is reading the request: who does what, and why, appears here.");
    };
    let mut out: Lines = dispatch::rows(c).iter().flat_map(|r| row_lines(r, width)).collect();
    gap(&mut out);
    let total = if m.tokens.is_zero() { String::new() } else { m.tokens.label() };
    out.push(section("AGENTS", &total, width as u16));
    for a in &m.agents {
        let mark = match (&a.error, a.at_work()) {
            (_, true) => Span::styled(spinner(v), bold(AMBER)),
            (Some(_), _) => Span::styled("✕", bold(RED)),
            _ => Span::styled("✓", bold(TEAL)),
        };
        out.push(agent(mark, a.angel, a.node, &a.model, &a.task, Some(a), width));
        if let Some(e) = &a.error {
            out.extend(wrap(vec![Span::raw("  "), Span::styled(e.clone(), fg(RED))], width, 2));
        }
    }
    for a in c.crew.all().filter(|a| m.agents.iter().all(|r| r.angel != a.angel)) {
        let note = match (a.angel, m.running()) {
            (Angel::Raphael, true) => "only if something is wrong",
            (Angel::Raphael, false) => "nothing to fix",
            (_, true) => "waiting",
            _ => "not called",
        };
        out.push(agent(Span::styled("○", fg(DIM)), a.angel, a.id(), &a.node.backend.label(), note, None, width));
    }
    out
}

/// `✓ MICHAEL  MELCHIOR-1   claude opus  the code              12.3k→850  02:14`
fn agent(
    mark: Span<'static>,
    angel: Angel,
    node: NodeId,
    model: &str,
    task: &str,
    run: Option<&AgentRun>,
    width: usize,
) -> Line<'static> {
    let mut right = Vec::new();
    if let Some(a) = run {
        if !a.tokens.is_zero() {
            right.push(Span::styled(format!("{}  ", a.tokens.short()), fg(DIM)));
        }
        right.push(Span::styled(clock(a.elapsed()), fg(SOFT)));
    }
    let left = vec![
        mark,
        Span::styled(format!(" {:<9}", angel.name()), bold(TEXT)),
        Span::styled(format!("{:<13}", node.name()), bold(node_color(node))),
        Span::styled(format!("{:<13}", truncate(model, 12)), fg(SOFT)),
        Span::styled(task.to_string(), fg(TEXT)),
    ];
    ends(left, right, width)
}

/// What Uriel found.
fn findings(m: &Mission, width: usize, out: &mut Lines) {
    for x in &m.findings {
        gap(out);
        let title = format!("WHAT {} FOUND", Angel::Uriel.name());
        out.push(section(&title, &format!("{} · {}", x.focus, x.by.name()), width as u16));
        for f in &x.facts {
            out.extend(fact(Span::styled("  · ", fg(DIM)), f, width));
        }
    }
}

/// What was missing on the way, and how it was settled: the plan follows from it.
fn settled(m: &Mission, width: usize, out: &mut Lines) {
    if m.settled.is_empty() {
        return;
    }
    out.push(section("SETTLED ON THE WAY", "what the archangels lacked", width as u16));
    for s in &m.settled {
        let line = vec![
            Span::styled("  · ", fg(DIM)),
            Span::styled(format!("{} ", s.angel.name()), bold(node_color(s.node))),
            Span::styled(s.line(), fg(TEXT)),
        ];
        out.extend(wrap(line, width, 4));
    }
}

fn plan(m: &Mission, width: usize) -> Lines {
    let Some(p) = &m.plan else {
        let why = match &m.casting {
            Some(c) if c.crew.michael.is_none() => "Nothing is written here: there is no plan.",
            Some(c) if c.crew.gabriel.is_none() => "The request went straight to the writer, who plans it too.",
            _ if m.stage <= Stage::Planning => "The plan appears here as soon as Gabriel is done.",
            _ => "There is no plan: the writer worked from the request.",
        };
        let mut out = dim(why);
        if !m.settled.is_empty() {
            gap(&mut out);
            settled(m, width, &mut out);
        }
        findings(m, width, &mut out);
        return out;
    };
    let mut out = Vec::new();
    settled(m, width, &mut out);
    gap(&mut out);
    out.extend(wrap(vec![Span::styled(p.approach.clone(), fg(TEXT))], width, 0));
    let w = width as u16;
    let mut n = 0;
    for (i, part) in p.parts.iter().enumerate() {
        let title = if p.parts.len() > 1 { format!("PART {}", i + 1) } else { "STEPS".to_string() };
        out.extend([Line::raw(""), section(&title, if p.parts.len() > 1 { &part.title } else { "" }, w)]);
        for step in &part.steps {
            n += 1;
            out.extend(fact(Span::styled(format!("{n:>2}  "), bold(AMBER)), step, width));
        }
    }
    if !p.risks.is_empty() {
        out.extend([Line::raw(""), section("WATCH OUT", "", w)]);
    }
    for r in &p.risks {
        out.extend(fact(Span::styled(" !  ", bold(RED)), r, width));
    }
    findings(m, width, &mut out);
    out
}

fn files(v: &View, m: &Mission, width: usize) -> Lines {
    let Some(r) = &m.report else {
        if m.files.is_empty() {
            return dim("No file changed yet.");
        }
        let mark = if m.stage == Stage::Writing { spinner(v) } else { "✎" };
        let line = |p: &String| {
            Line::from(vec![
                Span::styled(format!("{mark} "), fg(AMBER)),
                Span::styled(short_path(p, width - 2), fg(TEAL)),
            ])
        };
        return m.files.iter().map(line).collect();
    };
    if !r.has_work() {
        return dim("No file changed.");
    }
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
    let room = width.saturating_sub(5 + right.iter().map(|s| s.width()).sum::<usize>() + 2);
    let left = vec![
        Span::styled(format!("{mark}  "), bold(color)),
        Span::styled(short_path(&shown.replace(char::is_control, " "), room), fg(TEXT)),
    ];
    ends(left, right, width)
}

pub(super) fn trial_color(t: &Trial) -> Color {
    match t.good() {
        Some(false) => RED,
        Some(true) => TEAL,
        None => AMBER,
    }
}

/// `▌high▐ src/auth.rs:40`, then the problem and what to do about it.
fn issue(i: &Issue, muted: bool, width: usize, out: &mut Lines) {
    let color = match i.severity {
        _ if muted => DIM,
        Severity::High => RED,
        Severity::Medium => AMBER,
        Severity::Low => DIM,
    };
    out.push(Line::raw(""));
    let place = Span::styled(format!(" {}", i.place()), if muted { fg(DIM) } else { bold(TEXT) });
    out.push(fit(Line::from(vec![badge(i.severity.label(), color), place]), width));
    let mut line = vec![Span::raw("  ")];
    line.extend(spans(&markdown(&i.problem).segs));
    out.extend(wrap(line, width, 2));
    if !i.fix.is_empty() {
        let mut line = vec![Span::styled("  → ", fg(TEAL))];
        line.extend(spans(&markdown(&i.fix).segs));
        out.extend(wrap(line, width, 4));
    }
}

/// What the auditors found, who checked it, and what they looked at.
fn audited(a: &Audit, width: usize, out: &mut Lines) {
    let w = width as u16;
    out.push(section("AUDIT", &a.headline(), w));
    for f in &a.found {
        issue(&f.issue, f.refuted(), width, out);
        out.extend(wrap(checked(f), width, 4));
    }
    // Nothing found where nobody looked is no news.
    if a.found.is_empty() && a.whole() {
        let new = if a.past.is_empty() { "" } else { " new" };
        out.push(Line::styled(format!("The auditors examined everything and found nothing{new}."), fg(TEAL)));
    }
    if !a.past.is_empty() {
        gap(out);
        out.push(section("KNOWN BEFORE", "what earlier missions had found, looked at again", w));
    }
    for p in a.past.iter().filter(|p| p.now != Now::Untold) {
        issue(&p.issue, p.now != Now::Still, width, out);
        out.extend(wrap(looked_at_again(p), width, 4));
    }
    if let Some(untold) = past::untold(&a.past) {
        out.push(Line::raw(""));
        let line = vec![
            Span::styled(Now::Untold.label(), bold(DIM)),
            Span::styled(format!(": {untold} · :project lists them"), fg(DIM)),
        ];
        out.extend(wrap(line, width, 2));
    }
    gap(out);
    examined(&a.reports, &a.missing, width, out);
}

/// `  confirmed by CASPER-3: …`
fn checked(f: &Found) -> Vec<Span<'static>> {
    let mut line = vec![Span::raw("  ")];
    match &f.check {
        Some(c) => {
            let color = match c.verdict {
                audit::Verdict::Confirmed => TEAL,
                audit::Verdict::Refuted => DIM,
                audit::Verdict::Unsure => AMBER,
            };
            let note = if c.note.is_empty() { String::new() } else { format!(": {}", c.note) };
            line.push(Span::styled(c.verdict.label(), bold(color)));
            line.push(Span::styled(format!(" by {}{note}", c.by.name()), fg(DIM)));
        }
        None => line.push(Span::styled("not checked by anybody else", fg(AMBER))),
    }
    line.push(Span::styled(format!(" · found by {}", f.by.name()), fg(DIM)));
    line
}

/// `  gone, says CASPER-3: …`
fn looked_at_again(p: &Past) -> Vec<Span<'static>> {
    let color = match p.now {
        Now::Still => AMBER,
        Now::Gone => TEAL,
        Now::Untold | Now::Aside => DIM,
    };
    let by = p.by.map(|id| format!(", says {}", id.name())).unwrap_or_default();
    let note = if p.note.is_empty() { String::new() } else { format!(": {}", p.note) };
    vec![Span::raw("  "), Span::styled(p.now.label(), bold(color)), Span::styled(format!("{by}{note}"), fg(DIM))]
}

fn examined(reports: &[audit::Report], missing: &[String], width: usize, out: &mut Lines) {
    if reports.is_empty() {
        return;
    }
    let extent = |e: Extent| {
        let color = match e {
            Extent::Whole => TEAL,
            Extent::Part => AMBER,
            Extent::Nothing => RED,
        };
        Span::styled(e.label(), bold(color))
    };
    out.push(section("EXAMINED", "what each auditor looked at, and what it left out", width as u16));
    for r in reports {
        let line = vec![
            Span::styled(r.by.name(), bold(node_color(r.by))),
            Span::styled(format!(" {} · ", r.area), fg(TEXT)),
            extent(r.extent),
            Span::styled(format!(": {}", r.covered), fg(SOFT)),
        ];
        out.extend(wrap(line, width, 2));
    }
    for area in missing {
        let line = vec![
            Span::styled(format!("{area} · "), fg(TEXT)),
            extent(Extent::Nothing),
            Span::styled(": its auditor gave no report", fg(SOFT)),
        ];
        out.extend(wrap(line, width, 2));
    }
    out.push(Line::raw(""));
}

/// What the mission would remember, whole: the user says yes to this too.
fn notes(m: &Mission, width: usize, out: &mut Lines) {
    let Some(proposed) = m.report.as_ref().map(|r| &r.notes).filter(|n| !n.is_empty()) else { return };
    let how = if m.has_notes() { "they go in with the work; n leaves them out" } else { "" };
    out.push(section("NOTES FOR THE NEXT WORK", how, width as u16));
    for p in proposed {
        let color = if p.label() == "removed" { RED } else { TEAL };
        let mut line = vec![
            Span::styled(format!("{:<10}", p.label()), fg(color)),
            Span::styled(format!("{}  ", p.name), bold(TEXT)),
        ];
        line.extend(spans(&markdown(&p.text()).segs));
        out.extend(wrap(line, width, 10));
    }
    out.push(Line::raw(""));
}

fn tests(t: &Trial, width: usize, out: &mut Lines) {
    out.push(section("TESTS", Angel::Remiel.name(), width as u16));
    out.extend(wrap(vec![Span::styled(t.headline(), bold(trial_color(t)))], width, 0));
    if !t.covered.is_empty() {
        out.extend(wrap(vec![Span::styled(t.covered.clone(), fg(SOFT))], width, 0));
    }
    t.found.iter().for_each(|i| issue(i, false, width, out));
    let output = t.output();
    if !output.is_empty() {
        out.push(Line::raw(""));
        for l in output {
            out.extend(wrap(vec![Span::raw("  "), Span::styled(l, fg(RED))], width, 4));
        }
    }
    out.push(Line::raw(""));
}

fn review(m: &Mission, width: usize) -> Lines {
    let mut out = Vec::new();
    let w = width as u16;
    for p in m.report.iter().flat_map(|r| &r.problems) {
        out.extend(wrap(vec![Span::styled(p.clone(), fg(AMBER))], width, 0));
        out.push(Line::raw(""));
    }
    // The usual look that found nothing is not worth a word.
    if let Some(ruling) = m.ruling.as_ref().filter(|r| r.is_veto() || !seele::routine(&m.alarms)) {
        let color = if ruling.is_veto() { CRIMSON } else { TEAL };
        out.push(section("SEELE", &seele::describe(&m.alarms), w));
        let head = Span::styled(format!("{} {}  ", ruling.kanji(), ruling.label().to_lowercase()), bold(color));
        out.extend(wrap(vec![head, Span::styled(ruling.reason().to_string(), fg(SOFT))], width, 0));
        out.push(Line::raw(""));
    }
    notes(m, width, &mut out);
    match m.report.as_ref().and_then(|r| r.audit.as_ref()) {
        Some(a) => audited(a, width, &mut out),
        // Not checked by the others yet.
        None => {
            for r in &m.audited {
                out.push(section("FOUND SO FAR", &format!("{} · {}", r.area, r.by.name()), w));
                r.issues.iter().for_each(|i| issue(i, false, width, &mut out));
                out.push(Line::raw(""));
            }
        }
    }
    if let Some(t) = &m.trial {
        tests(t, width, &mut out);
    }
    for (round, by, r) in m.reviews.iter().rev() {
        out.push(section(&format!("ROUND {round}"), &format!("{} of {}", Angel::Raguel.name(), by.name()), w));
        let verdict = format!("{} {}  ", r.verdict.kanji(), r.verdict.label().to_lowercase());
        let head = Span::styled(verdict, bold(verdict_color(r.verdict)));
        out.extend(wrap(vec![head, Span::styled(r.summary.clone(), fg(SOFT))], width, 0));
        r.issues.iter().for_each(|i| issue(i, false, width, &mut out));
        out.push(Line::raw(""));
    }
    for said in m.report.iter().flat_map(|r| r.said.iter().rev()) {
        out.push(section(&format!("WHAT {} SAYS", said.angel.name()), said.by.name(), w));
        // What it proposes to remember has its own place, above.
        for l in said.text.lines().filter(|l| !l.trim_start().starts_with("```") && !memory::proposes(l)) {
            let row = markdown(l);
            out.extend(wrap(spans(&row.segs), width, row.hang as usize));
        }
        out.push(Line::raw(""));
    }
    if out.is_empty() { dim("What tests, reviews and audits find appears here.") } else { out }
}

fn diff(f: &mut Frame, m: &Mission, area: Rect) -> usize {
    let height = area.height as usize;
    let max = m.diff.len().saturating_sub(height);
    let at = m.scroll.min(max);
    let lines: Lines = m.diff.iter().skip(at).take(height).map(|d| diff_line(d, area.width as usize)).collect();
    f.render_widget(Paragraph::new(lines), area);
    if max > 0 {
        scrollbar(f, area, m.diff.len(), at);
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
