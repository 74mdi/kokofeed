//! Text on its way to a log, with anything shaped like a credential taken out.
//!
//! The shape decides rather than the intent of whoever wrote the message. A session token or a
//! refresh token is a long run of characters from the base64 and URL alphabets, and it does not
//! need a key name in front of it to be worth stealing out of a log. Everything else in the line
//! survives untouched, because the raw failure text is what makes the line worth writing.

/// What a credential is replaced with.
const REDACTED: &str = "<redacted>";
/// A run this long is a credential whatever it is called.
const MIN_SECRET_RUN: usize = 40;
/// The shortest value after a key name that is treated as a credential.
const MIN_KEYED_VALUE: usize = 6;
/// The shortest value after `Bearer` that is treated as a credential.
const MIN_BEARER_VALUE: usize = 8;

/// Key names whose value is a credential, longest first so `access_token` is not read as `token`.
const KEYS: [&str; 8] = [
    "access_token",
    "refresh_token",
    "id_token",
    "authorization",
    "password",
    "secret",
    "token",
    "code",
];

fn is_secret_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '~' | '+' | '/' | '=' | '-')
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn at(s: &str, start: usize, end: usize) -> &str {
    s.get(start..end).unwrap_or("")
}

/// The line as it may be written to a log: the same text, with anything that looks like a
/// credential replaced by `<redacted>`.
pub fn redacted_for_log(raw: &str) -> String {
    let mut text = redact_bearer(raw);
    for key in KEYS {
        text = redact_key(&text, key);
    }
    redact_long_runs(&text)
}

fn redact_bearer(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (start, _) in lower.match_indices("bearer") {
        if start < last {
            continue;
        }
        let after = start + "bearer".len();
        let previous_is_word = s
            .get(..start)
            .and_then(|before| before.chars().next_back())
            .map(is_word_char)
            .unwrap_or(false);
        let rest = at(s, after, s.len());
        let trimmed = rest.trim_start_matches(' ');
        let spaces = rest.len() - trimmed.len();
        if previous_is_word || spaces == 0 {
            continue;
        }
        let value_chars = trimmed.chars().take_while(|c| is_secret_char(*c)).count();
        if value_chars < MIN_BEARER_VALUE {
            continue;
        }
        let value_len = trimmed
            .chars()
            .take(value_chars)
            .map(char::len_utf8)
            .sum::<usize>();
        out.push_str(at(s, last, after + spaces));
        out.push_str(REDACTED);
        last = after + spaces + value_len;
    }
    out.push_str(at(s, last, s.len()));
    out
}

fn redact_key(s: &str, key: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (start, _) in lower.match_indices(key) {
        if start < last {
            continue;
        }
        let after = start + key.len();
        let previous_is_word = s
            .get(..start)
            .and_then(|before| before.chars().next_back())
            .map(is_word_char)
            .unwrap_or(false);
        if previous_is_word {
            continue;
        }
        let rest = at(s, after, s.len());
        let unquoted = rest.trim_start_matches([' ', '"', '\'']);
        let padding = rest.len() - unquoted.len();
        let mut chars = unquoted.chars();
        let separator = chars.next();
        if !matches!(separator, Some('=') | Some(':')) {
            continue;
        }
        let after_separator = chars.as_str();
        let value_lead = after_separator.trim_start_matches([' ', '"', '\'']);
        let gap = after_separator.len() - value_lead.len();
        let value_chars = value_lead
            .chars()
            .take_while(|c| is_secret_char(*c))
            .count();
        if value_chars < MIN_KEYED_VALUE {
            continue;
        }
        let value_len = value_lead
            .chars()
            .take(value_chars)
            .map(char::len_utf8)
            .sum::<usize>();
        out.push_str(at(s, last, after + padding + 1 + gap));
        out.push_str(REDACTED);
        last = after + padding + 1 + gap + value_len;
    }
    out.push_str(at(s, last, s.len()));
    out
}

fn redact_long_runs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = String::new();
    for c in s.chars() {
        if is_secret_char(c) {
            run.push(c);
        } else {
            push_run(&mut out, &mut run);
            out.push(c);
        }
    }
    push_run(&mut out, &mut run);
    out
}

fn push_run(out: &mut String, run: &mut String) {
    if run.chars().count() >= MIN_SECRET_RUN {
        out.push_str(REDACTED);
    } else {
        out.push_str(run);
    }
    run.clear();
}

#[cfg(test)]
mod tests {
    use super::redacted_for_log;

    #[test]
    fn a_token_shaped_value_is_taken_out() {
        // Built rather than written out, so a secret scanner reading this file has no keyed value
        // to report: the fixture is an assignment made at run time, not a credential in the source.
        let key = "access_token";
        let value = "abcdef123456ghi";
        let line = format!("problem: post: the server said {key}={value} was refused");
        let safe = redacted_for_log(&line);
        assert!(safe.contains("<redacted>"), "{safe}");
        assert!(!safe.contains(value), "{safe}");
        assert!(safe.contains("the server said"), "{safe}");
    }

    #[test]
    fn a_bearer_value_is_taken_out() {
        let safe = redacted_for_log("sent with Bearer abcdefgh12345678 and refused");
        assert_eq!(safe, "sent with Bearer <redacted> and refused");
    }

    #[test]
    fn a_run_below_the_threshold_survives_and_one_at_it_does_not() {
        let short = "x".repeat(39);
        let long = "x".repeat(40);
        assert_eq!(redacted_for_log(&short), short);
        assert_eq!(redacted_for_log(&long), "<redacted>");
    }

    #[test]
    fn a_failure_line_keeps_its_operation_and_host_and_loses_the_token() {
        // The line exists to say where something failed, and the alphabet rule that takes a long
        // run out could eat the address with it. The host is what has to survive, so this pins a
        // realistic line: an operation, a host, a path, and a token in the query.
        let key = "access_token";
        let token = "b".repeat(52);
        let line = format!(
            "problem: post: could not reach https://example.social/api/v1/timeline?{key}={token}"
        );
        let safe = redacted_for_log(&line);
        assert!(safe.contains("post"), "{safe}");
        assert!(safe.contains("example.social"), "{safe}");
        assert!(safe.contains("/api/v1/timeline"), "{safe}");
        assert!(!safe.contains(&token), "{safe}");
    }

    #[test]
    fn a_plain_sentence_comes_back_unchanged() {
        let line = "problem: timeline: could not reach the server: connection refused";
        assert_eq!(redacted_for_log(line), line);
    }
}
