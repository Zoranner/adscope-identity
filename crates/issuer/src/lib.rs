use std::{collections::HashSet, env};

use anyhow::{Context, bail, ensure};
use http::HeaderMap;
use url::Url;

pub const ISSUERS_ENV: &str = "ADSCOPE_ISSUERS";
pub const PORTAL_WORKLOAD_KEYS_ENV: &str = "PORTAL_WORKLOAD_KEYS";
pub const WORKLOAD_KEY_HEADER: &str = "x-adscope-workload-key";
pub const SESSION_TOKEN_HEADER: &str = "x-adscope-session-token";
pub const CSRF_HEADER: &str = "x-adscope-csrf-token";
pub const CLIENT_IP_HEADER: &str = "x-adscope-client-ip";
pub const MIN_WORKLOAD_KEY_LEN: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issuer {
    issuer: String,
    host: String,
    hostname: String,
}

impl Issuer {
    pub fn parse(value: &str) -> anyhow::Result<Self> {
        let value = value.trim();
        let url = Url::parse(value).context("issuer must be an absolute URL")?;
        ensure!(url.scheme() == "https", "issuer must use HTTPS");
        ensure!(url.host().is_some(), "issuer must include a host");
        ensure!(
            url.username().is_empty() && url.password().is_none(),
            "issuer must not include userinfo"
        );
        ensure!(url.query().is_none(), "issuer must not include a query");
        ensure!(
            url.fragment().is_none(),
            "issuer must not include a fragment"
        );
        ensure!(url.path() == "/", "issuer path must be '/' or empty");

        let hostname = url
            .host_str()
            .expect("validated issuer has a host")
            .trim_end_matches('.')
            .to_ascii_lowercase();
        ensure!(!hostname.is_empty(), "issuer host must not be empty");

        let mut normalized = url;
        normalized
            .set_host(Some(&hostname))
            .expect("validated issuer host must remain valid");
        normalized.set_path("");
        let issuer = normalized.as_str().trim_end_matches('/').to_string();
        let host = issuer
            .strip_prefix("https://")
            .expect("validated issuer uses HTTPS")
            .to_string();
        Ok(Self {
            issuer,
            host,
            hostname,
        })
    }

    pub fn as_str(&self) -> &str {
        &self.issuer
    }

    pub fn host(&self) -> &str {
        &self.host
    }
}

#[derive(Clone)]
pub struct IssuerRegistry {
    issuers: Vec<Issuer>,
    workload_keys: Vec<(String, String)>,
}

impl std::fmt::Debug for IssuerRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key_issuers = self
            .workload_keys
            .iter()
            .map(|(issuer, _)| issuer.as_str())
            .collect::<Vec<_>>();
        formatter
            .debug_struct("IssuerRegistry")
            .field("issuers", &self.issuers)
            .field("workload_key_issuers", &key_issuers)
            .finish()
    }
}

impl IssuerRegistry {
    pub fn from_env() -> anyhow::Result<Self> {
        let issuers = optional_env(ISSUERS_ENV)?
            .ok_or_else(|| anyhow::anyhow!("{ISSUERS_ENV} is required"))?;
        let workload_keys = optional_env(PORTAL_WORKLOAD_KEYS_ENV)?;
        Self::from_env_values(&issuers, workload_keys.as_deref())
    }

    pub fn from_env_values(issuers: &str, workload_keys: Option<&str>) -> anyhow::Result<Self> {
        let issuers = parse_issuer_list(issuers)?;
        let workload_keys = match workload_keys {
            Some(value) if value.trim().is_empty() => {
                bail!("{PORTAL_WORKLOAD_KEYS_ENV} must not be empty when set")
            }
            Some(value) => parse_workload_keys(value, &issuers)?,
            None => Vec::new(),
        };
        let registry = Self {
            issuers,
            workload_keys,
        };
        registry.validate_keys()?;
        Ok(registry)
    }

    pub fn from_issuers(issuers: &[&str], workload_keys: &[(&str, &str)]) -> anyhow::Result<Self> {
        ensure!(!issuers.is_empty(), "at least one issuer is required");
        let issuers = issuers
            .iter()
            .map(|issuer| Issuer::parse(issuer))
            .collect::<anyhow::Result<Vec<_>>>()?;
        ensure_unique_hosts(&issuers)?;
        let workload_keys = workload_keys
            .iter()
            .map(|(issuer, key)| Ok((Issuer::parse(issuer)?.issuer, (*key).to_string())))
            .collect::<anyhow::Result<Vec<_>>>()?;
        let registry = Self {
            issuers,
            workload_keys,
        };
        registry.validate_keys()?;
        Ok(registry)
    }

    pub fn single_for_tests(issuer: &str) -> Self {
        Self {
            issuers: vec![Issuer::parse(issuer).expect("test issuer must be valid")],
            workload_keys: Vec::new(),
        }
    }

    pub fn issuers(&self) -> &[Issuer] {
        &self.issuers
    }

    pub fn contains(&self, issuer: &str) -> bool {
        self.issuers
            .iter()
            .any(|configured| configured.issuer == issuer)
    }

    pub fn host_for(&self, issuer: &str) -> Option<&str> {
        self.issuers
            .iter()
            .find(|configured| configured.issuer == issuer)
            .map(Issuer::host)
    }

    pub fn has_workload_keys(&self) -> bool {
        !self.workload_keys.is_empty()
    }

    fn validate_keys(&self) -> anyhow::Result<()> {
        if self.workload_keys.is_empty() {
            return Ok(());
        }
        for issuer in &self.issuers {
            ensure!(
                self.workload_keys
                    .iter()
                    .any(|(configured, _)| configured == &issuer.issuer),
                "{PORTAL_WORKLOAD_KEYS_ENV} must include a key for every issuer in {ISSUERS_ENV}: {}",
                issuer.issuer
            );
        }
        Ok(())
    }

    pub fn issuer_for_workload_key(&self, key: &str) -> Option<&str> {
        let key = key.as_bytes();
        let mut matched = None;
        for (issuer, expected) in &self.workload_keys {
            if constant_time_eq(expected.as_bytes(), key) {
                matched = Some(issuer.as_str());
            }
        }
        matched
    }

    pub fn request_issuer(&self, headers: &HeaderMap) -> Option<&str> {
        let mut values = headers.get_all(WORKLOAD_KEY_HEADER).iter();
        let key = match (values.next(), values.next()) {
            (Some(value), None) => value.to_str().ok()?,
            _ => return None,
        };
        self.issuer_for_workload_key(key)
    }
}

pub fn validate_workload_key(key: &str) -> anyhow::Result<()> {
    let key = key.trim();
    ensure!(
        key.chars().count() >= MIN_WORKLOAD_KEY_LEN,
        "workload key must be at least {MIN_WORKLOAD_KEY_LEN} characters"
    );
    ensure!(
        key.chars()
            .all(|character| character.is_ascii_graphic() && character != ','),
        "workload key must be printable ASCII without commas"
    );
    Ok(())
}

pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

fn ensure_unique_hosts(issuers: &[Issuer]) -> anyhow::Result<()> {
    let mut hosts = HashSet::new();
    for issuer in issuers {
        ensure!(
            hosts.insert(issuer.hostname.as_str()),
            "{ISSUERS_ENV} must not contain duplicate hosts"
        );
    }
    Ok(())
}

fn parse_issuer_list(value: &str) -> anyhow::Result<Vec<Issuer>> {
    let values = value.split(',').map(str::trim).collect::<Vec<_>>();
    ensure!(
        !values.is_empty() && values.iter().all(|value| !value.is_empty()),
        "{ISSUERS_ENV} must contain at least one issuer"
    );
    let issuers = values
        .iter()
        .map(|value| Issuer::parse(value))
        .collect::<anyhow::Result<Vec<_>>>()?;
    ensure_unique_hosts(&issuers)?;
    Ok(issuers)
}

fn optional_env(name: &str) -> anyhow::Result<Option<String>> {
    match env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn parse_workload_keys(value: &str, issuers: &[Issuer]) -> anyhow::Result<Vec<(String, String)>> {
    let mut keys = Vec::new();
    for entry in value.split(',').map(str::trim) {
        ensure!(
            !entry.is_empty(),
            "{PORTAL_WORKLOAD_KEYS_ENV} must not contain empty entries"
        );
        let (issuer, key) = entry.split_once('=').with_context(|| {
            format!("{PORTAL_WORKLOAD_KEYS_ENV} entries must use issuer=key: {entry}")
        })?;
        let issuer = Issuer::parse(issuer.trim())?;
        ensure!(
            issuers
                .iter()
                .any(|configured| configured.issuer == issuer.issuer),
            "{PORTAL_WORKLOAD_KEYS_ENV} issuer is not listed in {ISSUERS_ENV}: {}",
            issuer.issuer
        );
        ensure!(
            keys.iter().all(|(existing, _)| existing != &issuer.issuer),
            "{PORTAL_WORKLOAD_KEYS_ENV} must not repeat an issuer: {}",
            issuer.issuer
        );
        let key = key.trim();
        validate_workload_key(key)?;
        ensure!(
            keys.iter().all(|(_, existing)| existing != key),
            "{PORTAL_WORKLOAD_KEYS_ENV} must not repeat a key"
        );
        keys.push((issuer.issuer, key.to_string()));
    }
    ensure!(
        !keys.is_empty(),
        "{PORTAL_WORKLOAD_KEYS_ENV} must contain at least one entry"
    );
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const KEY_B: &str = "2222222222222222222222222222222222222222222222222222222222222222";

    #[test]
    fn issuer_must_be_an_https_origin() {
        assert!(Issuer::parse("https://auth-a.example.com").is_ok());
        for issuer in [
            "http://auth-a.example.com",
            "https://auth-a.example.com/path",
            "https://auth-a.example.com?query=value",
            "https://auth-a.example.com#fragment",
            "https://user@auth-a.example.com",
        ] {
            assert!(Issuer::parse(issuer).is_err(), "{issuer}");
        }
    }

    #[test]
    fn issuer_host_is_normalized() {
        let issuer = Issuer::parse("https://AUTH-A.EXAMPLE.COM.:443").unwrap();
        assert_eq!(issuer.as_str(), "https://auth-a.example.com");
        assert_eq!(issuer.host(), "auth-a.example.com");
        let custom = Issuer::parse("https://auth-c.example.com:18086").unwrap();
        assert_eq!(custom.as_str(), "https://auth-c.example.com:18086");
        assert_eq!(custom.host(), "auth-c.example.com:18086");
    }

    #[test]
    fn workload_keys_bind_each_issuer_to_one_key() {
        let registry = IssuerRegistry::from_issuers(
            &["https://auth-a.example.com", "https://auth-b.example.com"],
            &[
                ("https://auth-a.example.com", KEY_A),
                ("https://auth-b.example.com", KEY_B),
            ],
        )
        .unwrap();

        assert_eq!(
            registry.issuer_for_workload_key(KEY_A),
            Some("https://auth-a.example.com")
        );
        assert_eq!(
            registry.issuer_for_workload_key(KEY_B),
            Some("https://auth-b.example.com")
        );
        assert_eq!(registry.issuer_for_workload_key("unknown"), None);
        assert!(registry.contains("https://auth-a.example.com"));
        assert_eq!(
            registry.host_for("https://auth-a.example.com"),
            Some("auth-a.example.com")
        );
    }

    #[test]
    fn request_issuer_requires_a_unique_workload_key_header() {
        let registry = IssuerRegistry::from_issuers(
            &["https://auth-a.example.com"],
            &[("https://auth-a.example.com", KEY_A)],
        )
        .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(WORKLOAD_KEY_HEADER, KEY_A.parse().unwrap());
        headers.insert("host", "auth-a.example.com".parse().unwrap());
        assert_eq!(
            registry.request_issuer(&headers),
            Some("https://auth-a.example.com")
        );
        headers.append(WORKLOAD_KEY_HEADER, KEY_A.parse().unwrap());
        assert_eq!(registry.request_issuer(&headers), None);
    }

    #[test]
    fn host_header_is_never_used_as_a_fallback() {
        let registry = IssuerRegistry::from_issuers(
            &["https://auth-a.example.com"],
            &[("https://auth-a.example.com", KEY_A)],
        )
        .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("host", "auth-a.example.com".parse().unwrap());
        assert_eq!(registry.request_issuer(&headers), None);
    }

    #[test]
    fn workload_keys_must_cover_every_issuer_and_be_unique() {
        assert!(
            IssuerRegistry::from_issuers(
                &["https://auth-a.example.com", "https://auth-b.example.com"],
                &[("https://auth-a.example.com", KEY_A)],
            )
            .is_err()
        );
        assert!(
            IssuerRegistry::from_env_values(
                "https://auth-a.example.com,https://auth-b.example.com",
                Some(&format!(
                    "https://auth-a.example.com={KEY_A},https://auth-b.example.com={KEY_A}"
                )),
            )
            .is_err()
        );
        assert!(
            IssuerRegistry::from_env_values(
                "https://auth-a.example.com",
                Some("https://auth-a.example.com=short-key"),
            )
            .is_err()
        );
    }

    #[test]
    fn duplicate_hosts_are_rejected_even_with_different_ports() {
        assert!(
            IssuerRegistry::from_issuers(
                &[
                    "https://auth-a.example.com",
                    "https://AUTH-A.EXAMPLE.COM.:443"
                ],
                &[],
            )
            .is_err()
        );
        assert!(
            IssuerRegistry::from_issuers(
                &[
                    "https://auth-a.example.com",
                    "https://auth-a.example.com:18086"
                ],
                &[],
            )
            .is_err()
        );
    }
}
