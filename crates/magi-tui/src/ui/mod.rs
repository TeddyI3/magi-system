//! The drawing. It reads the state of the [`App`] and never changes it.
//!
//! ```text
//! header                                    who we are, what is going on
//! main area                  │ council      transcript, mission or help
//! command line               │ panel
//! footer                                    the keys that work right now
//! ```
//!
//! - `transcript`, `prompt`: the shell
//! - `vote`: the council deciding on a command, on the whole screen
//! - `mission`, `pages`: a mission: its frame and its six pages
//! - `council`: the side panel (SEELE, the three nodes, the log)
//! - `help`: the keys and the commands
//! - `text`, `widgets`, `glyphs`: wrapping, hexagons, boxes, large writing

mod council;
mod glyphs;
mod help;
mod mission;
mod pages;
mod prompt;
pub(crate) mod text;
mod transcript;
mod vote;
mod widgets;

use crate::meters::Meters;
use crate::theme::*;
use magi_app::{App, Lamp, Stage};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use text::ends;
use widgets::{badge, spinner};

/// Below this width the council panel does not fit.
const PANEL_MIN_WIDTH: u16 = 104;
const PANEL_WIDTH: u16 = 46;
/// From this width on the panel gets a little more room.
const PANEL_WIDE_FROM: u16 = 130;
const MIN_WIDTH: u16 = 50;
const MIN_HEIGHT: u16 = 14;

/// What drawing needs: the app's state and the animation counter.
pub(crate) struct View<'a> {
    pub app: &'a App,
    pub tick: u64,
    pub meters: &'a Meters,
}

/// How far the contents can scroll: the app cannot know, it does not wrap lines.
#[derive(Default, Debug)]
pub(crate) struct Limits {
    pub transcript: Option<usize>,
    pub mission: Option<usize>,
}

pub fn draw(f: &mut Frame, app: &App, tick: u64, meters: &Meters) -> Limits {
    let v = View { app, tick, meters };
    let area = f.area();
    f.render_widget(Block::new().style(Style::new().bg(BG).fg(TEXT)), area);
    let mut limits = Limits::default();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text =
            format!("MAGI needs at least {MIN_WIDTH}×{MIN_HEIGHT}\nthis terminal is {}×{}", area.width, area.height);
        f.render_widget(Paragraph::new(text).style(fg(AMBER)).centered(), area);
        return limits;
    }
    // A vote takes the whole screen: nothing else matters until it is settled.
    if app.deliberation.is_some() && !app.help {
        vote::draw(f, &v, area);
        return limits;
    }
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(5), Constraint::Length(1)]).areas(area);
    header(f, &v, head);
    footer(f, &v, foot);

    // A line of air under the header, when there is room.
    let air = (body.height > 22) as u16;
    let side = app.screen.show_council && body.width >= PANEL_MIN_WIDTH && !app.help;
    let [main, panel] = if side {
        Layout::horizontal([
            Constraint::Min(40),
            Constraint::Length(if body.width >= PANEL_WIDE_FROM { PANEL_WIDTH + 8 } else { PANEL_WIDTH }),
        ])
        .areas(body)
    } else {
        [body, Rect::default()]
    };
    if side {
        council::draw(f, &v, panel, air);
    }
    let main = Rect { y: main.y + air, height: main.height - air, ..main };
    let page = Rect { x: main.x + 2, width: main.width.saturating_sub(4), ..main };
    if app.help {
        help::draw(f, page);
    } else if app.shown().is_some() {
        limits.mission = Some(mission::draw(f, &v, page));
    } else {
        let hint = app.suggestion.is_some() as u16;
        let found = magi_app::commands::completing(app.editor.text());
        // With its title; in a small window the end of the list gives way, not what is on screen.
        let list = if found.is_empty() { 0 } else { (found.len() as u16 + 1).min(main.height * 3 / 5) };
        let [out, tip, help, line] = Layout::vertical([
            Constraint::Min(1),
            Constraint::Length(hint),
            Constraint::Length(list),
            Constraint::Length(3),
        ])
        .areas(main);
        limits.transcript = transcript::draw(f, app, Rect { x: out.x + 2, width: out.width.saturating_sub(4), ..out });
        prompt::suggestion(f, app, Rect { x: tip.x + 1, width: tip.width.saturating_sub(2), ..tip });
        prompt::helper(f, &found, Rect { x: help.x + 2, width: help.width.saturating_sub(4), ..help });
        prompt::draw(f, &v, line);
    }
    limits
}

fn header(f: &mut Frame, v: &View, area: Rect) {
    let app = v.app;
    let state = if matches!(app.supervisor.lamp, Lamp::Reviewing | Lamp::Answering) {
        badge("SEELE 審査", CRIMSON)
    } else if app.reading.is_some() {
        badge("任務 ARCHIVE", AMBER)
    } else if let Some(m) = &app.mission {
        match m.stage {
            Stage::Ready => badge(if m.open { "任務 READY" } else { "任務 READY · F3" }, AMBER),
            _ => badge(&format!("{} 任務 MISSION", spinner(v)), TEAL),
        }
    } else if app.running.is_some() {
        badge(&format!("{} RUNNING", spinner(v)), TEAL)
    } else {
        Span::raw("")
    };
    let calls = app.usage.calls_local + app.usage.calls_cloud;
    let mut right = Vec::new();
    if calls > 0 {
        let local = app.usage.local_share().filter(|p| *p > 0).map(|p| format!(" · {p}% local")).unwrap_or_default();
        let plural = if calls == 1 { "call" } else { "calls" };
        right.push(Span::styled(format!("{calls} {plural}{local}   "), fg(DIM)));
    }
    right.push(Span::styled(chrono::Local::now().format("%H:%M ").to_string(), fg(SOFT)));
    let left = vec![badge("MAGI", AMBER), Span::styled(" 三賢者  ", bold(AMBER)), state];
    f.render_widget(Paragraph::new(ends(left, right, area.width as usize)).style(Style::new().bg(PANEL)), area);
}

/// The keys that do something right now; those that do not fit are left out.
fn footer(f: &mut Frame, v: &View, area: Rect) {
    let app = v.app;
    let keys: &[(&str, &str)] = if app.help {
        &[("any key", "back")]
    } else if app.shown().is_some() {
        &[("1-6 Tab", "pages"), ("↑↓ PgUp PgDn", "scroll"), ("F4", "copy"), ("Esc", "back to the shell")]
    } else if app.running.is_some() {
        &[("Ctrl+C", "interrupt"), ("PgUp PgDn", "scroll"), ("F4", "copy"), ("F2", "council"), ("F3", "mission")]
    } else if app.mission.is_some() {
        &[("F3", "mission"), ("F1", "help"), ("F4", "copy"), ("F2", "council"), ("?", "ask"), ("Ctrl+D", "quit")]
    } else {
        &[
            ("F1", "help"),
            ("?", "ask"),
            (":m :t :a", "make, test, audit"),
            ("F4", "copy"),
            ("F3", "last mission"),
            ("F2", "council"),
            ("!", "skip the council"),
            ("Ctrl+D", "quit"),
        ]
    };
    let live = app.nodes.iter().filter(|n| !n.backend.is_mock()).count();
    let right = vec![Span::styled(format!("{live}/3 nodes · SEELE {} ", app.supervisor.seele.label()), fg(DIM))];
    let room = (area.width as usize).saturating_sub(right[0].width() + 2);
    let mut left = vec![Span::raw(" ")];
    let mut used = 1;
    for (k, label) in keys {
        let item = [Span::styled(k.to_string(), bold(AMBER)), Span::styled(format!(" {label}   "), fg(SOFT))];
        let w: usize = item.iter().map(|s| s.width()).sum();
        if used + w > room {
            break;
        }
        used += w;
        left.extend(item);
    }
    f.render_widget(Paragraph::new(ends(left, right, area.width as usize)).style(Style::new().bg(PANEL)), area);
}

/// A title line for a page: `kanji TITLE` on the left, notes on the right.
fn page_title(kanji: &str, title: String, right: Vec<Span<'static>>, width: u16) -> Line<'static> {
    let left = vec![Span::styled(format!("{kanji} "), bold(RED)), Span::styled(title, bold(AMBER))];
    ends(left, right, width as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meters::Vram;
    use magi_angels::Choir;
    use magi_app::{Key, Watch};
    use magi_backends::Backend;
    use magi_backends::process::PrivateDir;
    use magi_config::{Config, Trigger};
    use magi_council::seele::{Alarm, Ruling, Seele};
    use magi_council::{Node, NodeId, Outcome};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::process::Command;
    use std::time::{Duration, Instant};

    const SIZES: [(u16, u16); 9] =
        [(50, 14), (60, 20), (80, 24), (103, 30), (104, 24), (120, 30), (150, 46), (220, 60), (30, 8)];

    fn app(state: &PrivateDir) -> App {
        let mut cfg = Config::default();
        cfg.mission.dir = Some(state.path().to_path_buf());
        cfg.mission.plan = Some(true); // so that no page is empty
        cfg.memory.dir = Some(state.file("notes")); // never those of whoever runs the tests
        let timeout = Duration::from_secs(5);
        let nodes =
            NodeId::ALL.map(|id| Node { id, backend: Backend::Mock, effort: "low".into(), timeout, isolate: true });
        let seele = Seele::new(&cfg.seele, Backend::Mock, timeout, true);
        let mut a = App::new(cfg, nodes, seele, Choir::demo());
        a.show_nodes();
        a
    }

    /// Draws at every size; returns the text at 150×46.
    fn everywhere(app: &App) -> String {
        let meters = meters();
        let mut shown = String::new();
        for (w, h) in SIZES {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            for tick in 0..8 {
                t.draw(|f| {
                    draw(f, app, tick * 5, &meters);
                })
                .unwrap();
            }
            if (w, h) == (150, 46) {
                shown = screen(app, w, h);
            }
        }
        shown
    }

    fn meters() -> Meters {
        let mut m = Meters::default();
        m.vram = Some(Vram { used: 11 << 30, total: 16 << 30 });
        m
    }

    fn screen(app: &App, w: u16, h: u16) -> String {
        let meters = meters();
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| {
            draw(f, app, 0, &meters);
        })
        .unwrap();
        let b = t.backend().buffer();
        (0..h).map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    fn settle(app: &mut App, done: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !done(app) {
            assert!(start.elapsed() < Duration::from_secs(10), "time is up");
            std::thread::sleep(Duration::from_millis(5));
            app.drain();
        }
    }

    fn type_line(app: &mut App, line: &str) {
        line.chars().for_each(|c| app.on_key(Key::Char(c)));
        app.on_key(Key::Enter);
    }

    #[test]
    fn the_shell_draws_at_every_size() {
        let state = PrivateDir::new().unwrap();
        let mut a = app(&state);
        assert!(everywhere(&a).contains("a command, ? to ask, : for the rest"));
        a.editor.set("rm -rf ./dist");
        assert!(everywhere(&a).contains("the council will vote · destructive"), "the frame warns while typing");
        a.editor.set("? ".to_string() + &"a very long question ".repeat(20));
        assert!(everywhere(&a).contains("question for the council"));
        a.editor.clear();
        a.help = true;
        assert!(everywhere(&a).contains("WHAT YOU TYPE"));
    }

    /// What a mission would remember is whole on the page where the user decides, with its key.
    #[test]
    fn the_notes_of_a_mission_are_read_before_the_yes() {
        let (state, project) = (PrivateDir::new().unwrap(), git_repo());
        let mut a = app(&state);
        type_line(&mut a, &format!("cd {}", project.path().display()));
        type_line(&mut a, ":m write a note (demo: the writer leaves a note)");
        settle(&mut a, |a| a.mission.as_ref().is_some_and(|m| m.stage == Stage::Ready));
        let text = everywhere(&a);
        for part in ["NOTES FOR THE NEXT WORK", "new       demo-file  The demo has no model", "leave the notes out"] {
            assert!(text.contains(part), "{part:?} is missing:\n{text}");
        }
        assert!(!text.contains("note: demo-file"), "said once:\n{text}");
        a.on_key(Key::Char('n'));
        let text = everywhere(&a);
        assert!(!text.contains("NOTES FOR") && !text.contains("leave the notes out"), "{text}");
        a.on_key(Key::Char('x'));
        a.on_key(Key::Char('x'));
    }

    #[test]
    fn a_colon_opens_the_helper_and_the_name_narrows_it() {
        let state = PrivateDir::new().unwrap();
        let mut a = app(&state);
        a.editor.set(":");
        let all = everywhere(&a);
        assert!(all.contains(":d[ispatch] work") && all.contains(":angels"), "{all}");
        assert!(screen(&a, 60, 14).contains("more · :h shows them all"), "cut, and said so");
        a.editor.set(":m");
        let some = everywhere(&a);
        assert!(some.contains(":missions [id]") && !some.contains(":t[est]"), "{some}");
        a.editor.set(":m fix the login");
        assert!(!everywhere(&a).contains(":missions [id]"), "the name is over");
    }

    #[test]
    fn a_vote_draws_at_every_size() {
        let state = PrivateDir::new().unwrap();
        let mut a = app(&state);
        type_line(&mut a, "git push --force origin main");
        everywhere(&a);
        settle(&mut a, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
        let text = everywhere(&a);
        assert!(text.contains("B L O C K E D") && text.contains("--force-with-lease"), "{text}");
        assert!(text.contains("[y] Run anyway") && text.contains('🭊'), "hexagons and buttons:\n{text}");
        let text = screen(&a, 120, 30);
        assert!(text.contains("D E N I E S") && text.contains("[s] Safer version"), "medium size:\n{text}");
        for (w, h) in [(80, 24), (60, 20), (50, 14)] {
            let text = screen(&a, w, h);
            assert!(text.contains("BLOCKED") && text.contains("run anyway"), "cut at {w}×{h}:\n{text}");
        }
    }

    /// 134×31 is a common window: the large kanji and the whole reasons both fit.
    #[test]
    fn a_usual_window_shows_everything() {
        let state = PrivateDir::new().unwrap();
        let mut a = app(&state);
        type_line(&mut a, "git push --force origin main");
        settle(&mut a, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
        let tall = |text: &str| text.lines().filter(|l| l.contains('▄')).count() > 8;
        let say = |a: &mut App, words: usize| {
            for vote in a.deliberation.as_mut().unwrap().votes.iter_mut().flatten() {
                vote.reason = format!("{}finish", "reason ".repeat(words));
                vote.safer = None;
            }
        };
        say(&mut a, 24);
        let text = screen(&a, 134, 31);
        assert!(tall(&text) && text.matches("finish").count() == 3, "{text}");
        say(&mut a, 50);
        let text = screen(&a, 134, 31);
        assert!(!tall(&text) && text.matches("finish").count() == 3, "reasons come before the kanji:\n{text}");

        let alarm = Alarm { trigger: Trigger::SplitVote, detail: "one approves, one denies".into() };
        let veto = format!("{}conclusion", "because ".repeat(40));
        let d = a.deliberation.as_mut().unwrap();
        d.outcome = Some(Outcome::Approved);
        d.seele = Watch::Ruled(vec![alarm.clone(), alarm], Ruling::Veto(veto));
        let text = screen(&a, 134, 31);
        for part in ["MELCHIOR", "BALTHASAR", "CASPER", "split vote", "conclusion", "…"] {
            assert!(text.contains(part), "{part} is missing:\n{text}");
        }
    }

    #[test]
    fn seele_takes_the_stage_when_it_wakes() {
        let state = PrivateDir::new().unwrap();
        let mut a = app(&state);
        type_line(&mut a, "git push --force origin main");
        settle(&mut a, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
        let alarms = vec![Alarm { trigger: Trigger::SplitVote, detail: "one approves, one denies".into() }];
        let d = a.deliberation.as_mut().unwrap();
        d.outcome = Some(Outcome::Approved);
        d.seele = Watch::Reviewing(alarms.clone());
        let text = everywhere(&a);
        assert!(text.contains("S O U N D   O N L Y") && text.contains("R E V I E W I N G"), "{text}");
        a.deliberation.as_mut().unwrap().seele = Watch::Ruled(alarms, Ruling::Veto("a reason to stop".into()));
        let text = everywhere(&a);
        for part in
            ["S T O P P E D   B Y   S E E L E", "ALARMS FIRED", "split vote", "a reason to stop", "execution suspended"]
        {
            assert!(text.contains(part), "{part} is missing:\n{text}");
        }
        for (w, h) in [(80, 24), (50, 14)] {
            assert!(screen(&a, w, h).contains("STOPPED BY SEELE"), "cut at {w}×{h}");
        }
    }

    /// A repository with a first commit.
    fn git_repo() -> PrivateDir {
        let repo = PrivateDir::new().unwrap();
        std::fs::write(repo.file("README.md"), "project\n").unwrap();
        for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "start"]] {
            let ok = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"])
                .args(["-c", "core.hooksPath=/dev/null"])
                .args(args)
                .current_dir(repo.path())
                .status()
                .unwrap();
            assert!(ok.success());
        }
        repo
    }

    #[test]
    fn every_page_of_a_mission_draws_at_every_size() {
        let (state, repo) = (PrivateDir::new().unwrap(), git_repo());
        let mut a = app(&state);
        type_line(&mut a, &format!("cd {}", repo.path().display()));
        type_line(&mut a, ":mission write a note about everything that matters in this project, at length");
        everywhere(&a);
        settle(&mut a, |a| a.mission.as_ref().is_some_and(|m| m.stage == Stage::Ready));
        // Where it opens: who does what, and why.
        a.on_key(Key::Char('2'));
        for part in ["METATRON R&D · create · normal", "GABRIEL plans", "RAGUEL reviews", "✓ URIEL", "AGENTS"] {
            assert!(everywhere(&a).contains(part), "{part} is missing:\n{}", screen(&a, 150, 46));
        }
        for (key, expected) in [
            ('1', "METATRON reads it as R&D · create · normal"),
            ('2', "what tests and reviews found"),
            ('3', "STEPS"),
            ('4', "MISSION-DEMO.md"),
            ('5', "ROUND 2"),
            ('6', "# Mission (demo)"),
        ] {
            a.on_key(Key::Char(key));
            let text = everywhere(&a);
            assert!(text.contains(expected), "page {key} lacks {expected:?}:\n{text}");
            assert!(text.contains("apply to the project"));
        }
        a.on_key(Key::Esc);
        assert!(everywhere(&a).contains("ready: your decision"), "the card in the panel");

        // Discarded, it is archived and opens again, read-only, with its pages.
        a.on_key(Key::F(3));
        a.on_key(Key::Char('x'));
        a.on_key(Key::Char('x'));
        a.on_key(Key::F(3));
        let name = a.shown().and_then(|m| m.name.clone()).unwrap();
        a.on_key(Key::Char('5'));
        let text = everywhere(&a);
        assert!(text.contains(&format!("MISSION {name}")) && text.contains("discarded"), "{text}");
        assert!(text.contains("ARCHIVE") && !text.contains("apply to the project"), "{text}");

        // An audit has other steps, and nothing to decide.
        type_line(&mut a, "");
        a.on_key(Key::Esc);
        type_line(&mut a, ":audit");
        settle(&mut a, |a| a.mission.is_none());
        let text = everywhere(&a);
        for part in ["● audit ━━ ● check ━━ ◆ report", "2 low problems", "confirmed by", "EXAMINED"] {
            assert!(text.contains(part), "{part} is missing:\n{text}");
        }
        assert!(!text.contains("apply") && !text.contains("nobody reviewed"), "{text}");

        // A later session reads it back from the archive.
        let mut later = app(&state);
        type_line(&mut later, &format!(":missions {name}"));
        let text = everywhere(&later);
        assert!(text.contains("development: new features") && text.contains("read from the archive"), "{text}");
        later.on_key(Key::Char('6'));
        assert!(everywhere(&later).contains("# Mission (demo)"));
    }
}
