//! A check for chrono strftime formats.
//!
//! `penumbra-core` does not depend on chrono. This check accepts the specifiers that chrono
//! formats without error and rejects the rest.

/// Specifiers that take a padding modifier (`-`, `_` or `0`).
const NUMERIC: &[char] = &[
    'C', 'Y', 'y', 'q', 'm', 'd', 'e', 'w', 'u', 'U', 'W', 'G', 'g', 'V', 'j', 'H', 'k', 'I', 'l',
    'M', 'S', 'f', 's',
];

/// Specifiers that take no padding modifier.
const OTHER: &[char] = &[
    'b', 'h', 'B', 'a', 'A', 'D', 'x', 'F', 'v', 'R', 'T', 'X', 'r', 'P', 'p', 'Z', 'z', 'c', '+',
    't', 'n', '%',
];

/// Returns an error reason when `format` has a specifier that chrono cannot format.
pub(crate) fn check_format(format: &str) -> Result<(), String> {
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            continue;
        }
        let spec: String = chars.clone().take(4).collect();
        let len = specifier_len(&spec).ok_or_else(|| {
            let shown: String = spec.chars().take(1).collect();
            format!("%{shown} is not a valid chrono specifier in {format:?}")
        })?;
        for _ in 0..len {
            chars.next();
        }
    }
    Ok(())
}

/// Returns the number of chars after `%` that form one valid specifier.
fn specifier_len(spec: &str) -> Option<usize> {
    let mut chars = spec.chars();
    let first = chars.next()?;
    let second = chars.next();
    match first {
        '-' | '_' | '0' => second.filter(|c| NUMERIC.contains(c)).map(|_| 2),
        c if NUMERIC.contains(&c) || OTHER.contains(&c) => Some(1),
        '3' | '6' | '9' => (second == Some('f')).then_some(2),
        '.' => match second {
            Some('f') => Some(2),
            Some('3' | '6' | '9') => (chars.next() == Some('f')).then_some(3),
            _ => None,
        },
        ':' => {
            let colons = 1 + spec[1..].chars().take_while(|&c| c == ':').count();
            let next = spec.chars().nth(colons);
            (colons <= 3 && next == Some('z')).then_some(colons + 1)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rstest::rstest;

    #[rstest]
    #[case("%H:%M")]
    #[case("%I:%M %p")]
    #[case("%-I:%M")]
    #[case("%a %e %b, %H:%M:%S")]
    #[case("%H:%M:%S%.3f")]
    #[case("%T %:z %::z %:::z")]
    #[case("%6f %.f %Z %z")]
    #[case("100%% %R")]
    #[case("plain text")]
    #[case("")]
    fn accepts_valid_formats(#[case] format: &str) {
        assert_eq!(check_format(format), Ok(()));
    }

    #[rstest]
    #[case("%")]
    #[case("%H:%")]
    #[case("%Q")]
    #[case("%-a")]
    #[case("%#z")]
    #[case("%::::z")]
    #[case("%.4f")]
    #[case("%5f")]
    #[case("%é")]
    fn rejects_invalid_formats(#[case] format: &str) {
        assert!(check_format(format).is_err(), "{format:?} passed");
    }
}
