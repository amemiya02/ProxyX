//! Request rules: block, map remote, map local (mock), header rewrite, delay.

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Action {
    /// Refuse the request without contacting the server.
    Block,
    /// Send the request to another origin, optionally under a path prefix.
    #[serde(rename_all = "camelCase")]
    MapRemote { target: String },
    /// Answer from the proxy with a canned response.
    #[serde(rename_all = "camelCase")]
    MapLocal {
        status: u16,
        #[serde(default)]
        headers: Vec<Header>,
        #[serde(default)]
        body: String,
    },
    /// Add, replace or remove headers in either direction.
    #[serde(rename_all = "camelCase")]
    Rewrite {
        #[serde(default)]
        req_set: Vec<Header>,
        #[serde(default)]
        req_remove: Vec<String>,
        #[serde(default)]
        res_set: Vec<Header>,
        #[serde(default)]
        res_remove: Vec<String>,
    },
    /// Hold the request for a while before forwarding it.
    #[serde(rename_all = "camelCase")]
    Delay { ms: u64 },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    /// Plain text matches as a substring of the URL; `*` is a wildcard and
    /// anchors the pattern to the whole URL; `/…/` is a regular expression.
    pub pattern: String,
    /// Empty matches every method.
    #[serde(default)]
    pub method: String,
    pub action: Action,
}

pub struct RuleSet {
    rules: Vec<(Rule, Regex)>,
}

/// What to do with one request once every matching rule is considered.
#[derive(Default)]
pub struct Plan<'a> {
    pub delay_ms: u64,
    pub terminal: Option<&'a Rule>,
    pub rewrites: Vec<&'a Rule>,
}

impl Plan<'_> {
    pub fn is_empty(&self) -> bool {
        self.delay_ms == 0 && self.terminal.is_none() && self.rewrites.is_empty()
    }

    pub fn names(&self) -> Option<String> {
        let mut names: Vec<&str> = Vec::new();
        if let Some(r) = self.terminal {
            names.push(&r.name);
        }
        names.extend(self.rewrites.iter().map(|r| r.name.as_str()));
        if names.is_empty() { None } else { Some(names.join(", ")) }
    }
}

pub fn compile_pattern(pattern: &str) -> Result<Regex, String> {
    let p = pattern.trim();
    let source = if p.len() >= 2 && p.starts_with('/') && p.ends_with('/') {
        p[1..p.len() - 1].to_owned()
    } else if p.contains('*') {
        let body = p.split('*').map(regex::escape).collect::<Vec<_>>().join(".*");
        if p.contains("://") {
            format!("^{body}$")
        } else {
            format!("^[a-z]+://{body}$")
        }
    } else {
        regex::escape(p)
    };
    RegexBuilder::new(&source)
        .case_insensitive(true)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| e.to_string())
}

impl RuleSet {
    pub fn empty() -> Self {
        Self { rules: Vec::new() }
    }

    /// Rules whose pattern does not compile are skipped.
    pub fn new(rules: Vec<Rule>) -> Self {
        let rules = rules
            .into_iter()
            .filter(|r| r.enabled && !r.pattern.trim().is_empty())
            .filter_map(|r| compile_pattern(&r.pattern).ok().map(|re| (r, re)))
            .collect();
        Self { rules }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    pub fn plan(&self, method: &str, url: &str) -> Plan<'_> {
        let mut plan = Plan::default();
        for (rule, re) in &self.rules {
            if !rule.method.is_empty() && !rule.method.eq_ignore_ascii_case(method) {
                continue;
            }
            if !re.is_match(url) {
                continue;
            }
            match &rule.action {
                Action::Delay { ms } => plan.delay_ms = plan.delay_ms.max(*ms),
                Action::Rewrite { .. } => plan.rewrites.push(rule),
                _ => {
                    if plan.terminal.is_none() {
                        plan.terminal = Some(rule);
                    }
                }
            }
        }
        plan
    }
}

/// Apply a Map Remote target to a URL: the origin is replaced, the target's
/// path (if any) becomes a prefix, and the query string is kept.
pub fn map_remote(url: &http::Uri, target: &str) -> Result<http::Uri, String> {
    let target = if target.contains("://") {
        target.to_owned()
    } else {
        format!("{}://{}", url.scheme_str().unwrap_or("http"), target)
    };
    let t: http::Uri = target.parse().map_err(|e| format!("invalid target: {e}"))?;
    let authority = t.authority().ok_or("target has no host")?.clone();
    let prefix = t.path().trim_end_matches('/');
    let path = url.path();
    let mut pq = if prefix.is_empty() {
        path.to_owned()
    } else {
        format!("{prefix}{path}")
    };
    if let Some(q) = url.query() {
        pq.push('?');
        pq.push_str(q);
    }
    http::Uri::builder()
        .scheme(t.scheme_str().unwrap_or("http"))
        .authority(authority)
        .path_and_query(pq)
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(pattern: &str, url: &str) -> bool {
        compile_pattern(pattern).unwrap().is_match(url)
    }

    #[test]
    fn patterns() {
        assert!(m("example.com", "https://api.example.com/v1"));
        assert!(m("*.example.com/*", "https://api.example.com/v1"));
        assert!(!m("*.example.com/v2*", "https://api.example.com/v1"));
        assert!(m("https://*/v1", "https://api.example.com/v1"));
        assert!(!m("http://*/v1", "https://api.example.com/v1"));
        assert!(m(r"/\/v\d+$/", "https://api.example.com/v1"));
        assert!(!m("a.b", "https://axb/"));
    }

    #[test]
    fn remote() {
        let u: http::Uri = "https://a.com/x/y?q=1".parse().unwrap();
        assert_eq!(map_remote(&u, "http://localhost:3000").unwrap().to_string(), "http://localhost:3000/x/y?q=1");
        assert_eq!(map_remote(&u, "b.com/api/").unwrap().to_string(), "https://b.com/api/x/y?q=1");
    }
}
