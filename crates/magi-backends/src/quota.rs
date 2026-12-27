//! How much is left of the user's plans, as the CLIs themselves report it. No model is
//! called and nothing is spent. A CLI that says nothing understandable in time simply
//! has no number: nobody is left out because of it.

use super::process::{Job, PrivateDir, first_line, run};
use super::{Backend, Hold, agy, strings};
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
        Backend::Agy { model, hold } => {
            let home = std::env::var_os("HOME").map(PathBuf::from);
            let argv = strings(["agy", "usage"]);
            let argv = if *hold == Hold::Cage { agy::caged(argv, home.as_deref(), dir.path()) } else { argv };
            agy_table(&ask(&argv)?, model.as_deref())
        }
        Backend::Ollama { .. } | Backend::Cmd { .. } | Backend::Mock => None,
    }
}

/// `Current session: 8% used · …` and one or more `Current week (…): 1% used · …`.
fn claude(out: &str) -> Option<Quota> {
    let used = |line: &str| {
        let number = line.split_once(": ")?.1.split_once("% used")?.0;
        number.trim().parse::<f32>().ok().map(percent)
    };
    let most = |start: &str| out.lines().map(str::trim).filter(|l| l.starts_with(start)).filter_map(used).max();
    Quota { hours: most("Current session"), week: most("Current week") }.known()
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
        let slot = if short { &mut quota.hours } else { &mut quota.week };
        *slot = (*slot).max(Some(used));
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
        let used = Some(percent(100.0 - left));
        if window.starts_with("Weekly") {
            quota.week = quota.week.max(used);
        } else if window.starts_with("Five Hour") {
            quota.hours = quota.hours.max(used);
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
        assert_eq!(q, Quota { hours: Some(8), week: Some(31) });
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
        assert_eq!(q, Quota { hours: Some(98), week: Some(15) });
        assert_eq!((q.left(), q.tighter()), (2, "5 h"));
    }

    #[test]
    fn agy_is_read_for_the_models_it_will_use() {
        let out = "Gemini Models\tWeekly Limit Remaining\t92%\t2026-12-23T14:10:43Z\n\
                   Gemini Models\tFive Hour Limit Remaining\t99%\t2026-12-22T16:48:01Z\n\
                   Claude and GPT models\tWeekly Limit Remaining\t40%\t\n\
                   Claude and GPT models\tFive Hour Limit Remaining\t100%\t\n";
        assert_eq!(agy_table(out, None), Some(Quota { hours: Some(1), week: Some(8) }));
        assert_eq!(agy_table(out, Some("claude-opus-5-6")).unwrap().left(), 40);
        assert_eq!(agy_table("not logged in", None), None);
    }
}
