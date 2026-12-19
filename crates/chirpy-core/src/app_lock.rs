//! The app lock's password check, shared by both windows: a salted PBKDF2
//! verifier is all that is stored, never the password. Checking or making
//! one takes tens of milliseconds, so callers run it off the interface
//! thread. The lock itself (when to lock, the form, what waits for the
//! unlock) belongs to each window.

use std::time::Duration;

use crate::util::{hex, unhex};

/// The shortest password Settings accepts, in characters.
pub const MIN_PASSWORD_CHARS: usize = 6;

/// PBKDF2-HMAC-SHA256 rounds for new verifiers, OWASP's current advice for
/// this function. About 60 ms here, paid once per unlock attempt.
pub const ROUNDS: u32 = 600_000;

/// The scheme name leading a stored verifier, so a later scheme can be told
/// apart and the rounds can change without breaking stored ones.
const SCHEME: &str = "pbkdf2-sha256";

/// Consecutive wrong passwords allowed before each try has to wait.
const FREE_TRIES: u32 = 3;

/// The longest wait between tries after repeated wrong passwords.
pub const MAX_WAIT: Duration = Duration::from_secs(30);

/// A stored verifier for `password`: `pbkdf2-sha256$rounds$salt$hash`, with
/// salt and hash in hex. Slow on purpose; call it off the interface thread.
pub fn verifier(password: &str) -> String {
    verifier_with_rounds(password, ROUNDS)
}

/// [`verifier`] with `rounds` of its own; tests use few to stay fast.
pub fn verifier_with_rounds(password: &str, rounds: u32) -> String {
    let rounds = std::num::NonZeroU32::new(rounds.max(1)).expect("at least one round");
    let salt: [u8; 16] = ring::rand::generate(&ring::rand::SystemRandom::new())
        .expect("the system random generator is unavailable")
        .expose();
    let mut hash = [0u8; 32];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        &salt,
        password.as_bytes(),
        &mut hash,
    );
    format!("{SCHEME}${rounds}${}${}", hex(&salt), hex(&hash))
}

/// Whether `password` matches a stored verifier. ring compares the derived
/// hash in constant time. Slow on purpose; call it off the interface thread.
pub fn verifies(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some(SCHEME), Some(rounds), Some(salt), Some(expected), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    // A hand-edited round count must not hang the checking thread for hours.
    let Some(rounds) = rounds
        .parse::<u32>()
        .ok()
        .filter(|rounds| *rounds <= 10 * ROUNDS)
        .and_then(std::num::NonZeroU32::new)
    else {
        return false;
    };
    let (Some(salt), Some(expected)) = (unhex(salt), unhex(expected)) else {
        return false;
    };
    ring::pbkdf2::verify(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        &salt,
        password.as_bytes(),
        &expected,
    )
    .is_ok()
}

/// How long the next try waits after `failures` wrong passwords in a row:
/// nothing for the first few, then one second doubling up to half a minute.
pub fn wait_after(failures: u32) -> Duration {
    match failures.checked_sub(FREE_TRIES) {
        None => Duration::ZERO,
        Some(extra) => Duration::from_secs(1u64 << extra.min(5)).min(MAX_WAIT),
    }
}
