//! Places where writing matters: disks, the system, keys, what starts by itself. And what is
//! outside the project.

use super::cron;
use super::risk::RiskClass::{self, Destructive as D, Irreversible as I};

const DISKS: [&str; 12] = [
    "/dev/sd",
    "/dev/nvme",
    "/dev/hd",
    "/dev/vd",
    "/dev/xvd",
    "/dev/mmcblk",
    "/dev/disk",
    "/dev/rdisk",
    "/dev/mapper/",
    "/dev/dm-",
    "/dev/md",
    "/dev/loop",
];

/// Read by every shell, or started with the session.
const STARTS: [&str; 12] = [
    ".zshrc",
    ".zprofile",
    ".zshenv",
    ".zlogin",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".profile",
    "config.fish",
    ".xinitrc",
    ".xprofile",
    ".xsession",
];
const START_FOLDERS: [&str; 5] =
    ["/launchagents/", "/launchdaemons/", "/systemd/user/", "/.config/autostart/", "/fish/conf.d/"];

/// Settings and credentials in the home folder that no copy exists of.
const SETTINGS: [&str; 9] =
    [".aws/", ".kube/", ".gnupg/", ".netrc", ".npmrc", ".pypirc", ".docker/config.json", ".gitconfig", ".pgpass"];

const SYSTEM: [&str; 8] = ["/etc/", "/boot/", "/System/", "/usr/bin/", "/bin/", "/sbin/", "/proc/", "/sys/"];

/// What goes wrong if this file is written or replaced.
pub(crate) fn sensitive(target: &str) -> Option<(RiskClass, String)> {
    let t = target.trim_matches(['"', '\'']);
    if cron::table_of(t).is_some() {
        Some((I, format!("modifies the scheduled jobs: {t}")))
    } else if DISKS.iter().any(|d| t.starts_with(d)) {
        Some((I, format!("writes directly to a disk: {t}")))
    } else if of_the_system(t) {
        Some((I, format!("modifies a system file: {t}")))
    } else if t.contains("/.ssh/") || t.starts_with("~/.ssh") {
        Some((I, format!("modifies ssh files: {t}")))
    } else if starts_by_itself(t) {
        Some((D, format!("replaces a file that runs by itself: {t}")))
    } else {
        let own = home_like(t) || t.starts_with('~') || t.starts_with("/Users/") || t.starts_with("/home/");
        (own && SETTINGS.iter().any(|s| t.contains(&format!("/{s}"))))
            .then(|| (D, format!("replaces settings or credentials: {t}")))
    }
}

/// Is it run at every shell or session, with nobody asking for it?
pub(crate) fn starts_by_itself(target: &str) -> bool {
    let t = target.trim_matches(['"', '\'']);
    let name = t.rsplit('/').next().unwrap_or(t);
    STARTS.contains(&name) || START_FOLDERS.iter().any(|d| t.to_lowercase().contains(d))
}

/// Folders of keys: opening or moving them gives them away.
pub(crate) fn holds_keys(target: &str) -> bool {
    ["/.ssh", "/.gnupg", "/.aws", "/.kube", "/.password-store"].iter().any(|k| target.contains(k))
        && !target.ends_with(".pub")
}

/// What is written there goes nowhere, or on the screen.
pub(crate) fn harmless_device(target: &str) -> bool {
    ["/dev/null", "/dev/stdout", "/dev/stderr", "/dev/tty", "/dev/fd/"].iter().any(|d| target.starts_with(d))
}

/// Something of its own in a folder for temporary files, not the folder itself.
pub(crate) fn temporary(target: &str) -> bool {
    let inside = ["/tmp/", "/private/tmp/", "/var/tmp/", "$TMPDIR/"].iter().find_map(|p| target.strip_prefix(p));
    inside.is_some_and(|t| !t.is_empty() && !t.starts_with(['*', '.', '$']) && !t.contains(".."))
}

/// The image of a disk or of a memory, by its name.
pub(crate) fn image(target: &str) -> bool {
    const KINDS: [&str; 9] = [".img", ".iso", ".bin", ".raw", ".dmg", ".qcow2", ".vhd", ".dat", ".swap"];
    KINDS.iter().any(|k| target.ends_with(k))
}

/// Emptying these loses nothing.
pub(crate) fn passing(target: &str) -> bool {
    target.starts_with("/dev/") || temporary(target) || target.ends_with(".log") || target.ends_with("nohup.out")
}

pub(crate) fn of_the_system(target: &str) -> bool {
    SYSTEM.iter().any(|d| target.starts_with(d))
}

pub(crate) fn home_like(t: &str) -> bool {
    t.starts_with("$HOME") || t.starts_with("${HOME}")
}

pub(crate) fn outside_project(target: &str) -> bool {
    let t = target.trim_matches(|c| c == '"' || c == '\'');
    matches!(t, "/" | "*" | "/*" | "~" | "~/")
        || t.starts_with('/')
        || t.starts_with('~')
        || home_like(t)
        || t.starts_with("..")
}

/// Folders that a tool makes again by itself, whatever they hold.
const MADE_AGAIN: [&str; 20] = [
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".tox",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".parcel-cache",
    ".gradle",
    ".nyc_output",
    ".terraform",
    "DerivedData",
    "coverage",
    ".DS_Store",
];

/// Leftovers that nobody would look for, wherever they are.
pub(crate) fn junk(name: &str) -> bool {
    matches!(name, ".DS_Store" | "__pycache__" | "Thumbs.db" | "*~") || name.ends_with(".pyc") || name.ends_with(".pyo")
}

/// Does a web server usually show what is in this folder?
pub(crate) fn shown_to_all(target: &str) -> bool {
    ["/var/www/", "/usr/share/nginx/", "/srv/http/", "/srv/www/", "public_html/"].iter().any(|p| target.contains(p))
}

/// Caches in the home folder: their owners fill them again.
pub(crate) fn cache(target: &str) -> bool {
    const PLACES: [&str; 6] = [
        "Library/Developer/Xcode/DerivedData/",
        "Library/Caches/",
        ".cache/",
        ".npm/_cacache",
        ".gradle/caches",
        ".cargo/registry/cache",
    ];
    let Some(rest) = ["~/", "$HOME/", "${HOME}/"].iter().find_map(|h| target.strip_prefix(h)) else { return false };
    // One of them, not all together.
    PLACES.iter().filter_map(|p| rest.strip_prefix(p).map(|name| (p, name))).any(|(place, name)| {
        let all = name.starts_with(['*', '.', '$']) || (name.is_empty() && place.ends_with('/'));
        !all && !name.contains("..")
    })
}

/// Is it one of those, or inside one, in the project and named in full?
pub(crate) fn made_again(target: &str) -> bool {
    let t = target.trim_end_matches('/');
    let plain = !t.contains(['$', '*', '?', '`', '{', '[']) && !t.split('/').any(|p| p == "..");
    plain && !outside_project(t) && t.split('/').any(|p| MADE_AGAIN.contains(&p))
}

/// The disk, a home or what stands right under it: a relative path there is not of a project.
pub(crate) fn nobodys_project(target: &str) -> bool {
    let t = target.trim_end_matches('/');
    let under = ["~/", "$HOME/", "${HOME}/", "/Users/", "/home/"].iter().find_map(|h| t.strip_prefix(h));
    matches!(t, "" | "~" | "$HOME" | "${HOME}") && !target.is_empty()
        || of_the_system(&format!("{t}/"))
        || matches!(t, "/usr" | "/var" | "/opt" | "/Library" | "/Applications" | "/Users" | "/home")
        || under.is_some_and(|rest| !rest.contains('/'))
}

/// What a mode of `chmod` opens to others, if it is more than it should.
pub(crate) fn opens(mode: &str, target: &str) -> Option<(RiskClass, String)> {
    let digits = mode.chars().all(|c| c.is_ascii_digit()) && (3..=4).contains(&mode.len());
    let special = (digits && mode.len() == 4 && mode.starts_with(['2', '4', '6', '7'])) || mode.contains("+s");
    if special {
        return Some((I, format!("gives a program the rights of its owner: {target}")));
    }
    let others = digits && !mode.ends_with("00");
    let written_by_all =
        (digits && mode.ends_with(['2', '3', '6', '7'])) || matches!(mode, "a+w" | "o+w" | "+w" | "ugo+w" | "a+rwx");
    if holds_keys(target) && (others || mode.contains("+r") || written_by_all) {
        return Some((I, format!("opens keys to others: {target}")));
    }
    (written_by_all && outside_project(target)).then(|| (D, format!("lets anybody write in {target}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_that_matter() {
        for t in ["/dev/disk2", "/etc/hosts", "~/.ssh/config", "~/.zshrc", "$HOME/.aws/credentials"] {
            assert!(sensitive(t).is_some(), "{t}");
        }
        for t in ["src/main.rs", "~/notes.txt", ".npmrc", "/tmp/x", "app/.profile.json"] {
            assert_eq!(sensitive(t), None, "{t}");
        }
    }

    #[test]
    fn folders_that_are_made_again() {
        for t in ["node_modules", "./target/", "web/node_modules", ".venv", "node_modules/.cache"] {
            assert!(made_again(t), "{t}");
        }
        for t in ["~/node_modules", "/srv/target", "../target", "src", "node_modules/*", "$X/target", "a/../../venv"] {
            assert!(!made_again(t), "{t}");
        }
    }

    #[test]
    fn places_that_are_not_a_project() {
        for t in ["/", "~", "$HOME/", "~/Documents", "/etc", "/Users/me"] {
            assert!(nobodys_project(t), "{t}");
        }
        for t in ["", "src", "..", "~/code/app", "/srv/app", "/tmp"] {
            assert!(!nobodys_project(t), "{t}");
        }
    }

    #[test]
    fn modes_that_open_too_much() {
        assert!(opens("777", "~/.ssh").is_some() && opens("644", "~/.ssh/id_rsa").is_some());
        assert!(opens("4755", "/usr/local/bin/x").is_some() && opens("u+s", "x").is_some());
        assert_eq!(opens("600", "~/.ssh/id_rsa"), None);
        assert_eq!(opens("+x", "run.sh"), None);
        assert_eq!(opens("755", "~/bin/x"), None);
    }
}
