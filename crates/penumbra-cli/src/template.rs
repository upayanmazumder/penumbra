//! The `status --format` template.

/// The keys a template may use.
pub(crate) const KEYS: [&str; 7] = [
    "title", "artist", "album", "status", "color_a", "color_b", "player",
];

/// An error in a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TemplateError {
    /// A key is not in [`KEYS`].
    UnknownKey(String),
    /// A `{` has no closing `}`.
    Unclosed,
    /// A `}` has no opening `{`. Write `}}` for a literal brace.
    StrayClose,
}

impl std::fmt::Display for TemplateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownKey(key) => write!(
                f,
                "unknown template key {{{key}}}. Use one of {}",
                KEYS.map(|k| format!("{{{k}}}")).join(" ")
            ),
            Self::Unclosed => f.write_str("the template has a { without a closing }"),
            Self::StrayClose => {
                f.write_str("the template has a } without an opening {. Write }} for a brace")
            }
        }
    }
}

/// Fills `template` with the values that `lookup` returns for each key.
pub(crate) fn render(
    template: &str,
    lookup: impl Fn(&str) -> String,
) -> Result<String, TemplateError> {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                out.push('{');
            }
            '{' => {
                let mut key = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => key.push(c),
                        None => return Err(TemplateError::Unclosed),
                    }
                }
                if !KEYS.contains(&key.as_str()) {
                    return Err(TemplateError::UnknownKey(key));
                }
                out.push_str(&lookup(&key));
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                out.push('}');
            }
            '}' => return Err(TemplateError::StrayClose),
            c => out.push(c),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rstest::rstest;

    fn upper(key: &str) -> String {
        key.to_uppercase()
    }

    #[rstest]
    #[case("{artist} - {title}", "ARTIST - TITLE")]
    #[case("{{literal}} {status}", "{literal} STATUS")]
    #[case("{color_a}{color_b}", "COLOR_ACOLOR_B")]
    #[case("plain", "plain")]
    #[case("", "")]
    fn renders(#[case] template: &str, #[case] expected: &str) {
        assert_eq!(render(template, upper).unwrap(), expected);
    }

    #[rstest]
    #[case("{nope}", TemplateError::UnknownKey("nope".into()))]
    #[case("{title", TemplateError::Unclosed)]
    #[case("title}", TemplateError::StrayClose)]
    fn rejects(#[case] template: &str, #[case] err: TemplateError) {
        assert_eq!(render(template, upper).unwrap_err(), err);
    }

    proptest! {
        #[test]
        fn text_without_braces_is_unchanged(text in "[^{}]*") {
            prop_assert_eq!(render(&text, upper).unwrap(), text);
        }

        #[test]
        fn escaped_braces_round_trip(text in "[^{}]*") {
            let escaped = format!("{{{{{text}}}}}");
            prop_assert_eq!(render(&escaped, upper).unwrap(), format!("{{{text}}}"));
        }

        #[test]
        fn never_panics(text in ".*") {
            let _ = render(&text, upper);
        }
    }
}
