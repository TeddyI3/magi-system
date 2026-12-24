//! Errands for git (`commit and push`, `create a remote on github`): a mission would spend
//! the plans to find out that it cannot do them. magi tells which commands do it, for the
//! state the repository is in, and the user runs them: nothing here changes anything.

use crate::guide::Guide;
use magi_router::{self as router, GitErrand};
use std::path::Path;

pub const WHY: &str = "a mission cannot commit, push or create a remote: it works in a copy, without network or \
                       your credentials. No mission started; these commands do it";
/// With an empty message git refuses: nothing is committed by an Enter too many.
const COMMIT: &str = "git add -A && git commit -m \"\"";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub what: String,
    pub cmd: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Errand {
    /// In order; empty if there is nothing to do.
    pub steps: Vec<Step>,
    pub notes: Vec<String>,
}

/// The commands for a request that is only an errand for git. `project` is where the
/// mission would work, `here` where the commands will run.
pub fn errand(request: &str, project: &Path, here: &Path) -> Option<Errand> {
    let asked = router::git_errand(request)?;
    // A command of the project's guide means what the guide says.
    let first = request.split_whitespace().next()?;
    if matches!(Guide::find(project), Some(Ok(g)) if g.command(first).is_some()) {
        return None;
    }
    Some(steps(asked, project, here, magi_backends::probe::on_path("gh")))
}

/// The commands for a commit of what a mission has brought into `project`.
pub fn commit(project: &Path, here: &Path) -> Errand {
    let asked = GitErrand { commit: true, push: false, remote: false, public: false, elsewhere: false };
    steps(asked, project, here, false)
}

fn steps(asked: GitErrand, project: &Path, here: &Path, gh: bool) -> Errand {
    let mut out = Errand::default();
    let mut step = |what: &str, cmd: String| out.steps.push(Step { what: what.into(), cmd });
    let mut notes = Vec::new();
    let repo = magi_git::toplevel(project);
    let root = repo.clone().unwrap_or_else(|| project.to_path_buf());
    if magi_git::toplevel(here).unwrap_or_else(|| here.to_path_buf()) != root {
        step("go to the project", format!("cd {}", quoted(&root)));
    }
    if repo.is_none() {
        step("make the repository", "git init".into());
    }
    let branch = magi_git::branch(&root);
    let dirty = magi_git::is_dirty(&root);
    if branch.is_none() || (asked.commit && dirty) {
        step("commit (write the message between the quotes)", COMMIT.into());
        let secrets: Vec<String> = magi_git::files(&root).into_iter().filter(|f| router::secret_file(f)).collect();
        if !secrets.is_empty() {
            let some = secrets.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
            notes.push(format!("git does not ignore {some}: put it in .gitignore first, or it is committed too"));
        }
    } else if asked.commit {
        notes.push("nothing to commit: every change is in a commit already".into());
    } else if dirty {
        notes.push("the uncommitted changes stay on this machine".into());
    }
    let remote = magi_git::remote(&root);
    match &remote {
        Some(name) if asked.remote => notes.push(format!("the remote is there already: {name}")),
        None if asked.remote || asked.push => {
            if gh && !asked.elsewhere {
                let who = if asked.public { "public" } else { "private" };
                let make = format!("gh repo create --{who} --source {} --remote origin", quoted(&root));
                step(&format!("create the {who} repository on GitHub"), make);
            } else {
                step("add the remote (write its address at the end)", "git remote add origin ".into());
            }
        }
        _ => {}
    }
    if asked.push || (asked.remote && remote.is_none()) {
        let what = format!("push {}", branch.as_deref().unwrap_or("the branch"));
        let cmd = match &remote {
            Some(_) if magi_git::has_upstream(&root) => "git push".into(),
            _ => format!("git push -u {} HEAD", remote.as_deref().unwrap_or("origin")),
        };
        step(&what, cmd);
    }
    out.notes = notes;
    out
}

/// A path as one word of the shell.
pub(crate) fn quoted(path: &Path) -> String {
    let path = path.to_string_lossy();
    if path.chars().all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c)) {
        return path.into_owned();
    }
    format!("'{}'", path.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-errand-test-{}", magi_text::ids::random_hex()));
            fs::create_dir(&p).unwrap();
            TempDir(p.canonicalize().unwrap())
        }

        fn git(&self, args: &[&str]) {
            let id = ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"];
            let out = Command::new("git").args(id).args(args).current_dir(&self.0).output().unwrap();
            assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn cmds(request: &str, dir: &TempDir, gh: bool) -> (Vec<String>, String) {
        let e = steps(router::git_errand(request).unwrap(), &dir.0, &dir.0, gh);
        (e.steps.into_iter().map(|s| s.cmd).collect(), e.notes.join("\n"))
    }

    #[test]
    fn the_commands_follow_the_state_of_the_repository() {
        let dir = TempDir::new();
        fs::write(dir.0.join("a.txt"), "a").unwrap();
        fs::write(dir.0.join(".env"), "KEY=1").unwrap();
        let create = format!("gh repo create --private --source {} --remote origin", dir.0.display());

        let (all, _) = cmds("commit and create a remote on github", &dir, true);
        assert_eq!(all, ["git init", COMMIT, &create, "git push -u origin HEAD"]);

        dir.git(&["init", "-q"]);
        let (first, notes) = cmds("push", &dir, false);
        assert_eq!(first, [COMMIT, "git remote add origin ", "git push -u origin HEAD"], "nothing to push yet");
        assert!(notes.contains(".env"), "{notes}");

        dir.git(&["add", "a.txt"]);
        dir.git(&["commit", "-qm", "a"]);
        fs::remove_file(dir.0.join(".env")).unwrap();
        let (none, notes) = cmds("commit", &dir, true);
        assert!(none.is_empty() && notes.contains("nothing to commit"), "{none:?} {notes}");
        let (public, _) = cmds("create a public repo on github", &dir, true);
        assert!(public[0].contains("--public"), "{public:?}");

        dir.git(&["remote", "add", "hub", "https://example.invalid/a.git"]);
        let (push, notes) = cmds("push to a new remote", &dir, true);
        assert_eq!(push, ["git push -u hub HEAD"]);
        assert!(notes.contains("there already: hub"), "{notes}");
    }

    #[test]
    fn elsewhere_the_first_step_goes_there_and_a_guide_keeps_its_words() {
        let (dir, here) = (TempDir::new(), TempDir::new());
        dir.git(&["init", "-q"]);
        let e = errand("commit", &dir.0, &here.0).unwrap();
        assert_eq!(e.steps[0].cmd, format!("cd {}", dir.0.display()));
        assert!(errand("fix the login and push", &dir.0, &dir.0).is_none());
        assert_eq!(quoted(Path::new("/a b/it's")), r"'/a b/it'\''s'");
    }
}
