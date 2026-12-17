//! I file che eseguono codice senza che l'utente lo chieda: CI, hook di git,
//! script di build, configurazioni dell'editor e dei gestori di pacchetti.
//! Un diff che li tocca merita uno sguardo in più prima di entrare nel progetto.

/// Cartelle (in qualunque punto del percorso) i cui file partono da soli.
const DIRS: [(&str, &str); 10] = [
    (".github/workflows/", "workflow di CI"),
    (".github/actions/", "azione di CI"),
    (".circleci/", "pipeline di CI"),
    (".buildkite/", "pipeline di CI"),
    (".husky/", "hook di git"),
    (".githooks/", "hook di git"),
    (".devcontainer/", "devcontainer: comandi all'apertura"),
    (".vscode/", "configurazione dell'editor (task e comandi)"),
    (".idea/", "configurazione dell'editor (task e comandi)"),
    (".cargo/", "configurazione di cargo"),
];

/// Nomi di file che partono da soli, ovunque si trovino.
const NAMES: [(&str, &str); 17] = [
    (".gitlab-ci.yml", "pipeline di CI"),
    (".travis.yml", "pipeline di CI"),
    ("azure-pipelines.yml", "pipeline di CI"),
    ("bitbucket-pipelines.yml", "pipeline di CI"),
    ("Jenkinsfile", "pipeline di CI"),
    (".pre-commit-config.yaml", "hook di git"),
    ("lefthook.yml", "hook di git"),
    (".lefthook.yml", "hook di git"),
    (".envrc", "direnv: si esegue entrando nella cartella"),
    ("build.rs", "script di build"),
    ("setup.py", "script di installazione"),
    (".gitattributes", "attributi git (filtri)"),
    (".gitmodules", "sottomoduli git"),
    (".npmrc", "configurazione del gestore di pacchetti"),
    (".yarnrc.yml", "configurazione del gestore di pacchetti"),
    (".pnpmfile.cjs", "hook del gestore di pacchetti"),
    ("Makefile.toml", "task di cargo-make"),
];

/// Script di `package.json` che npm esegue da solo (all'installazione o alla pubblicazione).
const NPM_LIFECYCLE: [&str; 6] =
    ["\"preinstall\"", "\"install\"", "\"postinstall\"", "\"prepare\"", "\"prepublish\"", "\"prepack\""];

/// Perché un percorso del progetto è delicato, se lo è.
pub fn autorun(path: &str) -> Option<&'static str> {
    let path = path.trim_start_matches("./");
    let name = path.rsplit('/').next().unwrap_or(path);
    let in_dir = |dir: &str| path.starts_with(dir) || path.contains(&format!("/{dir}"));
    DIRS.iter().find(|(dir, _)| in_dir(dir)).or_else(|| NAMES.iter().find(|(n, _)| *n == name)).map(|(_, why)| *why)
}

/// Le righe aggiunte a un `package.json` dichiarano uno script che npm esegue da solo?
pub fn npm_lifecycle(path: &str, added: &str) -> bool {
    path.rsplit('/').next() == Some("package.json") && NPM_LIFECYCLE.iter().any(|s| added.contains(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_run_by_themselves() {
        assert_eq!(autorun(".github/workflows/ci.yml"), Some("workflow di CI"));
        assert_eq!(autorun("web/.husky/pre-commit"), Some("hook di git"), "anche in una sottocartella");
        assert_eq!(autorun("crates/x/build.rs"), Some("script di build"));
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
