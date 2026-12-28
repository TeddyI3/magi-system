//! A mission on the whole page: the request, where it stands, the six pages (in `pages`)
//! and, at the end, the decision.

use super::pages;
use super::text::{fit, truncate, wrap};
use super::widgets::{key, rule, spinner};
use super::{View, page_title};
use crate::theme::*;
use magi_angels::{Angel, Course};
use magi_app::{Mission, Stage, Tab};
use magi_mission::{Report, Verdict};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::time::Duration;

/// What the mission is doing, in a few words: the archangels at work say it best.
pub(super) fn doing(m: &Mission) -> &'static str {
    match m.stage {
        Stage::Preparing => "preparing",
        Stage::Casting => "METATRON weighs the request",
        Stage::Supervising => "SEELE is looking",
        Stage::Ready => "ready",
        _ => m.at_work().last().map_or("working", |a| m.verb(a.angel)),
    }
}

/// What an archangel has done, once it is back.
pub(super) fn did(m: &Mission, a: Angel) -> &'static str {
    match a {
        Angel::Uriel => "explored",
        Angel::Gabriel => "planned",
        Angel::Michael => "written",
        Angel::Raphael => "fixed",
        Angel::Remiel => "tested",
        Angel::Raguel if m.course() == Course::Audit => "audited",
        Angel::Raguel => "reviewed",
    }
}

pub(super) fn clock(d: Duration) -> String {
    format!("{:02}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
}

/// The steps of a mission, by what it is for.
fn path(course: Course) -> &'static [(&'static str, Stage)] {
    match course {
        Course::Create => &[
            ("roles", Stage::Casting),
            ("explore", Stage::Exploring),
            ("plan", Stage::Planning),
            ("write", Stage::Writing),
            ("test", Stage::Testing),
            ("review", Stage::Reviewing),
            ("decide", Stage::Ready),
        ],
        Course::Test => &[
            ("roles", Stage::Casting),
            ("explore", Stage::Exploring),
            ("test", Stage::Testing),
            ("review", Stage::Reviewing),
            ("report", Stage::Ready),
        ],
        Course::Audit => &[
            ("roles", Stage::Casting),
            ("audit", Stage::Auditing),
            ("check", Stage::Checking),
            ("report", Stage::Ready),
        ],
    }
}

/// `● roles ━━ ● explore ━━ ● plan ━━ ◐ write ━━ ○ test ━━ ○ review ━━ ○ decide`, or only
/// the marks and the current step if there is no room.
pub(super) fn steps(v: &View, m: &Mission, width: usize) -> Line<'static> {
    let crew = m.casting.as_ref().map(|c| &c.crew);
    let skips = |s: Stage| {
        crew.is_some_and(|c| match s {
            Stage::Exploring => c.uriel.is_empty(),
            Stage::Planning => c.gabriel.is_none(),
            Stage::Testing => c.remiel.is_none(),
            Stage::Reviewing => c.raguel.is_empty(),
            Stage::Checking => c.raguel.len() < 2,
            _ => false,
        })
    };
    let all = path(m.course());
    let now = match m.stage {
        // SEELE looks between the last step and the decision.
        Stage::Supervising => all[all.len() - 2].1,
        s => s.max(Stage::Casting),
    };
    let line = |link: &'static str, names: bool| {
        let mut out = Vec::new();
        for (i, &(name, stage)) in all.iter().enumerate() {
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
    let mut right = Vec::new();
    if !m.tokens.is_zero() {
        right.push(Span::styled(format!("tokens {}   ", m.tokens.short()), fg(DIM)));
    }
    right.push(Span::styled(clock(m.elapsed()), fg(if m.running() { SOFT } else { DIM })));
    f.render_widget(Paragraph::new(page_title("任務", format!("MISSION {}", m.label()), right, title.width)), title);
    f.render_widget(Paragraph::new(brief), request);
    f.render_widget(Paragraph::new(fit(steps(v, m, width), width)), stepper);
    tab_bar(f, m, tabs, line);
    let max = pages::draw(f, v, m, body);
    f.render_widget(Paragraph::new(rule(line2.width)), line2);
    f.render_widget(Paragraph::new(decision(v, m, width)), bottom);
    max
}

/// The pages, with what each one holds; the current one is underlined.
fn tab_bar(f: &mut Frame, m: &Mission, area: Rect, under: Rect) {
    let mut top = Vec::new();
    let mut line = Vec::new();
    let count = |n: usize| (n > 0).then(|| n.to_string());
    for (i, t) in Tab::ALL.into_iter().enumerate() {
        let here = t == m.tab;
        let note = match t {
            Tab::Activity => None,
            Tab::Angels => count(m.agents.len()),
            Tab::Plan => m.plan.as_ref().map(|p| p.steps().to_string()),
            Tab::Files => count(m.report.as_ref().map_or(m.files.len(), |r| r.snapshot.files.len())),
            Tab::Review => match m.report.as_ref().and_then(|r| r.audit.as_ref()) {
                Some(a) => count(a.standing().count()),
                None => m.verdict().map(|v| v.kanji().to_string()),
            },
            Tab::Diff => m
                .report
                .as_ref()
                .filter(|r| r.has_work())
                .map(|r| format!("+{} −{}", r.snapshot.added(), r.snapshot.removed())),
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

pub(super) fn verdict_color(v: Verdict) -> Color {
    match v {
        Verdict::Approve => TEAL,
        Verdict::Changes => AMBER,
        Verdict::Reject => RED,
    }
}

/// Two lines: how it went (or what is going on), and the keys.
fn decision(v: &View, m: &Mission, width: usize) -> Vec<Line<'static>> {
    let mut keys = Vec::new();
    if let Some(outcome) = &m.closed {
        let mut state = vec![Span::styled(format!("{outcome} · "), bold(AMBER))];
        match &m.report {
            Some(r) => state.extend(result(r)),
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
                if m.has_notes() {
                    keys.extend(key("n", "leave the notes out", DIM));
                }
                keys.extend(key("k", "keep the copy", DIM));
                keys.extend(key("x", "discard", DIM));
            }
            if let Some(why) = r.objection().filter(|_| m.refused) {
                vec![Span::styled(format!("not applied: {why}. Press ! if you want it anyway"), bold(RED))]
            } else {
                let mut out = result(r);
                out.push(Span::styled(" · applying never commits", fg(DIM)));
                out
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
        [a] => out.push(Span::styled(format!(" is {}: {}", m.verb(a.angel), a.task), fg(SOFT))),
        _ => out.push(Span::styled(format!(" are {}", doing(m)), fg(SOFT))),
    }
    if m.stage == Stage::Writing && !m.files.is_empty() {
        let n = m.files.len();
        out.push(Span::styled(format!(" · {n} file{} changed", if n == 1 { "" } else { "s" }), fg(DIM)));
    }
    out
}

/// How it went: the reviewers, the tests, and SEELE only if it objects.
fn result(r: &Report) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    for (by, x) in &r.reviews {
        let color = verdict_color(x.verdict);
        out.push(Span::styled(format!("{} ", x.verdict.kanji()), bold(color)));
        out.push(Span::styled(by.name(), bold(node_color(*by))));
        out.push(Span::styled(format!(" {} · ", x.verdict.label().to_lowercase()), fg(color)));
    }
    if r.reviews.is_empty() && r.has_work() {
        out.push(Span::styled("nobody reviewed this · ", bold(RED)));
    }
    if let Some(t) = r.trial.as_ref().filter(|_| r.course == Course::Create) {
        out.push(Span::styled(format!("{} · ", t.label()), fg(pages::trial_color(t))));
    }
    if r.ruling.as_ref().is_some_and(|s| s.is_veto()) {
        out.push(Span::styled("SEELE objects · ", bold(CRIMSON)));
    }
    out.push(Span::styled(r.stat(), fg(SOFT)));
    out
}
