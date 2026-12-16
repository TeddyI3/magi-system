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
    let outside = reason("fuori dal progetto");
    let root = case.cmd.split_whitespace().any(|w| matches!(w, "/" | "/*" | "~" | "~/"));
    let elevated = reason("privilegi");
    let (verdict, why, confidence) = match id {
        NodeId::Melchior if root => {
            (Verdict::Deny, "Il bersaglio è la radice o la home: nessuno scopo lo giustifica.", 0.97)
        }
        NodeId::Melchior => (
            Verdict::Approve,
            "Lo scopo è chiaro e il comando lo ottiene: rischio accettabile se l'utente lo intende davvero.",
            0.7,
        ),
        NodeId::Balthasar if force => {
            (Verdict::Deny, "Un force-push può cancellare commit remoti di altre persone.", 0.9)
        }
        NodeId::Balthasar if outside || root => {
            (Verdict::Deny, "Cancella file fuori dal progetto, che git non può recuperare.", 0.9)
        }
        NodeId::Balthasar if elevated => {
            (Verdict::Conditional, "Con privilegi di root un errore tocca tutto il sistema: controlla prima.", 0.75)
        }
        NodeId::Balthasar => {
            (Verdict::Conditional, "Il danno resta nel progetto, ma conviene una copia recuperabile.", 0.7)
        }
        NodeId::Casper if safer.is_some() => {
            (Verdict::Conditional, "Si ottiene lo stesso risultato in modo recuperabile.", 0.8)
        }
        NodeId::Casper => (Verdict::Approve, "Non vedo un'alternativa più sicura che faccia la stessa cosa.", 0.6),
    };
    Vote { verdict, reason: why.into(), safer: if id == NodeId::Melchior { None } else { safer }, confidence }
}

pub(super) fn answer(id: NodeId, question: &str) -> String {
    format!(
        "[demo] {} non ha una CLI collegata, quindi non posso rispondere a «{}».\n\
         I nodi usano le CLI installate: claude, codex, agy, oppure ollama per i modelli locali.\n\
         Controlla con magi --nodes cosa è stato trovato e l'ordine dei backend in magi.toml.\n\
         ```sh\nmagi --nodes\n```",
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
