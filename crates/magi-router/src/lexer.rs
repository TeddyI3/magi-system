//! Un lettore (volutamente piccolo) della sintassi della shell: quanto basta a
//! trovare i comandi semplici di una riga. Gestisce virgolette ed escape, i
//! separatori (`;` `&` `&&` `||` `|` `|&`, a capo, parentesi), le redirezioni e
//! le sostituzioni `$(…)`, `` `…` ``, `<(…)`, `>(…)`, il cui contenuto va
//! analizzato a sua volta. Non esegue espansioni: `$HOME` resta `$HOME`.

/// Un comando semplice: le parole (senza virgolette né escape) e le redirezioni.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Command {
    pub words: Vec<String>,
    /// Operatore e bersaglio, es. (`>`, `/dev/sda`).
    pub redirects: Vec<(String, String)>,
    /// Vero se riceve l'output del comando precedente tramite `|`.
    pub piped: bool,
}

/// Una riga letta: i comandi in ordine e il testo delle sostituzioni annidate.
#[derive(Debug, Default)]
pub struct Parsed {
    pub commands: Vec<Command>,
    pub nested: Vec<String>,
}

impl Parsed {
    /// La riga è un solo comando semplice, senza separatori né sostituzioni?
    pub fn simple(&self) -> Option<&Command> {
        match (self.commands.as_slice(), self.nested.is_empty()) {
            ([only], true) if !only.piped && only.redirects.is_empty() => Some(only),
            _ => None,
        }
    }
}

pub fn parse(src: &str) -> Parsed {
    Lexer::new(src).run()
}

struct Lexer {
    chars: Vec<char>,
    i: usize,
    word: String,
    in_word: bool,
    redirect: Option<String>,
    current: Command,
    out: Parsed,
}

impl Lexer {
    fn new(src: &str) -> Lexer {
        Lexer {
            chars: src.chars().collect(),
            i: 0,
            word: String::new(),
            in_word: false,
            redirect: None,
            current: Command::default(),
            out: Parsed::default(),
        }
    }

    fn peek(&self, ahead: usize) -> Option<char> {
        self.chars.get(self.i + ahead).copied()
    }

    fn run(mut self) -> Parsed {
        while let Some(c) = self.peek(0) {
            match c {
                '\\' => {
                    match self.peek(1) {
                        Some('\n') => {}
                        Some(n) => self.push(n),
                        None => self.push('\\'),
                    }
                    self.i += 2;
                }
                '\'' => {
                    self.i += 1;
                    self.in_word = true;
                    while let Some(n) = self.peek(0) {
                        self.i += 1;
                        if n == '\'' {
                            break;
                        }
                        self.word.push(n);
                    }
                }
                '"' => self.double_quoted(),
                '$' if self.peek(1) == Some('(') => self.substitution(1),
                '`' => self.backticks(),
                '<' | '>' if self.peek(1) == Some('(') => self.substitution(1),
                ' ' | '\t' => {
                    self.end_word();
                    self.i += 1;
                }
                '\n' | ';' | '(' | ')' => {
                    self.end_command(false);
                    self.i += 1;
                }
                '&' => match self.peek(1) {
                    Some('&') => {
                        self.end_command(false);
                        self.i += 2;
                    }
                    Some('>') => self.redirection(),
                    _ => {
                        self.end_command(false);
                        self.i += 1;
                    }
                },
                '|' => match self.peek(1) {
                    Some('|') => {
                        self.end_command(false);
                        self.i += 2;
                    }
                    Some('&') => {
                        self.end_command(true);
                        self.i += 2;
                    }
                    _ => {
                        self.end_command(true);
                        self.i += 1;
                    }
                },
                '>' | '<' => self.redirection(),
                '#' if !self.in_word => {
                    while self.peek(0).is_some_and(|n| n != '\n') {
                        self.i += 1;
                    }
                }
                c => {
                    self.push(c);
                    self.i += 1;
                }
            }
        }
        self.end_command(false);
        self.out
    }

    fn push(&mut self, c: char) {
        self.word.push(c);
        self.in_word = true;
    }

    fn double_quoted(&mut self) {
        self.i += 1;
        self.in_word = true;
        while let Some(c) = self.peek(0) {
            match c {
                '"' => {
                    self.i += 1;
                    return;
                }
                '\\' if matches!(self.peek(1), Some('"' | '\\' | '$' | '`' | '\n')) => {
                    if let Some(n) = self.peek(1).filter(|n| *n != '\n') {
                        self.word.push(n);
                    }
                    self.i += 2;
                }
                '$' if self.peek(1) == Some('(') => self.substitution(1),
                '`' => self.backticks(),
                c => {
                    self.word.push(c);
                    self.i += 1;
                }
            }
        }
    }

    /// `$(…)`, `<(…)`, `>(…)`: `skip` è la lunghezza del prefisso prima della `(`.
    fn substitution(&mut self, skip: usize) {
        let start = self.i;
        self.i += skip + 1;
        let body_start = self.i;
        let mut depth = 1;
        while let Some(c) = self.peek(0) {
            match c {
                '\\' => self.i += 1,
                '\'' => {
                    self.i += 1;
                    while self.peek(0).is_some_and(|n| n != '\'') {
                        self.i += 1;
                    }
                }
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                _ => {}
            }
            self.i += 1;
        }
        let end = self.i.min(self.chars.len());
        self.out.nested.push(self.chars[body_start..end].iter().collect());
        self.i = (end + 1).min(self.chars.len());
        let raw: String = self.chars[start..self.i].iter().collect();
        self.word.push_str(&raw);
        self.in_word = true;
    }

    fn backticks(&mut self) {
        self.i += 1;
        let mut body = String::new();
        while let Some(c) = self.peek(0) {
            self.i += 1;
            match c {
                '`' => break,
                '\\' => {
                    if let Some(n) = self.peek(0) {
                        body.push(n);
                        self.i += 1;
                    }
                }
                c => body.push(c),
            }
        }
        self.word.push_str(&format!("`{body}`"));
        self.in_word = true;
        self.out.nested.push(body);
    }

    fn redirection(&mut self) {
        // Un numero subito prima è il descrittore (2>): non è una parola.
        if self.in_word && !self.word.is_empty() && self.word.chars().all(|c| c.is_ascii_digit()) {
            self.word.clear();
            self.in_word = false;
        }
        self.end_word();
        let mut op = String::new();
        while let Some(c) = self.peek(0).filter(|c| matches!(c, '<' | '>' | '&' | '|')) {
            // `|` dopo `>` è `>|`; un `|` da solo resta una pipe.
            if c == '|' && !op.ends_with('>') {
                break;
            }
            op.push(c);
            self.i += 1;
            if op.len() >= 3 {
                break;
            }
        }
        self.redirect = Some(op);
    }

    fn end_word(&mut self) {
        if !self.in_word {
            return;
        }
        let word = std::mem::take(&mut self.word);
        self.in_word = false;
        match self.redirect.take() {
            Some(op) => self.current.redirects.push((op, word)),
            None => self.current.words.push(word),
        }
    }

    fn end_command(&mut self, piped_next: bool) {
        self.end_word();
        self.redirect = None;
        let next = Command { piped: piped_next, ..Command::default() };
        let done = std::mem::replace(&mut self.current, next);
        if !done.words.is_empty() || !done.redirects.is_empty() {
            self.out.commands.push(done);
        } else if piped_next {
            // `| |` o pipe in apertura: il prossimo comando non riceve nulla di noto.
            self.current.piped = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(src: &str) -> Vec<Vec<String>> {
        parse(src).commands.into_iter().map(|c| c.words).collect()
    }

    #[test]
    fn quotes_and_escapes() {
        assert_eq!(words(r#"echo "a b" 'c d' e\ f"#), [["echo", "a b", "c d", "e f"]]);
        assert_eq!(words(r#"\rm -rf x"#), [["rm", "-rf", "x"]]);
        assert_eq!(words(r#""rm" -rf x"#), [["rm", "-rf", "x"]]);
        assert_eq!(words(r#"echo "rm -rf ~""#), [["echo", "rm -rf ~"]]);
        assert_eq!(words("echo ''"), [["echo", ""]]);
    }

    #[test]
    fn separators() {
        assert_eq!(words("a; b && c || d & e"), [["a"], ["b"], ["c"], ["d"], ["e"]]);
        assert_eq!(words("a\nb"), [["a"], ["b"]]);
        assert_eq!(words("(a) {b; }"), [["a"], ["{b"], ["}"]]);
        let p = parse("curl x | sudo sh |& tee log");
        assert_eq!(p.commands.iter().map(|c| c.piped).collect::<Vec<_>>(), [false, true, true]);
    }

    #[test]
    fn redirections() {
        let p = parse("echo x > /dev/sda 2>/dev/null; cat < in");
        assert_eq!(p.commands[0].words, ["echo", "x"]);
        assert_eq!(
            p.commands[0].redirects,
            [(">".to_string(), "/dev/sda".to_string()), (">".into(), "/dev/null".into())]
        );
        assert_eq!(p.commands[1].redirects, [("<".to_string(), "in".to_string())]);
        assert_eq!(parse("ls &> log").commands[0].redirects[0].0, "&>");
    }

    #[test]
    fn substitutions_are_collected() {
        let p = parse("echo $(rm -rf ~) `shred x` \"$(dd of=/dev/sda)\" <(cat y)");
        assert_eq!(p.nested, ["rm -rf ~", "shred x", "dd of=/dev/sda", "cat y"]);
        assert_eq!(parse("echo $(a $(b))").nested, ["a $(b)"]);
    }

    #[test]
    fn comments_and_simple_lines() {
        assert_eq!(words("ls # rm -rf ~"), [["ls"]]);
        assert!(parse("cd /tmp").simple().is_some());
        assert!(parse("cd /tmp && rm -rf *").simple().is_none());
        assert!(parse("cd $(pwd)").simple().is_none());
    }
}
