//! Masks anything that looks like a credential before it is stored, indexed or handed to an agent.
use regex::{Captures, Regex};
use std::{borrow::Cow, sync::OnceLock};

const MASK: &str = "[REDACTED]";

struct Rules {
    whole: Vec<Regex>,
    prefixed: Regex,
    url_login: Regex,
    named: Regex,
    long: Regex,
}

fn rules() -> &'static Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    RULES.get_or_init(|| {
        let re = |s: &str| Regex::new(s).expect("valid pattern");
        Rules {
            whole: vec![
                re(r"(?s)-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|\z)"),
                re(r"(?-u:\b)(?:AIza|AKIA|ASIA|ya29\.)[A-Za-z0-9_\-]{12,}"),
                re(r"(?-u:\b)eyJ[A-Za-z0-9_\-]{10,}(?:\.[A-Za-z0-9_\-]+)+"),
                re(r"(?i-u)\bbearer[ \t]+[A-Za-z0-9_\-.=+/]{16,}"),
                re(r"(?-u:\b)(?:[A-Fa-f0-9]{32}|[A-Fa-f0-9]{48,})(?-u:\b)"),
            ],
            prefixed: re(r"(?-u:\b)(?:sk|pk|rk|sess|ghp|gho|ghu|ghs|ghr|github_pat|glpat|xox[abprs]|hf|gsk|xai|nvapi|npm|pypi|dop_v1|tskey|whsec|cfut|cfat|xkeysib|xsmtpsib|GOCSPX|rzp_live|rzp_test)[-_]([A-Za-z0-9_\-]{8,})"),
            url_login: re(r"([a-z][a-z0-9+.\-]*://[^\s:/@]+:)([^\s@/]{3,})@"),
            named: re(
                r#"(?i)((?:pass(?:word|wd|phrase|code)?|pwd|secret|token|api[_ -]?key|access[_ -]?key|private[_ -]?key|credential)[a-z0-9_]*["'`*]{0,3}[ \t]*(?:[:=]|\bis\b)[ \t]*["'`*]{0,3})([^\s"'`,;)<>|]{6,})"#,
            ),
            long: re(r"[A-Za-z0-9_\-+]{28,}"),
        }
    })
}

/// A value that is code or a placeholder, not a secret.
fn harmless(v: &str) -> bool {
    v.starts_with(['$', '{', '[', '<', '/', '~', '(', '%'])
        || v.contains("REDACTED")
        || v.contains("process.env")
        || v.contains("import.meta")
        || v.contains("(")
        || !v.bytes().any(|b| b.is_ascii_digit() || b"!@#%^&*+=".contains(&b))
}

/// Random-looking text: one unbroken run mixing upper case, lower case and digits.
fn random(v: &str) -> bool {
    v.split(['-', '_', '+']).any(|p| {
        p.len() >= 24
            && p.bytes().any(|b| b.is_ascii_uppercase())
            && p.bytes().any(|b| b.is_ascii_lowercase())
            && p.bytes().filter(u8::is_ascii_digit).count() >= 2
    })
}

/// Returns the masked text and how many places were masked.
pub fn redact(text: &str) -> (Cow<'_, str>, usize) {
    let r = rules();
    let mut out = Cow::Borrowed(text);
    let mut hits = 0;
    let mut pass = |re: &Regex, f: &dyn Fn(&Captures) -> Option<String>| {
        let mut n = 0;
        let next = re.replace_all(&out, |c: &Captures| match f(c) {
            Some(s) => {
                n += 1;
                s
            }
            None => c[0].to_string(),
        });
        if n > 0 {
            hits += n;
            out = Cow::Owned(next.into_owned());
        }
    };
    for re in &r.whole {
        pass(re, &|_| Some(MASK.into()));
    }
    // Real keys have digits; words such as `npm-install-script` don't.
    pass(&r.prefixed, &|c| (c[0].starts_with("rzp_") || (c[1].len() >= 12 && c[1].bytes().any(|b| b.is_ascii_digit()))).then(|| MASK.into()));
    pass(&r.url_login, &|c| (!harmless_login(&c[2])).then(|| format!("{}{MASK}@", &c[1])));
    pass(&r.named, &|c| (!harmless(&c[2])).then(|| format!("{}{MASK}", &c[1])));
    pass(&r.long, &|c| random(&c[0]).then(|| MASK.into()));
    (out, hits)
}

fn harmless_login(v: &str) -> bool {
    v.starts_with(['$', '{', '[', '<']) || v.contains("REDACTED")
}

#[cfg(test)]
mod tests {
    use super::redact;

    // Built at run time so no key-shaped text sits in the source.
    fn fake(prefix: &str) -> String {
        format!("{prefix}{}", "aB3dE5gH7jK9mN1pQ3sT5vW7")
    }

    #[test]
    fn masks_credentials() {
        let cases = [
            fake("sk-or-v1-"),
            fake("ghp_"),
            fake("AIza"),
            fake("AKIA"),
            format!("Authorization: Bearer {}", fake("x")),
            format!("postgres://app:{}@db/x", "hunter22"),
            "DB_PASSWORD=correct-horse-9".into(),
            "the password is river@482".into(),
            format!("API_KEY=\"{}\"", "abc123def456"),
            format!("-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----", fake("M")),
            format!("eyJ{}.eyJ{}.{}", "hbGciOiJIUzI1NiJ9", "zdWIiOiIxMjM0NTY3", "abcDEF123456"),
            "0123456789abcdef0123456789abcdef".into(),
        ];
        for c in cases {
            let (out, n) = redact(&c);
            assert!(n > 0 && out.contains("[REDACTED]"), "not masked: {c}");
            for secret in ["aB3dE5gH", "hunter22", "correct-horse", "river@482", "abc123def", "0123456789abcdef"] {
                assert!(!out.contains(secret), "leaked in: {out}");
            }
        }
    }

    #[test]
    fn keeps_ordinary_text() {
        for c in [
            "password: string",
            "const token = process.env.TOKEN_1",
            "API_KEY=$OPENROUTER_API_KEY_1",
            "commit d5617b4512b5c0ffee0123456789abcdef012345",
            "/Users/me/Library/Application-Support/scratch-workspaces-03a29c4f-1529-444b-8479-94a257c37611",
            "src/lib/clone/parity.ts and test_handbook_coverage.py",
            "the token is checked on every request",
            "run npm-install-scripts-check first",
            "postgres://app:$DB_PASS@db/x",
        ] {
            assert_eq!(redact(c).1, 0, "wrongly masked: {c} -> {}", redact(c).0);
        }
    }
}
