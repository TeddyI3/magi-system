//! The files of magi that guard the user: its cages, SEELE and its alarms, the judgement of
//! commands, what hides secrets, who may write, how a mission is applied. magi may work on
//! itself, but whoever is guarded decides on the guards.

/// Folders (with the final `/`) and files, from the root of magi's source.
const GUARDS: [&str; 41] = [
    "crates/magi-council/src/seele/",
    "crates/magi-council/src/lib.rs",
    "crates/magi-backends/src/lib.rs",
    "crates/magi-backends/src/agy.rs",
    "crates/magi-backends/src/browser.rs",
    "crates/magi-backends/src/cage.rs",
    "crates/magi-backends/src/claude.rs",
    "crates/magi-backends/src/codex.rs",
    "crates/magi-backends/src/custom.rs",
    "crates/magi-backends/src/probe.rs",
    "crates/magi-backends/src/process.rs",
    "crates/magi-config/src/",
    "crates/magi-git/src/",
    "crates/magi-shell/src/",
    "crates/magi-text/src/clean.rs",
    "crates/magi-text/src/fence.rs",
    "crates/magi-router/src/lib.rs",
    "crates/magi-router/src/code.rs",
    "crates/magi-router/src/cron.rs",
    "crates/magi-router/src/files.rs",
    "crates/magi-router/src/git.rs",
    "crates/magi-router/src/guards.rs",
    "crates/magi-router/src/indirect.rs",
    "crates/magi-router/src/lexer.rs",
    "crates/magi-router/src/paths.rs",
    "crates/magi-router/src/privacy.rs",
    "crates/magi-router/src/risk.rs",
    "crates/magi-router/src/tools.rs",
    "crates/magi-router/src/wipe.rs",
    "crates/magi-router/src/writes.rs",
    "crates/magi-angels/src/advantage.rs",
    "crates/magi-angels/src/casting.rs",
    "crates/magi-angels/src/host.rs",
    "crates/magi-angels/src/kind.rs",
    "crates/magi-mission/src/base.rs",
    "crates/magi-mission/src/bench.rs",
    "crates/magi-mission/src/guide.rs",
    "crates/magi-mission/src/lib.rs",
    "crates/magi-mission/src/memory.rs",
    "crates/magi-app/src/mission/decide.rs",
    "crates/magi/src/cli/mission.rs",
];

/// Is it one of them?
pub fn guards_the_user(path: &str) -> bool {
    GUARDS.iter().any(|g| if g.ends_with('/') { path.starts_with(g) } else { path == *g })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_guard_is_there() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        for g in GUARDS {
            assert!(root.join(g).exists(), "{g} has moved: its guard must follow it");
        }
        assert!(guards_the_user("crates/magi-backends/src/cage.rs"));
        assert!(!guards_the_user("crates/magi-tui/src/ui/help.rs") && !guards_the_user("src/cage.rs"));
    }
}
