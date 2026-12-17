//! Test d'architettura: gli strati del workspace scritti come dati e
//! confrontati con i `Cargo.toml` veri. Un crate può dipendere solo da crate
//! di strati più bassi; la libreria grafica resta dentro l'interfaccia.
//! Aggiungere un crate obbliga a dargli uno strato qui.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// Strato di ogni crate: più alto = più vicino all'utente.
const LAYERS: [(&str, u8); 11] = [
    ("magi-text", 0),
    ("magi-router", 0),
    ("magi-backends", 1),
    ("magi-git", 1),
    ("magi-shell", 1),
    ("magi-config", 2),
    ("magi-council", 3),
    ("magi-mission", 4),
    ("magi-app", 5),
    ("magi-tui", 6),
    ("magi", 7),
];

/// Librerie esterne permesse solo in alcuni crate.
const RESTRICTED: [(&str, &[&str]); 3] =
    [("ratatui", &["magi-tui"]), ("crossterm", &["magi-tui"]), ("chrono", &["magi-tui"])];

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Nome del crate → dipendenze normali (non di sviluppo).
fn manifests() -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for entry in std::fs::read_dir(crates_dir()).unwrap() {
        let path = entry.unwrap().path().join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let table: toml::Table = text.parse().unwrap();
        let name = table["package"]["name"].as_str().unwrap().to_string();
        let deps = table
            .get("dependencies")
            .and_then(|d| d.as_table())
            .map(|t| t.keys().cloned().collect())
            .unwrap_or_default();
        out.insert(name, deps);
    }
    out
}

fn layer(name: &str) -> Option<u8> {
    LAYERS.iter().find(|(n, _)| *n == name).map(|(_, l)| *l)
}

#[test]
fn every_crate_has_a_layer() {
    for name in manifests().keys() {
        assert!(layer(name).is_some(), "{name} non ha uno strato in LAYERS");
    }
    assert_eq!(manifests().len(), LAYERS.len(), "un crate in LAYERS non esiste più");
}

#[test]
fn dependencies_only_point_down() {
    for (name, deps) in manifests() {
        let own = layer(&name).unwrap();
        for dep in deps.iter().filter(|d| d.starts_with("magi")) {
            let theirs = layer(dep).unwrap_or_else(|| panic!("{name} dipende da {dep}, che non ha uno strato"));
            assert!(theirs < own, "{name} (strato {own}) non può dipendere da {dep} (strato {theirs})");
        }
    }
}

#[test]
fn the_graphics_library_stays_in_the_interface() {
    for (name, deps) in manifests() {
        for (lib, allowed) in RESTRICTED {
            if deps.iter().any(|d| d == lib) {
                assert!(allowed.contains(&name.as_str()), "{name} non può usare {lib}");
            }
        }
    }
}
