use crate::{Location, Result, diagnostic::error, value::MAX_TEXT};

pub(crate) const MAX_SOURCE: usize = 128 * 1024;
const MAX_TOKENS: usize = 24_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Word,
    Number,
    Text,
    Symbol,
    Eof,
}
#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub text: String,
    pub at: Location,
    pub(super) kind: Kind,
}

pub(super) fn lex(input: &str) -> Result<Vec<Token>> {
    if input.len() > MAX_SOURCE {
        return Err(error(
            "E090",
            "lex",
            "Program exceeds 128 KiB",
            "Split the program into smaller requests",
        ));
    }
    let mut loc = Location { line: 1, column: 1 };
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        if ch == '\n' {
            loc.line += 1;
            loc.column = 1;
            continue;
        }
        if ch.is_whitespace() {
            loc.column += 1;
            continue;
        }
        if input[i..].starts_with("//") {
            while chars.next_if(|(_, c)| *c != '\n').is_some() {
                loc.column += 1;
            }
            loc.column += 1;
            continue;
        }
        let kind = match ch {
            'a'..='z' | 'A'..='Z' | '_' => {
                while chars
                    .next_if(|(_, c)| c.is_ascii_alphanumeric() || *c == '_')
                    .is_some()
                {}
                Kind::Word
            }
            '0'..='9' => {
                while chars.next_if(|(_, c)| c.is_ascii_digit()).is_some() {}
                chars.next_if(|(_, c)| matches!(c, 'h' | 'm'));
                Kind::Number
            }
            '"' => {
                let mut escaped = false;
                loop {
                    match chars.next() {
                        None | Some((_, '\n')) => {
                            return Err(error(
                                "E001",
                                "lex",
                                "Unterminated string",
                                "Close the string on this line",
                            )
                            .at(loc));
                        }
                        Some((_, '"')) if !escaped => break,
                        Some((_, c)) => escaped = c == '\\' && !escaped,
                    }
                }
                Kind::Text
            }
            '=' | '!' | '<' | '>' => {
                chars.next_if(|(_, c)| *c == '=');
                Kind::Symbol
            }
            '{' | '}' | '(' | ')' | '.' | ':' | ',' | ';' | '+' | '-' | '*' | '/' => Kind::Symbol,
            _ => {
                return Err(error(
                    "E001",
                    "lex",
                    format!("Unexpected character {ch:?}"),
                    "Use ASCII identifiers and double-quoted strings",
                )
                .at(loc));
            }
        };
        let end = chars.peek().map_or(input.len(), |(j, _)| *j);
        let text = &input[i..end];
        if tokens.len() >= MAX_TOKENS
            || text.len() > MAX_TEXT
            || (kind == Kind::Word && text.len() > 80)
        {
            return Err(error(
                "E090",
                "lex",
                "Token or input limit exceeded",
                "Shorten the source or split the request",
            )
            .at(loc));
        }
        tokens.push(Token {
            text: text.into(),
            at: loc,
            kind,
        });
        loc.column += text.chars().count();
    }
    tokens.push(Token {
        text: String::new(),
        at: loc,
        kind: Kind::Eof,
    });
    Ok(tokens)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spans_count_unicode_and_ignore_comments() {
        let t = lex(" // 🦓\n query \"é\" >= 1h").unwrap();
        assert_eq!(t[2].text, ">=");
        assert_eq!(
            t[2].at,
            Location {
                line: 2,
                column: 12
            }
        );
        assert_eq!(t[3].text, "1h");
        assert!(lex("query \"unfinished").is_err());
    }
}
