//! Keeps private words out of log lines.
//!
//! Error messages from HTTP clients and protocol libraries quote what they
//! handled: download links with their access tokens, account ids. Before such
//! a message is logged at a level that ships, pass it through [`words`].

/// What a private word is replaced with.
pub const HIDDEN: &str = "<link>";

/// Whether `word` looks like a link: it carries a scheme (`https://`).
pub fn is_link(word: &str) -> bool {
    word.contains("://")
}

/// `text` with each whitespace-separated word `private` picks replaced by
/// [`HIDDEN`], joined again with single spaces.
pub fn words(text: &str, private: impl Fn(&str) -> bool) -> String {
    text.split_whitespace()
        .map(|word| if private(word) { HIDDEN } else { word })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_words_are_hidden_and_the_rest_kept() {
        assert_eq!(
            words(
                "HTTP 410 for https://cdn.example/v/x?oh=1  (retry)",
                is_link
            ),
            "HTTP 410 for <link> (retry)"
        );
        assert_eq!(words("nothing private", is_link), "nothing private");
    }
}
