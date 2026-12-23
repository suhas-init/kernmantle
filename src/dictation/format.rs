//! Exact spoken tokens only. No grammar repair or vocabulary substitutions.
#[derive(Clone, Copy, Default, PartialEq)]
enum Case {
    #[default]
    Normal,
    Capital,
    Upper,
    Lower,
}
#[derive(Clone, Default, PartialEq)]
pub struct Draft {
    pub text: String,
    case: Case,
}
pub fn capital(word: &str) -> String {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    first.to_uppercase().chain(chars).collect()
}

const SYMBOLS: &[(&str, &str)] = &[
    ("new paragraph", "\n\n"),
    ("new line", "\n"),
    ("newline", "\n"),
    ("full stop", "."),
    ("question mark", "?"),
    ("exclamation mark", "!"),
    ("exclamation point", "!"),
    ("open quotation marks", "“"),
    ("close quotation marks", "”"),
    ("open quote", "“"),
    ("close quote", "”"),
    ("open parentheses", "("),
    ("close parentheses", ")"),
    ("open parenthesis", "("),
    ("close parenthesis", ")"),
    ("semi colon", ";"),
    ("semicolon", ";"),
    ("colon", ":"),
    ("comma", ","),
    ("period", "."),
    ("hyphen", "-"),
    ("dash", "—"),
    ("apostrophe", "'"),
];

fn take<'a>(s: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = s.strip_prefix(keyword)?;
    (rest.is_empty() || rest.starts_with(' ')).then(|| rest.trim_start())
}
impl Draft {
    fn space(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with([' ', '\n', '(', '“', '-', '\'']) {
            self.text.push(' ');
        }
    }

    pub fn append(&mut self, mut words: &str, literal: bool) {
        if literal {
            self.space();
            self.text.push_str(words);
            return;
        }
        while !words.is_empty() {
            if let Some((case, rest)) = [
                ("uppercase next word", Case::Upper),
                ("upper case next word", Case::Upper),
                ("capitalize next word", Case::Capital),
                ("lowercase next word", Case::Lower),
                ("lower case next word", Case::Lower),
            ]
            .into_iter()
            .find_map(|(k, c)| take(words, k).map(|s| (c, s)))
            {
                self.case = case;
                words = rest;
                continue;
            }
            if let Some((symbol, rest)) = SYMBOLS
                .iter()
                .find_map(|(k, v)| take(words, k).map(|s| (*v, s)))
            {
                if matches!(symbol, "(" | "“" | "—") {
                    self.space();
                }
                self.text.push_str(symbol);
                words = rest;
                continue;
            }
            if let Some(rest) = words.strip_prefix("number ") {
                if let Some((n, tail)) = [
                    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
                    "ten", "eleven", "twelve",
                ]
                .into_iter()
                .enumerate()
                .find_map(|(n, k)| take(rest, k).map(|t| (n, t)))
                {
                    self.space();
                    self.text.push_str(&n.to_string());
                    words = tail;
                    continue;
                }
            }
            let (word, tail) = words.split_once(' ').unwrap_or((words, ""));
            let before = self.text.trim_end_matches([' ', '“', '”', '(', ')']);
            let start = before.is_empty() || before.ends_with(['.', '?', '!', '\n']);
            self.space();
            match self.case {
                Case::Upper => self.text.push_str(&word.to_uppercase()),
                Case::Lower => self.text.push_str(&word.to_lowercase()),
                Case::Capital => self.text.push_str(&capital(word)),
                Case::Normal if start || word == "i" => self.text.push_str(&capital(word)),
                Case::Normal => self.text.push_str(word),
            }
            self.case = Case::Normal;
            words = tail.trim_start();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn segments() {
        for (pieces,expected) in [
            (vec!["hello","comma how are you","question mark"],"Hello, how are you?"),
            (vec!["dear team comma new paragraph","thank you for your support full stop"],"Dear team,\n\nThank you for your support."),
            (vec!["open quote hello close quote colon uppercase next word","linux hyphen based number two"],"“Hello”: LINUX-based 2"),
            (vec!["open parentheses héllo close parentheses semicolon new line lowercase next word TEST"],"(Héllo);\ntest"),
        ]{
            let mut d=Draft::default();
            for piece in pieces{d.append(piece,false);}
            assert_eq!(d.text,expected);
        }
    }
}
