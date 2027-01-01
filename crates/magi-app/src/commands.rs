//! What can be typed after a colon: one list for the helper that opens while a name is being
//! typed, for the help page and for the manual (`man/magi.1`), so that none of them lies.

/// A command as vim writes its own: what is in brackets may be left out.
#[derive(Debug)]
pub struct Command {
    /// `:m[ission] work`
    pub usage: &'static str,
    pub what: &'static str,
}

const fn command(usage: &'static str, what: &'static str) -> Command {
    Command { usage, what }
}

pub const COMMANDS: &[Command] = &[
    command(":m[ission] work", "makes it in a copy of the project; you decide"),
    command(":t[est] [what]", "tries it and runs the tests: a report"),
    command(":a[udit] [what]", "looks for holes, checks each one: a report"),
    command(":b[ase] [work]", "magi works on itself; alone, learns from errors"),
    command(":d[ispatch] work", "who would do it best, and why; starts nothing"),
    command(":missions [id]", "every mission so far; with an id, opens one"),
    command(":goal what", "gets there in several missions, one yes at a time"),
    command(":project", "what magi knows of it: missions, open problems"),
    command(":answer words", "to an archangel that asks you something"),
    command(":missed words", "it was not what you asked: magi learns from it"),
    command(":n[ote] fact", "remembers it for the next work on this project"),
    command(":notes [words]", "what is remembered: all, one, or about these words"),
    command(":p[refer] wish", "remembers it as yours, for every project"),
    command(":guide [approve]", "the project's MAGI.md and its commands"),
    command(":copy", "the text on screen alone, to select and copy"),
    command(":nodes", "who sits where"),
    command(":angels", "who does which job"),
    command(":h[elp]", "all that you can type, and the keys"),
    command(":q", "quit"),
];

impl Command {
    /// The least to type: `:m`.
    pub fn short(&self) -> &'static str {
        self.usage.split(['[', ' ']).next().unwrap_or_default()
    }

    /// The whole word: `:mission`.
    pub fn word(&self) -> String {
        self.usage.split(' ').next().unwrap_or_default().replace(['[', ']'], "")
    }
}

/// The commands that the name being typed can still become; none once it is over.
pub fn completing(typed: &str) -> Vec<&'static Command> {
    let typed = typed.trim_start();
    if !typed.starts_with(':') || typed.contains(char::is_whitespace) {
        return Vec::new();
    }
    COMMANDS.iter().filter(|c| c.word().starts_with(typed)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_shrinks_as_the_name_is_typed() {
        let words = |typed: &str| completing(typed).iter().map(|c| c.word()).collect::<Vec<_>>();
        assert_eq!(words(":").len(), COMMANDS.len());
        assert_eq!(words(":m"), [":mission", ":missions", ":missed"]);
        assert_eq!(words(":missions"), [":missions"]);
        for typed in ["", "ls", ":m ", ":m fix the login", ":zz", "? why"] {
            assert!(words(typed).is_empty(), "{typed:?}");
        }
    }

    #[test]
    fn a_command_has_a_short_and_a_whole_name() {
        let names = |i: usize| (COMMANDS[i].short(), COMMANDS[i].word());
        assert_eq!(names(0), (":m", ":mission".to_string()));
        assert_eq!(names(5), (":missions", ":missions".to_string()));
    }
}
