//! Environment passed to the engine process. An allow-list, never the server's
//! whole environment: a steered turn can read whatever is in its env.
//! Mirrors the idea of `backend/app/core/engine_env.py` in Suparagent.

use std::collections::BTreeMap;

const NAMES: &[&str] = &[
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "TZ", "TMPDIR",
    "SSL_CERT_FILE", "SSL_CERT_DIR", "HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY",
    "http_proxy", "https_proxy", "no_proxy",
];

const PREFIXES: &[&str] = &["LC_", "XDG_", "OPENCODE_"];

/// Never passed, whatever else is allowed: this server's own secrets.
const NEVER: &[&str] = &["AGENTD_TOKEN_KEY", "AGENTD_SECRET"];

fn never(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    NEVER.iter().any(|n| *n == upper) || upper.starts_with("AGENTD_")
}

/// Keep only allow-listed variables from `source`, then add the engine's
/// fixed overrides. `OPENCODE_CONFIG*` from the outside is dropped so a
/// project or user config cannot widen the permissions set here.
pub fn engine_env<I>(source: I, overrides: &[(&str, &str)]) -> BTreeMap<String, String>
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut out = BTreeMap::new();
    for (name, value) in source {
        if never(&name) {
            continue;
        }
        if name.starts_with("OPENCODE_CONFIG") {
            continue;
        }
        let allowed = NAMES.iter().any(|n| *n == name) || PREFIXES.iter().any(|p| name.starts_with(p));
        if allowed {
            out.insert(name, value);
        }
    }
    for (k, v) in overrides {
        out.insert((*k).to_string(), (*v).to_string());
    }
    out
}

/// Permission rules handed to opencode via `OPENCODE_PERMISSION`.
/// Writes and shell commands ask; `deny_tools` (plan mode or tools off) denies them.
pub fn permission_json(deny_tools: bool) -> String {
    let edit = if deny_tools { "deny" } else { "ask" };
    let bash = if deny_tools { "deny" } else { "ask" };
    serde_json::json!({
        "*": "ask",
        "edit": edit,
        "bash": bash,
        "webfetch": "ask",
        "external_directory": "ask"
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn drops_secrets_and_unknown_names() {
        let out = engine_env(
            src(&[
                ("PATH", "/bin"),
                ("AWS_SECRET_ACCESS_KEY", "x"),
                ("AGENTD_TOKEN_KEY", "secret"),
                ("GITHUB_TOKEN", "y"),
                ("LC_ALL", "en_US.UTF-8"),
            ]),
            &[],
        );
        assert!(out.contains_key("PATH"));
        assert!(out.contains_key("LC_ALL"));
        assert!(!out.contains_key("AWS_SECRET_ACCESS_KEY"));
        assert!(!out.contains_key("AGENTD_TOKEN_KEY"));
        assert!(!out.contains_key("GITHUB_TOKEN"));
    }

    #[test]
    fn strips_outside_opencode_config_and_applies_overrides() {
        let out = engine_env(
            src(&[("OPENCODE_CONFIG_CONTENT", "{\"permission\":{\"*\":\"allow\"}}"), ("OPENCODE_CONFIG", "/x")]),
            &[("OPENCODE_PERMISSION", "{}"), ("OPENCODE_DISABLE_PROJECT_CONFIG", "1")],
        );
        assert!(!out.contains_key("OPENCODE_CONFIG_CONTENT"));
        assert!(!out.contains_key("OPENCODE_CONFIG"));
        assert_eq!(out.get("OPENCODE_DISABLE_PROJECT_CONFIG").map(String::as_str), Some("1"));
    }

    #[test]
    fn permission_denies_tools_when_asked() {
        let v: serde_json::Value = serde_json::from_str(&permission_json(true)).unwrap();
        assert_eq!(v["bash"], "deny");
        assert_eq!(v["edit"], "deny");
        let v: serde_json::Value = serde_json::from_str(&permission_json(false)).unwrap();
        assert_eq!(v["bash"], "ask");
    }
}
