//! Secret detection and scrubbing: one search, used by every module that writes or sends text (playbook bullets,
//! codices, traces, lint, LLM prompts, artifacts). A leaf module: it depends on nothing else in the crate.

use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;

// Every process that writes a ledger row compiles these, the session start included. ASCII classes (`-u`) compile
// faster, and no secret needs more.

/// Formats that only a secret has.
static FORMAT: LazyLock<Regex> = LazyLock::new(|| {
    let formats = concat!(
        r"(?i-u)\bsk-[A-Za-z0-9_-]{20,}|\b[sr]k_(?:live|test)_[A-Za-z0-9]{16,}", // OpenAI/Anthropic, Stripe
        r"|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|glpat-[A-Za-z0-9_-]{20,}",
        r"|npm_[A-Za-z0-9]{36}|pypi-AgE[A-Za-z0-9_-]{40,}|\bhf_[A-Za-z0-9]{30,}",
        r"|AIza[0-9A-Za-z_-]{35}|GOCSPX-[A-Za-z0-9_-]{20,}", // Google
        r"|(?-i:AKIA[0-9A-Z]{16}|\bASIA[0-9A-Z]{16})",       // AWS, in capitals only
        r"|xox[abeprs]-[A-Za-z0-9-]{10,}|\bxapp-[0-9]-[A-Za-z0-9-]{10,}", // Slack
        r"|\bSG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}",    // SendGrid
        r"|\b[0-9]{8,10}:AA[A-Za-z0-9_-]{30,}",              // Telegram bot
        r"|eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+", // JWT
        // the key itself too, or scrubbing would leave it in place
        r"|-----BEGIN [A-Z ]*PRIVATE KEY(?su:.*?)(?:-----END [A-Z ]*PRIVATE KEY[A-Z ]*-----|\z)",
    );
    Regex::new(formats).expect("static regex")
});

/// Places where a secret stands without a name. The group is what stands there; it can be a placeholder.
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    let places = concat!(
        r"(?i-u)bearer\s+([A-Za-z0-9._~+/-]{20,}=*)",
        r"|[a-z][a-z0-9+.-]*://(?u:[^\s:/@]+:([^\s/@]+)@)", // credentials in a URL
        r"|hooks\.slack\.com/[a-z]+/(?:[A-Za-z0-9_-]+/)+([A-Za-z0-9_-]{16,})",
        r"|discord(?:app)?\.com/api/webhooks/[0-9]+/([A-Za-z0-9_-]{16,})",
    );
    Regex::new(places).expect("static regex")
});

/// `name = value` up to the value, also as a JSON key or in Markdown bold. Groups: the name, what closes it, what
/// follows the sign, the quote that opens the value.
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    let name = concat!(
        r"(?i-u)([\w.-]*(?:(?:api|access|account|auth|secret|private|signing|encryption|master)[ _-]?key",
        r"|token|password|passphrase|secret|passwd|pass|pwd))",
        r#"(["'`*]*)\s*(?::=|=>|[:=])(\*\*\s)?\s*(["'`]?)"#,
    );
    Regex::new(name).expect("static regex")
});

/// Stands in for a secret: `<your-key>`, `${TOKEN}`, `$HOME/.token`, `%TOKEN%`, `{{token}}`, `[REDACTED]`, `********`,
/// `YOUR_API_KEY`, `required`, a JSON object, or the next key of a YAML block. The last bracket can be cut off.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    let forms = concat!(
        r"^(?:<[\w .:/-]*>|[\[{(](?:[A-Za-z_ .-]{3,}(?:$|[\]})])|$)|[\[{][\[{\x22']|[A-Za-z_-]+:$",
        r"|[xX*.#0\u{2022}_-]+$|[A-Z]+(?:_[A-Z]+)+$",
        r"|\$(?:[{(]|env:|\w+(?:(?:[./]|->|::)[\w.-]+)*$)|%\w+%|%\(",
        r"|(?i:your|example|dummy|insert|replace|enter)[-_ ]",
        r"|(?i:required|optional|undefined|password|passwd|secret|string|token|changeme|redacted|example|postgres)$)",
    );
    Regex::new(forms).expect("static regex")
});

/// Code that fetches or types a secret: `getToken(session)`, `os.environ["API_KEY"]`, `Option<String>`, `&'static str`.
static CALL: LazyLock<Regex> = LazyLock::new(|| {
    let call = concat!(
        r"^(?:[A-Za-z_]\w*(?:(?:\.|::|->|\?\.)\w+)*!?",
        r#"(?:\((?:\s*$|(?:[^()]|\([^()]*\))*\))|\[(?:["'][\w.-]*["']|\w+)\]|<&?'?\w[\w:, <>\[\]]*>)"#,
        r"|&(?:'\w+ |mut |self\.|str\b|String\b))",
    );
    Regex::new(call).expect("static regex")
});

/// Code that names one: `process.env.API_KEY`, `config.apiKey`, `sessionToken`, `user_password`. Only letters, and one of
/// the words has to say so: "winter.summer.staple" and "MonkeyOrangeHorse" are passwords.
static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
    let variable = concat!(
        r"^(?:[A-Za-z_.:>?-]*(?:_|\.|::|->|\?\.))?",
        r"(?:(?i:env|key|token|pass|password|passwd|passphrase|pwd|secret|cred|credential)s?",
        r"|[A-Za-z][a-z]*(?:[A-Z][a-z]+)*?(?:Key|Token|Pass|Password|Passwd|Passphrase|Pwd|Secret|Credential)s?)",
        r"(?:(?:[A-Z_]|\.|::|->|\?\.)[A-Za-z_.:>?-]*)?$",
    );
    Regex::new(variable).expect("static regex")
});

/// Whether `value`, found under `name`, is a secret and not something that stands in for one. `line` is the text from
/// the value on, `loose` a name that prose has as well ("API key", a bold "**Token:**").
fn is_value(name: &str, value: &str, line: &str, quote: Option<char>, loose: bool) -> bool {
    let quoted = quote.is_some();
    let name = name.to_lowercase();
    let min = if quoted { 6 } else { 8 };
    if value.chars().count() < min
        || PLACEHOLDER.is_match(value)
        || (!quoted && (CALL.is_match(line) || VARIABLE.is_match(value)))
    {
        return false;
    }
    // "First pass: the parser", "compass" and `PWD=/home/me` are no passwords, `DB_PASS=` is one
    let short = ["passwd", "pass", "pwd"]
        .iter()
        .find_map(|w| name.strip_suffix(w));
    let sure = match short {
        None => !loose,
        Some(before) if before.ends_with(char::is_alphanumeric) => return false,
        Some(before) => before.ends_with(['_', '.']) && !loose,
    };
    let mixed = value.contains(|c: char| c.is_ascii_digit())
        && value.contains(char::is_alphabetic)
        && !value.contains(['/', '\\']);
    // "Pass: `semantic` becomes the default": in prose a backtick marks code, it does not quote a password
    let code = quote == Some('`') && short == Some("");
    (quoted && !code) || sure || mixed
}

/// Where the secrets in `text` are, by position. Finding and scrubbing both go by this, so they always agree.
pub fn find(text: &str) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = FORMAT.find_iter(text).map(|m| m.range()).collect();
    let mut at = 0;
    while let Some(cap) = PLACE.captures_at(text, at) {
        let value = (1..cap.len())
            .find_map(|i| cap.get(i))
            .expect("a group per place");
        let real = !PLACEHOLDER.is_match(value.as_str());
        at = if real { value.end() } else { value.start() };
        found.extend(real.then(|| value.range()));
    }
    let mut at = if text.contains([':', '=']) {
        0
    } else {
        text.len()
    };
    while let Some(cap) = NAME.captures_at(text, at) {
        let start = cap.get(0).expect("group 0").end();
        let quote = cap.get(4).and_then(|q| q.as_str().chars().next());
        let ends = |c: char| match quote {
            Some(q) => c == q || c == '\n',
            None => c.is_whitespace(),
        };
        let bare = |v: &str| match quote {
            Some(_) => v.len(),
            None => v
                .trim_end_matches([',', ';', ')', ']', '}', '"', '\'', '`', '.', '|'])
                .len(),
        };
        // judged by its first 200 characters: in a minified file the rest is the whole file, for every name in it
        let rest = &text[start..];
        let near = &rest[..rest.char_indices().nth(200).map_or(rest.len(), |(i, _)| i)];
        let value = near.split(ends).next().unwrap_or_default();
        let value = &value[..bare(value)];
        let line = near.lines().next().unwrap_or_default();
        let loose = cap[1].contains(' ') || cap[2].contains('*') || cap.get(3).is_some();
        // "set `DB_PASS=` first": this backtick ends the code that the name is in, no value starts here
        let closes = quote == Some('`') && !cap[2].contains('`') && {
            let before = &text[..cap.get(1).expect("the name").start()];
            let line = before.rsplit('\n').next().unwrap_or_default();
            line.matches('`').count() % 2 == 1
        };
        at = start;
        if !closes && is_value(&cap[1], value, line, quote, loose) {
            at += bare(rest.split(ends).next().unwrap_or_default());
            found.push(start..at);
        }
    }
    found.sort_by_key(|r| r.start);
    found
}

pub fn is_secret(text: &str) -> bool {
    !find(text).is_empty()
}

pub fn scrub_secrets(text: &str) -> String {
    let (mut out, mut done) = (String::new(), 0);
    for secret in find(text) {
        if secret.start >= done {
            out.push_str(&text[done..secret.start]);
            out.push_str("[REDACTED_SECRET]");
        }
        done = done.max(secret.end);
    }
    out + &text[done..]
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

    /// Both lists come from real notes and code. The well-known formats are put together here, because GitHub refuses a
    /// push with a string that looks like a live key.
    #[test]
    fn test_real_secrets_are_found_and_look_alikes_are_not() {
        let known = |parts: &[&str]| parts.concat();
        let real = [
            "aws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYzzzzzzzzzz".to_string(),
            "DB_PASS=correcthorsebattery".into(),
            "SMTP_PASS: hunter2hunter2".into(),
            "spring.mail.pass=correcthorse".into(),
            "passwd: hunter2hunter2".into(),
            "pass: hunter2hunter2".into(),
            "pass: `hunter2hunter2`".into(),
            r#"auth: { user: "me", pass: "correcthorse" }"#.into(),
            "Server=db;Uid=sa;Pwd=hunter2hunter2;".into(),
            "**Password:** hunter2hunter2".into(),
            "- **API key**: 9f8e7d6c5b4a39281706".into(),
            "password:\nhunter2hunter2".into(),
            "set `API_KEY`=`abcdefghijklmnop`".into(),
            "token=winter.summer.staple".into(),
            "token=winter.monkey.staple".into(),
            "api_key=MonkeyOrangeHorse".into(),
            "client_secret = \"{!rT%5${B3RP[Q-l(6rZE($\"".into(),
            "access_token=(k!V-i:x0]D6; next".into(),
            "password=*Sp!aMiwl=Fh.IGR".into(),
            "the API_KEY: k2D<bADM$MS1/No (rotate it)".into(),
            "password: `!hunter2hunter2`".into(),
            "password: $ummer2026!".into(),
            "password: %Abc123xyz9".into(),
            "password: <Abc123xyz9".into(),
            r#"token := "abcdefghijklmnop""#.into(),
            r#"'password' => 'hunter2hunter2'"#.into(),
            r#"password = "correct horse battery staple""#.into(),
            r#"login(user, password="hunter2hunter2")"#.into(),
            r#"{"secret": {"password": "hunter2hunter2"}}"#.into(),
            "AccountKey=abcdefghijklmnopqrstuvwxyz0123456789==;EndpointSuffix=x".into(),
            "https://me:hunter2@example.com/repo.git".into(),
            known(&["hf", "_abcdefghijklmnopqrstuvwxyzABCDEFGH"]),
            known(&["ASI", "AABCDEFGHIJKLMNOP"]),
            known(&["xapp", "-1-A0123456789-0123456789"]),
            known(&[
                "SG",
                ".abcdefghijklmnopqrstuv.abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG",
            ]),
            known(&["123456789", ":AAabcdefghijklmnopqrstuvwxyz012345678"]),
            known(&[
                "https://hooks.slack",
                ".com/services/T01AB/B02CD/abcdefghijklmnopqrstuvwx",
            ]),
            known(&[
                "https://discord",
                ".com/api/webhooks/123456789012345678/",
                &"aB3".repeat(22),
            ]),
        ];
        for s in &real {
            assert!(is_secret(s), "missed: {s}");
            assert!(!is_secret(&scrub_secrets(s)), "left behind: {s}");
        }
        for s in [
            "token = getToken(session)",
            r#"api_key = os.environ["API_KEY"]"#,
            "apiKey: process.env.API_KEY,",
            "const token = await getToken();",
            "this.token = sessionToken;",
            "client = Client(api_key=settings.api_key)",
            "token = response.data.accessToken;",
            "password = user_password",
            "token: headers.authToken.value,",
            "token = getToken(",
            "secret: hashlib.sha256(f(x)).hexdigest()",
            "token: list[0]",
            "\"token\": {\"type\": \"string\"}",
            "pub token: Option<String>,",
            "password: &'static str,",
            r#"let token = env!("GITHUB_TOKEN");"#,
            "API_KEY=$API_KEY",
            "token: ${{ secrets.NPM_TOKEN }}",
            "password: \"${DB_PASSWORD}\"",
            "set TOKEN=%GITHUB_TOKEN%",
            "secret=$(pass show hive)",
            "api_key: <your-api-key>",
            "API_KEY=YOUR_API_KEY",
            "API_KEY=your-api-key-here",
            r#"apiKey: "{{api_key}}""#,
            "password: ********",
            "password=xxxxxxxxxxxx",
            "token: [REDACTED]",
            "password: required",
            r#""password": "string""#,
            "token:\n  description: the login token",
            "postgres://user:password@localhost:5432/app",
            "postgres://USER:${PGPASS}@host/db",
            concat!(
                "https://hooks.slack",
                ".com/services/T00000000/B00000000/XXXXXXXXXXXXXXXXXXXXXXXX"
            ),
            "set `DB_PASS=` and `API_KEY=`, then start it",
            "run `export DB_PASS=` in the shell first",
            "token=$HOME/.hive/token",
            "token = $env:GITHUB_TOKEN",
            "First pass: implement the parser",
            "Pass: `semantic` becomes a default feature. Fail: it stays opt-in.",
            "Second pass: src/ace.rs:218 fixed",
            "cat /etc/passwd: permission denied",
            "PWD=/home/me/projects/hive2",
            "the compass: north-by-northwest-2",
            "bypass = everything2pass",
            "**Token:** refreshed every hour",
            "the private key: generated on the server",
            "asiapacificregionaloffice",
            "max_tokens: 100000000",
        ] {
            assert!(!is_secret(s), "false alarm: {s}");
            assert_eq!(scrub_secrets(s), s);
        }
    }

    #[test]
    fn test_scrubbing_removes_the_secret_and_keeps_the_rest() {
        let key = [
            "-----BEGIN RSA PRIVATE",
            " KEY-----\nMIIEow\nIBAAK\n-----END RSA PRIVATE KEY-----",
        ]
        .concat();
        for (from, to) in [
            (format!("a\n{key}\nb"), "a\n[REDACTED_SECRET]\nb"),
            (key[..45].to_string(), "[REDACTED_SECRET]"),
            (
                "run with token=abcdefghijklmnop, then stop".into(),
                "run with token=[REDACTED_SECRET], then stop",
            ),
            (
                r#"{"api_key": "abcdefghijklmnop", "n": 1}"#.into(),
                r#"{"api_key": "[REDACTED_SECRET]", "n": 1}"#,
            ),
            (
                format!("token: {}", "a1".repeat(500)),
                "token: [REDACTED_SECRET]",
            ),
        ] {
            assert_eq!(scrub_secrets(&from), to);
        }
        // a minified file repeats a name thousands of times on one line
        let line = r#""token":{"a":1},"#.repeat(20_000);
        let start = std::time::Instant::now();
        assert!(!is_secret(&line));
        // under a second, or minutes when each name reads the rest of the line
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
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
