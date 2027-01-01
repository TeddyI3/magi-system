//! How much is left of the user's plans, as the CLIs themselves report it. No model is
//! called and nothing is spent. A CLI that says nothing understandable in time simply
//! has no number: nobody is left out because of it.

use super::process::{Job, PrivateDir, first_line, run};
use super::{Backend, agy, strings};
use chrono::{DateTime, Datelike, Local, NaiveDateTime, TimeDelta, TimeZone};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Percent used in the two windows of a subscription.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Quota {
    /// The short window (five hours).
    pub hours: Option<u8>,
    pub week: Option<u8>,
    /// When each window starts again, in seconds since 1970, if the CLI says it.
    pub hours_end: Option<i64>,
    pub week_end: Option<i64>,
}

impl Quota {
    /// Percent left in the tighter window.
    pub fn left(&self) -> u8 {
        100 - self.hours.max(self.week).unwrap_or(0).min(100)
    }

    /// Which window is the tighter one: "5 h" or "week".
    pub fn tighter(&self) -> &'static str {
        if self.week > self.hours { "week" } else { "5 h" }
    }

    /// When the tighter window starts again.
    pub fn starts_again(&self) -> Option<i64> {
        if self.week > self.hours { self.week_end } else { self.hours_end }
    }

    /// When the tighter window starts again, as a person reads it at `now`: `01:10`, `Thu 17:00`.
    pub fn starts_again_label(&self, now: i64) -> Option<String> {
        let at = self.starts_again().filter(|at| *at > now)?;
        let near = at - now < 18 * 3600;
        let at = DateTime::from_timestamp(at, 0)?.with_timezone(&Local);
        Some(at.format(if near { "%H:%M" } else { "%a %H:%M" }).to_string())
    }

    /// One more window: of two of the same length the fuller one counts.
    fn add(&mut self, short: bool, used: u8, end: Option<i64>) {
        let (slot, at) =
            if short { (&mut self.hours, &mut self.hours_end) } else { (&mut self.week, &mut self.week_end) };
        if Some(used) > *slot {
            (*slot, *at) = (Some(used), end);
        }
    }

    fn known(self) -> Option<Quota> {
        (self.hours.is_some() || self.week.is_some()).then_some(self)
    }
}

/// Asks the CLI of `backend`. Local models and custom commands have no plan.
pub fn read(backend: &Backend, timeout: Duration, cancel: Option<&AtomicBool>) -> Option<Quota> {
    let dir = PrivateDir::new().ok()?;
    let ask = |argv: &[String]| run(&Job::new(argv, dir.path(), timeout).cancel(cancel)).ok().map(|o| o.stdout);
    match backend {
        Backend::Claude { .. } => claude(&ask(&strings([
            "claude",
            "-p",
            "--strict-mcp-config",
            "--setting-sources",
            "user",
            "--no-session-persistence",
            "/usage",
        ]))?),
        Backend::Codex { .. } => {
            let argv = strings(["codex", "app-server"]);
            let job = Job::new(&argv, dir.path(), timeout).stdin(CODEX_ASKS).cancel(cancel);
            codex(&first_line(&job, |l| codex(l).is_some()).ok()??)
        }
        Backend::Agy { model, caged } => {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let argv = strings(["agy", "usage"]);
            let argv = if *caged { agy::caged(argv, home.as_deref(), dir.path()) } else { argv };
            agy_table(&ask(&argv)?, model.as_deref())
        }
        Backend::Ollama { .. } | Backend::Cmd { .. } | Backend::Mock => None,
    }
}

/// `Current session: 8% used · … · resets Dec 22, 5:40pm (Europe/Rome)` and one or more
/// `Current week (…): 1% used · …`.
fn claude(out: &str) -> Option<Quota> {
    let used = |line: &str| {
        let number = line.split_once(": ")?.1.split_once("% used")?.0;
        number.trim().parse::<f32>().ok().map(percent)
    };
    let end = |line: &str| clock(line.split_once("resets ")?.1.split(" (").next()?.trim(), Local::now());
    let most = |start: &str| {
        let lines = out.lines().map(str::trim).filter(|l| l.starts_with(start));
        lines.filter_map(|l| used(l).map(|u| (u, end(l)))).max_by_key(|(u, _)| *u).unzip()
    };
    let ((hours, hours_end), (week, week_end)) = (most("Current session"), most("Current week"));
    Quota { hours, week, hours_end: hours_end.flatten(), week_end: week_end.flatten() }.known()
}

/// `Dec 22, 5:40pm`, `Dec 24, 5pm` or `5:40pm`, in this machine's time: the first such
/// moment that is not long past.
fn clock(text: &str, now: DateTime<Local>) -> Option<i64> {
    let (day, hour) = match text.rsplit_once(", ") {
        Some((day, hour)) => (day.to_string(), hour),
        None => (now.format("%b %-d").to_string(), text),
    };
    // Without minutes the hour alone is ambiguous to the parser.
    let half = hour.len().checked_sub(2).filter(|at| hour.is_char_boundary(*at))?;
    let hour = if hour.contains(':') { hour.to_string() } else { format!("{}:00{}", &hour[..half], &hour[half..]) };
    let on = |year: i32| {
        let at = NaiveDateTime::parse_from_str(&format!("{year} {day} {hour}"), "%Y %b %e %I:%M%P").ok()?;
        Local.from_local_datetime(&at).earliest()
    };
    [now.year(), now.year() + 1]
        .into_iter()
        .filter_map(on)
        .find(|at| now - *at < TimeDelta::days(2))
        .map(|at| at.timestamp())
}

/// The dialogue with `codex app-server`, one JSON-RPC message per line.
const CODEX_ASKS: &str = concat!(
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"magi","version":"0.1.0"}}}"#,
    "\n",
    r#"{"jsonrpc":"2.0","method":"initialized"}"#,
    "\n",
    r#"{"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read"}"#,
    "\n"
);

/// Its answer to the last question; any other line is not an answer.
fn codex(line: &str) -> Option<Quota> {
    let v: Value = serde_json::from_str(line).ok()?;
    let limits = &v["result"]["rateLimits"];
    let mut quota = Quota::default();
    for window in [&limits["primary"], &limits["secondary"]] {
        let Some(used) = window["usedPercent"].as_f64().map(|p| percent(p as f32)) else { continue };
        let short = window["windowDurationMins"].as_u64().is_some_and(|m| m <= 24 * 60);
        quota.add(short, used, window["resetsAt"].as_i64());
    }
    quota.known()
}

/// Tab-separated: group of models, window, percent left, when it starts again.
fn agy_table(out: &str, model: Option<&str>) -> Option<Quota> {
    let others = model.is_some_and(|m| ["claude", "gpt"].iter().any(|f| m.to_lowercase().contains(f)));
    let mut quota = Quota::default();
    for line in out.lines() {
        let mut cells = line.split('\t').map(str::trim);
        let (Some(group), Some(window), Some(left)) = (cells.next(), cells.next(), cells.next()) else { continue };
        let Some(left) = left.strip_suffix('%').and_then(|n| n.trim().parse::<f32>().ok()) else { continue };
        if group.starts_with("Gemini") == others {
            continue;
        }
        let end = cells.next().and_then(|at| DateTime::parse_from_rfc3339(at).ok()).map(|at| at.timestamp());
        let short = window.starts_with("Five Hour");
        if short || window.starts_with("Weekly") {
            quota.add(short, percent(100.0 - left), end);
        }
    }
    quota.known()
}

/// Rounded up: what is almost over must not look available.
fn percent(p: f32) -> u8 {
    p.clamp(0.0, 100.0).ceil() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_reports_a_session_and_its_weeks() {
        let out = "Warning: this sign-in ends soon.\nYou are currently using your subscription\n\n\
                   Current session: 8% used · 11m of 5h · resets Dec 22, 5:40pm (Europe/Rome)\n\
                   Current week (all models): 1% used · day 5 of 7 · resets Dec 24, 5pm (Europe/Rome)\n\
                   Current week (Opus): 31% used · day 5 of 7\n\n  85%  Start fresh when you switch tasks\n";
        let q = claude(out).unwrap();
        assert_eq!((q.hours, q.week, q.week_end), (Some(8), Some(31), None), "the tighter week says no time");
        assert_eq!((q.left(), q.tighter()), (69, "week"));
        assert_eq!(claude("Please run claude auth login"), None);
    }

    #[test]
    fn codex_is_recognised_among_its_notifications() {
        assert_eq!(codex(r#"{"id":1,"result":{"userAgent":"magi"}}"#), None);
        assert_eq!(codex(r#"{"method":"skills/changed","params":{}}"#), None);
        let answer = r#"{"id":2,"result":{"rateLimits":{"primary":{"usedPercent":97.2,"windowDurationMins":300,
            "resetsAt":1797958077},"secondary":{"usedPercent":15,"windowDurationMins":10080}}}}"#;
        let q = codex(answer).unwrap();
        assert_eq!(q, Quota { hours: Some(98), week: Some(15), hours_end: Some(1797958077), week_end: None });
        assert_eq!((q.left(), q.tighter(), q.starts_again()), (2, "5 h", Some(1797958077)));
    }

    #[test]
    fn the_time_of_the_next_start_is_read_and_told() {
        let at = |y, m, d, h, min| Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap();
        let now = at(2026, 12, 22, 16, 0);
        for (text, moment) in [
            ("Dec 22, 5:40pm", at(2026, 12, 22, 17, 40)),
            ("Dec 24, 5pm", at(2026, 12, 24, 17, 0)),
            ("Jan 2, 12am", at(2027, 1, 2, 0, 0)),
            ("6:10pm", at(2026, 12, 22, 18, 10)),
        ] {
            assert_eq!(clock(text, now), Some(moment.timestamp()), "{text}");
        }
        assert_eq!(clock("soon", now), None);
        let week = Quota {
            hours: Some(3),
            week: Some(97),
            hours_end: Some(at(2026, 12, 22, 17, 40).timestamp()),
            week_end: Some(at(2026, 12, 24, 17, 0).timestamp()),
        };
        assert_eq!(week.starts_again_label(now.timestamp()).as_deref(), Some("Thu 17:00"));
        let hours = Quota { hours: Some(99), ..week };
        assert_eq!(hours.starts_again_label(now.timestamp()).as_deref(), Some("17:40"));
        assert_eq!(hours.starts_again_label(at(2026, 12, 23, 9, 0).timestamp()), None, "already past");
    }

    #[test]
    fn agy_is_read_for_the_models_it_will_use() {
        let out = "Gemini Models\tWeekly Limit Remaining\t92%\t2026-12-23T14:10:43Z\n\
                   Gemini Models\tFive Hour Limit Remaining\t99%\t2026-12-22T16:48:01Z\n\
                   Claude and GPT models\tWeekly Limit Remaining\t40%\t\n\
                   Claude and GPT models\tFive Hour Limit Remaining\t100%\t\n";
        let q = agy_table(out, None).unwrap();
        assert_eq!((q.hours, q.week, q.hours_end), (Some(1), Some(8), Some(1797958081)));
        assert_eq!(agy_table(out, Some("claude-opus-5-6")).unwrap().left(), 40);
        assert_eq!(agy_table("not logged in", None), None);
    }
}
