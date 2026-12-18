//! Architecture test: the layers of the workspace written as data and compared with
//! the real `Cargo.toml` files. A crate may depend only on crates of lower layers;
//! the graphics library stays inside the interface. Adding a crate means giving it
//! a layer here.

use std::collections::BTreeMap;
use std::path::PathBuf;

/// The layer of each crate: higher = closer to the user.
const LAYERS: [(&str, u8); 12] = [
    ("magi-text", 0),
    ("magi-router", 0),
    ("magi-backends", 1),
    ("magi-git", 1),
    ("magi-shell", 1),
    ("magi-config", 2),
    ("magi-council", 3),
    ("magi-angels", 4),
    ("magi-mission", 5),
    ("magi-app", 6),
    ("magi-tui", 7),
    ("magi", 8),
];

/// External libraries allowed only in some crates. The local date also names the
/// missions in the archive (`dev_261218`).
const RESTRICTED: [(&str, &[&str]); 3] =
    [("ratatui", &["magi-tui"]), ("crossterm", &["magi-tui"]), ("chrono", &["magi-tui", "magi-mission"])];

fn crates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// Crate name → normal dependencies (not development ones).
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
        assert!(layer(name).is_some(), "{name} has no layer in LAYERS");
    }
    assert_eq!(manifests().len(), LAYERS.len(), "a crate in LAYERS no longer exists");
}

#[test]
fn dependencies_only_point_down() {
    for (name, deps) in manifests() {
        let own = layer(&name).unwrap();
        for dep in deps.iter().filter(|d| d.starts_with("magi")) {
            let theirs = layer(dep).unwrap_or_else(|| panic!("{name} depends on {dep}, which has no layer"));
            assert!(theirs < own, "{name} (layer {own}) cannot depend on {dep} (layer {theirs})");
        }
    }
}

#[test]
fn the_graphics_library_stays_in_the_interface() {
    for (name, deps) in manifests() {
        for (lib, allowed) in RESTRICTED {
            if deps.iter().any(|d| d == lib) {
                assert!(allowed.contains(&name.as_str()), "{name} cannot use {lib}");
            }
        }
    }
}
