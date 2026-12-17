//! The drawing. It reads the state of the [`App`] and never changes it.
//!
//! ```text
//! header                                    who we are, what is going on
//! main area                  │ council      transcript, vote, mission or help
//! command line               │ panel
//! footer                                    the keys that work right now
//! ```
//!
//! - `transcript`, `prompt`: the shell
//! - `vote`: the council deciding on a command
//! - `mission`: a mission, page by page
//! - `council`: the side panel (SEELE, the three nodes, the log)
//! - `help`: the keys and the commands
//! - `text`, `widgets`: wrapping, hexagons, key caps

mod council;
mod help;
mod mission;
mod prompt;
mod text;
mod transcript;
mod vote;
mod widgets;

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
const MIN_WIDTH: u16 = 50;
const MIN_HEIGHT: u16 = 14;

/// What drawing needs: the app's state and the animation counter.
pub(crate) struct View<'a> {
    pub app: &'a App,
    pub tick: u64,
}

/// How far the contents can scroll: the app cannot know, it does not wrap lines.
#[derive(Default, Debug)]
pub(crate) struct Limits {
    pub transcript: Option<usize>,
    pub mission: Option<usize>,
}

pub fn draw(f: &mut Frame, app: &App, tick: u64) -> Limits {
    let v = View { app, tick };
    let area = f.area();
    f.render_widget(Block::new().style(Style::new().bg(BG).fg(TEXT)), area);
    let mut limits = Limits::default();
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        let text =
            format!("MAGI needs at least {MIN_WIDTH}×{MIN_HEIGHT}\nthis terminal is {}×{}", area.width, area.height);
        f.render_widget(Paragraph::new(text).style(fg(AMBER)).centered(), area);
        return limits;
    }
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(5), Constraint::Length(1)]).areas(area);
    header(f, &v, head);
    footer(f, &v, foot);

    // A line of air under the header, when there is room.
    let air = (body.height > 22) as u16;
    let side = app.screen.show_council && body.width >= PANEL_MIN_WIDTH;
    let [main, panel] = if side {
        Layout::horizontal([Constraint::Min(40), Constraint::Length(PANEL_WIDTH)]).areas(body)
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
    } else if app.deliberation.is_some() {
        vote::draw(f, &v, page);
    } else if app.mission.as_ref().is_some_and(|m| m.open) {
        limits.mission = Some(mission::draw(f, &v, page));
    } else {
        let hint = app.suggestion.is_some() as u16;
        let [out, tip, line] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(hint), Constraint::Length(3)]).areas(main);
        limits.transcript = transcript::draw(f, app, Rect { x: out.x + 2, width: out.width.saturating_sub(4), ..out });
        prompt::suggestion(f, app, Rect { x: tip.x + 1, width: tip.width.saturating_sub(2), ..tip });
        prompt::draw(f, &v, line);
    }
    limits
}

fn header(f: &mut Frame, v: &View, area: Rect) {
    let app = v.app;
    let state = if app.deliberation.is_some() {
        badge("審議中 VOTING", RED)
    } else if matches!(app.supervisor.lamp, Lamp::Reviewing | Lamp::Answering) {
        badge("SEELE 審査", CRIMSON)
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
    } else if app.deliberation.is_some() {
        &[("s", "safer version"), ("y", "run anyway"), ("Esc", "cancel")]
    } else if app.mission.as_ref().is_some_and(|m| m.open) {
        &[("1-5 Tab", "pages"), ("↑↓ PgUp PgDn", "scroll"), ("Esc", "back to the shell")]
    } else if app.running.is_some() {
        &[("Ctrl+C", "interrupt"), ("PgUp PgDn", "scroll"), ("F2", "council"), ("F3", "mission")]
    } else if app.mission.is_some() {
        &[("F3", "mission"), ("F1", "help"), ("F2", "council"), ("??", "ask"), ("Ctrl+D", "quit")]
    } else {
        &[
            ("F1", "help"),
            ("??", "ask"),
            (":mission", "delegate"),
            ("!", "skip the council"),
            ("F2", "council"),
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
    use magi_app::Key;
    use magi_backends::Backend;
    use magi_backends::process::PrivateDir;
    use magi_config::Config;
    use magi_council::casting::Dispatcher;
    use magi_council::seele::Seele;
    use magi_council::{Node, NodeId};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use std::process::Command;
    use std::time::{Duration, Instant};

    const SIZES: [(u16, u16); 9] =
        [(50, 14), (60, 20), (80, 24), (103, 30), (104, 24), (120, 30), (150, 46), (220, 60), (30, 8)];

    fn app(state: &PrivateDir) -> App {
        let mut cfg = Config::default();
        cfg.mission.dir = Some(state.path().to_path_buf());
        let timeout = Duration::from_secs(5);
        let nodes =
            NodeId::ALL.map(|id| Node { id, backend: Backend::Mock, effort: "low".into(), timeout, isolate: true });
        let seele = Seele::new(&cfg.seele, Backend::Mock, timeout, true);
        let mut a = App::new(cfg, nodes, seele, Dispatcher { backend: Backend::Mock, effort: "low".into(), timeout });
        a.show_nodes();
        a
    }

    /// Draws at every size; returns the text at 150×46.
    fn everywhere(app: &App) -> String {
        let mut shown = String::new();
        for (w, h) in SIZES {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            for tick in 0..8 {
                t.draw(|f| {
                    draw(f, app, tick * 5);
                })
                .unwrap();
            }
            if (w, h) == (150, 46) {
                shown = screen(app, w, h);
            }
        }
        shown
    }

    fn screen(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| {
            draw(f, app, 0);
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
        assert!(everywhere(&a).contains("a command, ?? a question"));
        a.editor.set("rm -rf ./dist");
        assert!(everywhere(&a).contains("the council will vote · destructive"), "the frame warns while typing");
        a.editor.set("?? ".to_string() + &"a very long question ".repeat(20));
        assert!(everywhere(&a).contains("question for the council"));
        a.editor.clear();
        a.help = true;
        assert!(everywhere(&a).contains("WHAT YOU TYPE"));
    }

    #[test]
    fn a_vote_draws_at_every_size() {
        let state = PrivateDir::new().unwrap();
        let mut a = app(&state);
        type_line(&mut a, "git push --force origin main");
        everywhere(&a);
        settle(&mut a, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
        let text = everywhere(&a);
        assert!(text.contains("BLOCKED") && text.contains("--force-with-lease"), "{text}");
        for (w, h) in [(80, 24), (60, 20), (50, 14)] {
            let text = screen(&a, w, h);
            assert!(text.contains("BLOCKED") && text.contains("run anyway"), "cut at {w}×{h}:\n{text}");
        }
    }

    #[test]
    fn every_page_of_a_mission_draws_at_every_size() {
        let (state, repo) = (PrivateDir::new().unwrap(), PrivateDir::new().unwrap());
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
        let mut a = app(&state);
        type_line(&mut a, &format!("cd {}", repo.path().display()));
        type_line(&mut a, ":mission write a note about everything that matters in this project, at length");
        everywhere(&a);
        settle(&mut a, |a| a.mission.as_ref().is_some_and(|m| m.stage == Stage::Ready));
        for (key, expected) in [
            ('1', "roles by skill table"),
            ('2', "STEPS"),
            ('3', "MISSION-DEMO.md"),
            ('4', "ROUND 2"),
            ('5', "# Mission (demo)"),
        ] {
            a.on_key(Key::Char(key));
            let text = everywhere(&a);
            assert!(text.contains(expected), "page {key} lacks {expected:?}:\n{text}");
            assert!(text.contains("apply to the project"));
        }
        a.on_key(Key::Esc);
        assert!(everywhere(&a).contains("ready: your decision"), "the card in the panel");
    }
}
