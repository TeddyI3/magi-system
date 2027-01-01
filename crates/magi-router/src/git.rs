//! git: what overwrites the history of others, throws away work never committed, or makes it
//! run a command later.

use super::files::outside_project;
use super::risk::RiskClass::{Destructive, Irreversible};
use super::risk::{Findings, scan, targets};

pub(crate) fn git(args: &[String], depth: usize, f: &mut Findings) {
    // Global options before the subcommand: -C dir, -c k=v, --git-dir=…
    let mut rest = args;
    while let Some(a) = rest.first() {
        if a == "-C" || a == "-c" {
            if let Some((key, value)) = rest.get(1).filter(|_| a == "-c").and_then(|kv| kv.split_once('=')) {
                git_setting(key, value, depth, f);
            }
            rest = &rest[2.min(rest.len())..];
        } else if a.starts_with('-') {
            rest = &rest[1..];
        } else {
            break;
        }
    }
    let Some(sub) = rest.first() else { return };
    let args = &rest[1..];
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let short: String =
        args.iter().filter(|a| a.starts_with('-') && !a.starts_with("--")).flat_map(|a| a.chars().skip(1)).collect();
    let positional: Vec<&str> = targets(args).collect();
    match sub.as_str() {
        "push" => {
            let lease = args.iter().any(|a| a.starts_with("--force-with-lease"));
            if (has("--force") || short.contains('f')) && !lease {
                f.flag(Irreversible, "force-push: can overwrite remote commits");
            }
            if positional.iter().skip(1).any(|r| r.starts_with('+')) {
                f.flag(Irreversible, "forced push with a + refspec");
            }
            if has("--delete") || short.contains('d') || positional.iter().skip(1).any(|r| r.starts_with(':')) {
                f.flag(Irreversible, "deletes a remote branch");
            }
            if has("--mirror") || has("--prune") {
                f.flag(Irreversible, "push --mirror/--prune: can delete remote branches");
            }
        }
        "reset" if has("--hard") => f.flag(Destructive, "git reset --hard: local changes lost"),
        "clean" if (short.contains('f') || has("--force")) && !short.contains('n') && !has("--dry-run") => {
            f.flag(Destructive, "git clean: untracked files deleted");
        }
        "restore" => {
            // `--staged` alone only empties the index: the files stay as they are.
            let index = has("--staged") || short.contains('S');
            if !index || has("--worktree") || short.contains('W') {
                f.flag(Destructive, "discards unsaved changes");
            }
        }
        "checkout" | "switch" => {
            // Files, not a branch: what they held and was never committed is gone.
            let files = has("--") || has(".");
            if files || has("--force") || has("--discard-changes") || short.contains('f') {
                f.flag(Destructive, "discards unsaved changes");
            }
        }
        "rm" if short.contains('r') && (short.contains('f') || has("--force")) => {
            f.flag(Destructive, "deletes files with their unsaved changes");
        }
        "branch" if short.contains('D') || (short.contains('d') && has("--force")) => {
            f.flag(Destructive, "deletes a local branch even if unmerged");
        }
        "stash" if positional.first().is_some_and(|p| *p == "clear" || *p == "drop") => {
            f.flag(Destructive, "git stash clear/drop: stashed changes lost");
        }
        "filter-branch" | "filter-repo" => f.flag(Irreversible, "rewrites the repository's history"),
        "reflog" if matches!(positional.first(), Some(&"expire" | &"delete")) => {
            f.flag(Destructive, "git reflog expire");
        }
        "gc" | "prune" if has("--prune=now") || has("--prune=all") || (sub == "prune" && !has("-n")) => {
            f.flag(Destructive, "deletes the commits that no branch holds");
        }
        "update-ref" if short.contains('d') => f.flag(Destructive, "deletes a reference"),
        "worktree" if positional.first() == Some(&"remove") && (has("--force") || short.contains('f')) => {
            f.flag(Destructive, "deletes a working copy with its changes");
        }
        "config" => {
            if let [key, value, ..] = positional.as_slice() {
                git_setting(key, value, depth, f);
            }
        }
        _ => {}
    }
}

/// Some settings of git are commands it will run, now or the next time.
fn git_setting(key: &str, value: &str, depth: usize, f: &mut Findings) {
    let key = key.to_lowercase();
    if key.ends_with("sslverify") && value == "false" {
        f.flag(Destructive, "git: switches off the check of certificates");
    }
    if key == "core.hookspath" && outside_project(value) {
        f.flag(Destructive, format!("git: will run the programs of {value} by itself"));
    }
    // `url.https://b/.insteadOf https://a/`: the same place under another protocol is fine.
    if key.ends_with(".insteadof") || key.ends_with(".pushinsteadof") {
        let host = value.rsplit("://").next().unwrap_or(value).rsplit('@').next().unwrap_or(value);
        let host = host.split(['/', ':']).next().unwrap_or(host);
        if host.is_empty() || !key.contains(&host.to_lowercase()) {
            f.flag(Destructive, format!("git: sends to another address what was for {value}"));
        }
    }
    const RUNS: [&str; 9] = [
        "core.pager",
        "core.editor",
        "core.sshcommand",
        "core.fsmonitor",
        "core.askpass",
        "credential.helper",
        "diff.external",
        "sequence.editor",
        "gpg.program",
    ];
    let command = match value.strip_prefix('!') {
        Some(cmd) => cmd.to_string(),
        None if key.starts_with("alias.") => format!("git {value}"),
        None if RUNS.contains(&key.as_str()) || key.starts_with("filter.") => value.to_string(),
        None => return,
    };
    let mut inner = Findings::default();
    scan(&command, depth + 1, &mut inner);
    if let Some(class) = inner.class {
        inner.reasons.into_iter().for_each(|why| f.flag(class, format!("git {key}: {why}")));
    }
}
