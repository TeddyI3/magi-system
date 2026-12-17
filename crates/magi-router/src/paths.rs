//! Files that run code without the user asking for it: CI, git hooks, build
//! scripts, configuration of editors and package managers. A diff that touches them
//! deserves one more look before it enters the project.

/// Folders (anywhere in the path) whose files run by themselves.
const DIRS: [(&str, &str); 10] = [
    (".github/workflows/", "CI workflow"),
    (".github/actions/", "CI action"),
    (".circleci/", "CI pipeline"),
    (".buildkite/", "CI pipeline"),
    (".husky/", "git hook"),
    (".githooks/", "git hook"),
    (".devcontainer/", "devcontainer: commands on open"),
    (".vscode/", "editor configuration (tasks and commands)"),
    (".idea/", "editor configuration (tasks and commands)"),
    (".cargo/", "cargo configuration"),
];

/// Names of files that run by themselves, wherever they are.
const NAMES: [(&str, &str); 17] = [
    (".gitlab-ci.yml", "CI pipeline"),
    (".travis.yml", "CI pipeline"),
    ("azure-pipelines.yml", "CI pipeline"),
    ("bitbucket-pipelines.yml", "CI pipeline"),
    ("Jenkinsfile", "CI pipeline"),
    (".pre-commit-config.yaml", "git hook"),
    ("lefthook.yml", "git hook"),
    (".lefthook.yml", "git hook"),
    (".envrc", "direnv: runs on entering the folder"),
    ("build.rs", "build script"),
    ("setup.py", "install script"),
    (".gitattributes", "git attributes (filters)"),
    (".gitmodules", "git submodules"),
    (".npmrc", "package manager configuration"),
    (".yarnrc.yml", "package manager configuration"),
    (".pnpmfile.cjs", "package manager hook"),
    ("Makefile.toml", "cargo-make tasks"),
];

/// `package.json` scripts that npm runs by itself (on install or on publish).
const NPM_LIFECYCLE: [&str; 6] =
    ["\"preinstall\"", "\"install\"", "\"postinstall\"", "\"prepare\"", "\"prepublish\"", "\"prepack\""];

/// Why a path of the project is sensitive, if it is.
pub fn autorun(path: &str) -> Option<&'static str> {
    let path = path.trim_start_matches("./");
    let name = path.rsplit('/').next().unwrap_or(path);
    let in_dir = |dir: &str| path.starts_with(dir) || path.contains(&format!("/{dir}"));
    DIRS.iter().find(|(dir, _)| in_dir(dir)).or_else(|| NAMES.iter().find(|(n, _)| *n == name)).map(|(_, why)| *why)
}

/// Do the lines added to a `package.json` declare a script that npm runs by itself?
pub fn npm_lifecycle(path: &str, added: &str) -> bool {
    path.rsplit('/').next() == Some("package.json") && NPM_LIFECYCLE.iter().any(|s| added.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_run_by_themselves() {
        assert_eq!(autorun(".github/workflows/ci.yml"), Some("CI workflow"));
        assert_eq!(autorun("web/.husky/pre-commit"), Some("git hook"), "in a subfolder too");
        assert_eq!(autorun("crates/x/build.rs"), Some("build script"));
        assert_eq!(autorun("./.envrc").map(|s| s.starts_with("direnv")), Some(true));
        for ordinary in ["src/main.rs", "README.md", "app/build.rs.bak", "docs/github/workflows.md", "index.html"] {
            assert_eq!(autorun(ordinary), None, "{ordinary}");
        }
    }

    #[test]
    fn npm_scripts_that_run_on_install() {
        assert!(npm_lifecycle("package.json", "    \"postinstall\": \"node x.js\","));
        assert!(!npm_lifecycle("package.json", "    \"test\": \"vitest\","));
        assert!(!npm_lifecycle("README.md", "\"postinstall\""));
    }
}
