//! Una CLI qualsiasi definita in `[commands.<nome>]`. I segnaposto `{prompt}` e
//! `{system}` diventano argomenti singoli (mai testo per una shell: le specifiche
//! che lo permetterebbero vengono rifiutate da [`CommandSpec::problem`]).

use super::process::{Job, run};
use super::{Call, CommandSpec, Reply, fail, merged, plain_reply};
use anyhow::{Result, bail};
use std::path::Path;

pub(super) fn argv(spec: &CommandSpec, call: &Call, prompt: &str) -> Vec<String> {
    spec.argv
        .iter()
        .map(|a| a.replace("{system}", call.system).replace("{prompt}", if spec.stdin { "" } else { prompt }))
        .collect()
}

pub(super) fn complete(spec: &CommandSpec, call: &Call, cwd: &Path) -> Result<Reply> {
    if let Some(problem) = spec.problem() {
        bail!("comando rifiutato: {problem}");
    }
    let prompt = merged(call);
    let argv = argv(spec, call, &prompt);
    let mut job = Job::new(&argv, cwd, call.timeout).cancel(call.cancel);
    if spec.stdin {
        job = job.stdin(&prompt);
    }
    let o = run(&job)?;
    if !o.ok {
        return Err(fail(&spec.argv[0], &o));
    }
    Ok(plain_reply(&o.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workdir;
    use std::time::Duration;

    #[test]
    fn placeholders_become_single_arguments() {
        let spec = CommandSpec { argv: vec!["echo".into(), "{prompt}".into()], stdin: false, local: true };
        let call = Call {
            system: "S",
            user: "U; rm -rf ~",
            effort: "low",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(5),
            tools: crate::Tools::None,
            cancel: None,
        };
        let reply = complete(&spec, &call, Path::new("/")).unwrap();
        assert_eq!(reply.text, "S\n\nU; rm -rf ~", "il testo resta un solo argomento, mai interpretato");
    }
}
