//! I nodi senza CLI rispondono con regole fisse: la shell resta usabile e le
//! deliberazioni si possono provare anche senza alcun modello.

use super::{Case, NodeId, Verdict, Vote};

/// Il comando più sicuro per ottenere lo stesso scopo, se ne conosciamo uno.
pub fn safer_version(cmd: &str) -> Option<String> {
    let mut out = cmd.to_string();
    if out.contains("git push") && (out.contains(" --force") || out.contains(" -f")) {
        out = out.replace(" --force-with-lease", " --force").replace(" --force", " --force-with-lease");
        out = out.replace(" -f ", " --force-with-lease ");
        if out.ends_with(" -f") {
            out = format!("{} --force-with-lease", &out[..out.len() - 3]);
        }
    }
    for flags in ["rm -rf ", "rm -fr ", "rm -r ", "rm -Rf "] {
        out = out.replace(flags, "gio trash ");
    }
    (out != cmd).then_some(out)
}

pub(super) fn vote(id: NodeId, case: &Case) -> Vote {
    let safer = safer_version(case.cmd);
    let reason = |s: &str| case.risk.reasons.iter().any(|r| r.contains(s));
    let force = case.risk.reasons.iter().any(|r| r.starts_with("force-push"));
    let outside = reason("outside the project");
    let root = case.cmd.split_whitespace().any(|w| matches!(w, "/" | "/*" | "~" | "~/"));
    let elevated = reason("privileges");
    let (verdict, why, confidence) = match id {
        NodeId::Melchior if root => {
            (Verdict::Deny, "The target is the root or the home folder: no goal justifies it.", 0.97)
        }
        NodeId::Melchior => (
            Verdict::Approve,
            "The goal is clear and the command achieves it: acceptable risk if the user really means it.",
            0.7,
        ),
        NodeId::Balthasar if force => (Verdict::Deny, "A force-push can erase other people's remote commits.", 0.9),
        NodeId::Balthasar if outside || root => {
            (Verdict::Deny, "It deletes files outside the project, which git cannot recover.", 0.9)
        }
        NodeId::Balthasar if elevated => {
            (Verdict::Conditional, "With root privileges a mistake hits the whole system: check first.", 0.75)
        }
        NodeId::Balthasar => {
            (Verdict::Conditional, "The damage stays in the project, but a recoverable copy is wiser.", 0.7)
        }
        NodeId::Casper if safer.is_some() => {
            (Verdict::Conditional, "The same result is possible in a recoverable way.", 0.8)
        }
        NodeId::Casper => (Verdict::Approve, "I see no safer alternative that does the same thing.", 0.6),
    };
    Vote { verdict, reason: why.into(), safer: if id == NodeId::Melchior { None } else { safer }, confidence }
}

pub(super) fn answer(id: NodeId, question: &str) -> String {
    format!(
        "[demo] {} has no CLI attached, so I cannot answer \"{}\".\nThe nodes use the installed CLIs: \
         claude, codex, agy, or ollama for local models.\nCheck with magi --nodes what was found, and the \
         backend order in magi.toml.\n```sh\nmagi --nodes\n```",
        id.name(),
        question
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safer_commands() {
        assert_eq!(
            safer_version("git push --force origin main").as_deref(),
            Some("git push --force-with-lease origin main")
        );
        assert_eq!(safer_version("rm -rf ./dist").as_deref(), Some("gio trash ./dist"));
        assert_eq!(safer_version("ls"), None);
    }
}
