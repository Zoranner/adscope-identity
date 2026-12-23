use std::{env, net::SocketAddr, path::PathBuf};

use adscope_issuer::{Issuer, validate_workload_key};
use anyhow::{Context, bail};
use reqwest::Url;

pub(crate) const DEFAULT_LISTEN_ADDR: &str = "0.0.0.0:18086";
pub(crate) const CENTER_URL_ENV: &str = "CENTER_URL";
pub(crate) const WORKLOAD_KEY_ENV: &str = "WORKLOAD_KEY";
const RETIRED_ENV_VARS: &[&str] = &[
    "PORTAL_ACCESS_KEY",
    "CORE_URL",
    "SESSION_URL",
    "OIDC_URL",
    "CORE_WORKLOAD_KEY",
    "SESSION_WORKLOAD_KEY",
    "OIDC_WORKLOAD_KEY",
    "INTERNAL_SERVICE_KEY",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicIssuer {
    origin: String,
    host: String,
}

impl PublicIssuer {
    pub(crate) fn parse(value: &str) -> anyhow::Result<Self> {
        let issuer = Issuer::parse(value).context("PUBLIC_ISSUER must be a valid HTTPS origin")?;
        Ok(Self {
            origin: issuer.as_str().to_string(),
            host: issuer.host().to_string(),
        })
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn host(&self) -> &str {
        &self.host
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenerTls {
    Http,
    Https { cert_file: String, key_file: String },
}

pub(crate) fn listener_tls(
    cert_file: Option<String>,
    key_file: Option<String>,
) -> anyhow::Result<ListenerTls> {
    match (cert_file, key_file) {
        (None, None) => Ok(ListenerTls::Http),
        (Some(cert_file), Some(key_file)) => Ok(ListenerTls::Https {
            cert_file,
            key_file,
        }),
        _ => bail!("TLS_CERT_FILE and TLS_KEY_FILE must be set together"),
    }
}

#[derive(Clone)]
pub struct Config {
    pub listen_addr: SocketAddr,
    pub center_url: Url,
    pub public_issuer: PublicIssuer,
    pub workload_key: String,
    pub login_enabled: bool,
    pub admin_enabled: bool,
    pub tls: ListenerTls,
    pub web_root: PathBuf,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Config")
            .field("listen_addr", &self.listen_addr)
            .field("center_url", &self.center_url)
            .field("public_issuer", &self.public_issuer)
            .field("workload_key", &"<redacted>")
            .field("login_enabled", &self.login_enabled)
            .field("admin_enabled", &self.admin_enabled)
            .field("tls", &self.tls)
            .field("web_root", &self.web_root)
            .finish()
    }
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        for name in RETIRED_ENV_VARS {
            if env::var_os(name).is_some() {
                bail!("{name} is retired; Portal uses CENTER_URL and a single WORKLOAD_KEY");
            }
        }
        let listen_addr = env::var("LISTEN_ADDR")
            .unwrap_or_else(|_| DEFAULT_LISTEN_ADDR.to_string())
            .parse()
            .context("LISTEN_ADDR must be a socket address")?;
        let center_url = parse_origin_env(CENTER_URL_ENV)?;
        let public_issuer = env::var("PUBLIC_ISSUER")
            .context("PUBLIC_ISSUER is required")
            .and_then(|value| PublicIssuer::parse(&value))?;
        let workload_key = parse_workload_key_env(WORKLOAD_KEY_ENV)?;
        let tls = listener_tls(
            optional_env("TLS_CERT_FILE")?,
            optional_env("TLS_KEY_FILE")?,
        )?;
        let web_root = default_web_root();
        if !web_root.join("index.html").is_file() {
            bail!("WEB_ROOT must contain index.html: {}", web_root.display());
        }

        Ok(Self {
            listen_addr,
            center_url,
            public_issuer,
            workload_key,
            login_enabled: parse_bool_env("LOGIN_ENABLED", true)?,
            admin_enabled: parse_bool_env("ADMIN_ENABLED", true)?,
            tls,
            web_root,
        })
    }
}

fn parse_bool_env(name: &str, default: bool) -> anyhow::Result<bool> {
    match env::var(name) {
        Ok(value) => {
            parse_bool_value(&value).ok_or_else(|| anyhow::anyhow!("{name} must be true or false"))
        }
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(error.into()),
    }
}

fn optional_env(name: &str) -> anyhow::Result<Option<String>> {
    match env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(env::VarError::NotPresent) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn parse_origin_env(name: &str) -> anyhow::Result<Url> {
    let value = env::var(name).with_context(|| format!("{name} is required"))?;
    let url =
        Url::parse(value.trim()).with_context(|| format!("{name} must be an absolute URL"))?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        bail!("{name} must be an HTTPS origin without path, query, fragment or userinfo");
    }
    Ok(url)
}

fn parse_workload_key_env(name: &str) -> anyhow::Result<String> {
    let value = env::var(name).with_context(|| format!("{name} is required"))?;
    validate_workload_key(&value)?;
    Ok(value.trim().to_string())
}

fn parse_bool_value(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn default_web_root() -> PathBuf {
    if let Ok(path) = env::var("WEB_ROOT") {
        return PathBuf::from(path);
    }

    for candidate in [
        PathBuf::from("portal/static"),
        PathBuf::from("portal/web/.output/public"),
    ] {
        if candidate.join("index.html").is_file() {
            return candidate;
        }
    }

    PathBuf::from("portal/static")
}
