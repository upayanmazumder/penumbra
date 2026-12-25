//! The typed password.
//!
//! The buffer never grows past its first allocation, so no copy of the password is left behind
//! in freed memory. Every buffer zeroes itself on drop.

use zeroize::{Zeroize, Zeroizing};

/// The largest password in bytes.
pub(crate) const MAX_LEN: usize = 512;

/// The password that the user types.
pub(crate) struct Password(Zeroizing<String>);

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Password")
            .field("chars", &self.chars())
            .finish()
    }
}

impl Default for Password {
    fn default() -> Self {
        Self(empty())
    }
}

fn empty() -> Zeroizing<String> {
    Zeroizing::new(String::with_capacity(MAX_LEN))
}

impl Password {
    /// Appends text. Returns false and changes nothing when the result would pass [`MAX_LEN`].
    pub(crate) fn push(&mut self, text: &str) -> bool {
        if self.0.len() + text.len() > MAX_LEN {
            return false;
        }
        self.0.push_str(text);
        true
    }

    /// Removes the last character.
    pub(crate) fn pop(&mut self) {
        let Some((index, _)) = self.0.char_indices().next_back() else {
            return;
        };
        let mut shorter = empty();
        shorter.push_str(&self.0[..index]);
        self.0 = shorter;
    }

    /// Zeroes and empties the buffer.
    pub(crate) fn clear(&mut self) {
        self.0.zeroize();
    }

    /// Returns the number of characters.
    pub(crate) fn chars(&self) -> usize {
        self.0.chars().count()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Moves the password out and leaves an empty buffer.
    pub(crate) fn take(&mut self) -> Zeroizing<String> {
        std::mem::replace(&mut self.0, empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_by_character() {
        let mut password = Password::default();
        assert!(password.push("hé"));
        assert!(password.push("ł"));
        assert_eq!(password.chars(), 3);
        password.pop();
        assert_eq!(password.chars(), 2);
        assert_eq!(password.take().as_str(), "hé");
        assert!(password.is_empty());
        password.pop();
        assert!(password.is_empty());
    }

    #[test]
    fn refuses_to_grow() {
        let mut password = Password::default();
        assert!(password.push(&"a".repeat(MAX_LEN)));
        assert!(!password.push("b"));
        assert_eq!(password.chars(), MAX_LEN);
        password.clear();
        assert!(password.is_empty());
    }

    #[test]
    fn debug_hides_the_text() {
        let mut password = Password::default();
        password.push("secret");
        assert!(!format!("{password:?}").contains("secret"));
    }
}
