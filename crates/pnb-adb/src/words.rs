// Developed by @davdxpx
//! Shell words as Python's `shlex` writes and reads them: the device's shell gets exactly the command lines 1.2 sent.

/// One word for the device's shell: as it is when it holds only `[A-Za-z0-9_@%+=:,./-]`, otherwise in single quotes
/// (`shlex.quote`).
pub fn quote(word: &str) -> String {
    if word.is_empty() {
        return "''".into();
    }
    let safe = |c: char| c.is_ascii_alphanumeric() || "_@%+=:,./-".contains(c);
    if word.chars().all(safe) {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', "'\"'\"'"))
    }
}

/// The words quoted and joined with spaces (`shlex.join`).
pub fn join<S: AsRef<str>>(words: &[S]) -> String {
    words
        .iter()
        .map(|w| quote(w.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A command line split as a POSIX shell does (`shlex.split`): single and double quotes, backslashes. None for an unclosed quote.
pub fn split(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => word.push(c),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('\\' | '"' | '$' | '`' | '\n') => word.push(c),
                            c => {
                                word.push('\\');
                                word.push(c);
                            }
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => {
                in_word = true;
                if let Some(c) = chars.next() {
                    word.push(c);
                }
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_python_quotes() {
        assert_eq!(quote(""), "''");
        assert_eq!(
            quote("/sdcard/Peanut_Roms/a.nup"),
            "/sdcard/Peanut_Roms/a.nup"
        );
        assert_eq!(quote("/sdcard/Peanut Roms"), "'/sdcard/Peanut Roms'");
        assert_eq!(quote("it's"), "'it'\"'\"'s'");
        assert_eq!(quote("pkg:game"), "pkg:game");
        assert_eq!(quote("é"), "'é'");
        assert_eq!(join(&["rm", "-rf", "/a b"]), "rm -rf '/a b'");
    }

    #[test]
    fn split_reads_what_quote_wrote() {
        for w in ["", "a b", "it's", "x\"y", "back\\slash", "$HOME"] {
            assert_eq!(split(&join(&["cmd", w])).unwrap(), ["cmd", w]);
        }
        assert_eq!(
            split(r#"a "b \"c\"" d\ e"#).unwrap(),
            ["a", "b \"c\"", "d e"]
        );
        assert_eq!(split("'open"), None);
    }
}
