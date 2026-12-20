//! Secret detection and scrubbing: one pattern, used by every module that writes or sends text (playbook bullets,
//! codices, traces, lint, LLM prompts, artifacts). A leaf module: it depends on nothing else in the crate.

use regex::Regex;
use std::sync::OnceLock;

const PATTERN: &str = concat!(
    r"(\bsk-[A-Za-z0-9_-]{20,}|\b[sr]k_(?:live|test)_[A-Za-z0-9]{16,}", // OpenAI/Anthropic, Stripe
    r"|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}",
    r"|glpat-[A-Za-z0-9_-]{20,}|npm_[A-Za-z0-9]{36}|AIza[0-9A-Za-z_-]{35}",
    r"|AKIA[0-9A-Z]{16}|xox[abprs]-[A-Za-z0-9-]{10,}|-----BEGIN [A-Z ]*PRIVATE KEY",
    r"|eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+", // JWT
    r"|bearer\s+[A-Za-z0-9._~+/-]{20,}=*",
    r"|[a-z][a-z0-9+.-]*://[^\s:/@]+:[^\s/@]+@", // credentials in a URL
    // key = value, also a quoted JSON key: "api_key": "..."
    r#"|(?:api[_-]?key|token|password|secret)["']?\s*[:=]\s*\S{8,})"#,
);

fn re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(&format!("(?i){PATTERN}")).expect("secret pattern is valid"))
}

pub fn is_secret(text: &str) -> bool {
    re().is_match(text)
}

pub fn scrub_secrets(text: &str) -> String {
    re().replace_all(text, "[REDACTED_SECRET]").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detects_and_scrubs() {
        assert!(is_secret("token: abcdefghijklmnop"));
        assert!(is_secret("ghp_123456789012345678901234567890123456"));
        assert!(!is_secret("plain prose about tokens and passwords"));
        assert!(!scrub_secrets("key sk-abcdefghijklmnopqrstu").contains("sk-abc"));
    }

    #[test]
    fn test_formats_missed_before_2_11_3() {
        for s in [
            r#"{"api_key": "abcdefghijklmnop"}"#,
            r#"{'password': 'hunter2hunter2'}"#,
            "gho_abcdefghijklmnopqrstuvwxyz0123",
            "ghs_abcdefghijklmnopqrstuvwxyz0123",
            "glpat-abcdefghijklmnopqrst",
            "npm_abcdefghijklmnopqrstuvwxyz0123456789",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NSJ9.c2lnbmF0dXJl",
            "Authorization: Bearer abcdefghijklmnopqrstuvwxyz",
            "postgres://admin:s3cretpw@db.internal:5432/app",
        ] {
            assert!(is_secret(s), "{s}");
        }
        let fake_gcp = ["AIza", "SyA-abcdefghijklmnopqrstuvwxyz12345"].concat();
        assert!(is_secret(&fake_gcp), "{fake_gcp}");
        for s in [
            "token: short",
            "the password field is required",
            "see https://example.com/path:with@colon",
            "bearer of bad news",
            "risk_assessment_of_the_tasks_here",
            "npm_install",
        ] {
            assert!(!is_secret(s), "{s}");
        }
    }
}
