//! Any CLI defined in `[commands.<name>]`. The placeholders `{prompt}` and
//! `{system}` become single arguments (never text for a shell: the definitions that
//! would allow it are refused by [`CommandSpec::problem`]).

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
        bail!("command refused: {problem}");
    }
    let prompt = merged(call);
    let argv = argv(spec, call, &prompt);
    let mut job = Job::new(&argv, cwd, call.timeout).cancel(call.cancel);
    if spec.stdin {
        job = job.stdin(&prompt);
    }
    let o = run(&job)?;
    if !o.ok {
        // A long installation path can crowd the actual error out of a short status line.
        let program = Path::new(&spec.argv[0]).file_name().and_then(|n| n.to_str()).unwrap_or(&spec.argv[0]);
        return Err(fail(program, &o));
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
        assert_eq!(reply.text, "S\n\nU; rm -rf ~", "the text stays a single argument, never interpreted");
    }
}
