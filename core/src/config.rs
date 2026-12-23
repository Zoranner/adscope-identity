use std::{env, fs, path::Path};

use adscope_issuer::IssuerRegistry;
use anyhow::{Context, bail};
use sha2::{Digest, Sha256};

const DATABASE_URL_ENV: &str = "DATABASE_URL";
const BOOTSTRAP_ADMINS_ENV: &str = "BOOTSTRAP_IDENTITY_ADMIN_PERSON_IDS";
const ADMIN_REAUTH_WINDOW_ENV: &str = "ADMIN_REAUTH_WINDOW_SECONDS";
const SESSION_IDLE_TTL_ENV: &str = "SESSION_IDLE_TTL_SECONDS";
const SESSION_ABSOLUTE_TTL_ENV: &str = "SESSION_ABSOLUTE_TTL_SECONDS";
const LOGIN_MAX_FAILURES_ENV: &str = "LOGIN_MAX_FAILURES";
const LOGIN_FAILURE_WINDOW_ENV: &str = "LOGIN_FAILURE_WINDOW_SECONDS";
const LOGIN_LOCK_ENV: &str = "LOGIN_LOCK_SECONDS";
const LOGIN_LOCK_MAX_ENV: &str = "LOGIN_LOCK_MAX_SECONDS";
const ROOT_KEY_FILE_ENV: &str = "OIDC_ROOT_KEY_FILE";
const PREVIOUS_ROOT_KEY_FILE_ENV: &str = "OIDC_PREVIOUS_ROOT_KEY_FILE";
const AUTH_CODE_TTL_ENV: &str = "OIDC_AUTH_CODE_TTL_SECONDS";
const TOKEN_TTL_ENV: &str = "OIDC_TOKEN_TTL_SECONDS";
const REFRESH_IDLE_TTL_ENV: &str = "OIDC_REFRESH_IDLE_TTL_SECONDS";
const REFRESH_ABSOLUTE_TTL_ENV: &str = "OIDC_REFRESH_ABSOLUTE_TTL_SECONDS";
const AUTH_REQUEST_TTL_ENV: &str = "OIDC_AUTH_REQUEST_TTL_SECONDS";
const RATE_LIMIT_IP_ENV: &str = "OIDC_RATE_LIMIT_PER_IP_PER_MINUTE";
const RATE_LIMIT_CLIENT_ENV: &str = "OIDC_RATE_LIMIT_PER_CLIENT_PER_MINUTE";

const DEFAULT_BIND_ADDR: &str = "127.0.0.1:8080";
const DEFAULT_ADMIN_REAUTH_WINDOW_SECONDS: u64 = 900;
const DEFAULT_IDLE_TTL_SECONDS: u64 = 3_600;
const DEFAULT_ABSOLUTE_TTL_SECONDS: u64 = 43_200;
const DEFAULT_LOGIN_MAX_FAILURES: u64 = 5;
const DEFAULT_LOGIN_FAILURE_WINDOW_SECONDS: u64 = 900;
const DEFAULT_LOGIN_LOCK_SECONDS: u64 = 900;
const DEFAULT_LOGIN_LOCK_MAX_SECONDS: u64 = 3_600;
const DEFAULT_AUTH_CODE_TTL_SECONDS: u64 = 120;
const DEFAULT_TOKEN_TTL_SECONDS: u64 = 300;
const DEFAULT_REFRESH_IDLE_TTL_SECONDS: u64 = 30 * 24 * 60 * 60;
const DEFAULT_REFRESH_ABSOLUTE_TTL_SECONDS: u64 = 90 * 24 * 60 * 60;
const DEFAULT_AUTH_REQUEST_TTL_SECONDS: u64 = 300;
const DEFAULT_PUBLIC_METADATA_CACHE_SECONDS: u64 = 300;
const DEFAULT_RATE_LIMIT_IP_PER_MINUTE: u64 = 120;
const DEFAULT_RATE_LIMIT_CLIENT_PER_MINUTE: u64 = 600;

#[derive(Clone)]
pub struct CoreConfig {
    pub bind_addr: String,
    pub database_url: String,
    pub issuers: IssuerRegistry,
    pub bootstrap_identity_admin_person_ids: Vec<String>,
    pub admin_reauth_window_seconds: u64,
    pub idle_ttl_seconds: u64,
    pub absolute_ttl_seconds: u64,
    pub login_max_failures: u64,
    pub login_failure_window_seconds: u64,
    pub login_lock_seconds: u64,
    pub login_lock_max_seconds: u64,
    pub root_key: [u8; 32],
    pub root_key_id: String,
    pub previous_root_key: Option<[u8; 32]>,
    pub previous_root_key_id: Option<String>,
    pub authorization_code_ttl_seconds: u64,
    pub token_ttl_seconds: u64,
    pub refresh_idle_ttl_seconds: u64,
    pub refresh_absolute_ttl_seconds: u64,
    pub auth_request_ttl_seconds: u64,
    pub public_metadata_cache_seconds: u64,
    pub rate_limit_per_ip_per_minute: u64,
    pub rate_limit_per_client_per_minute: u64,
}

impl std::fmt::Debug for CoreConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CoreConfig")
            .field("bind_addr", &self.bind_addr)
            .field("database_url", &"<redacted>")
            .field("issuers", &self.issuers)
            .field("root_key", &"<redacted>")
            .field("root_key_id", &self.root_key_id)
            .field(
                "previous_root_key",
                &self.previous_root_key.as_ref().map(|_| "<redacted>"),
            )
            .field("previous_root_key_id", &self.previous_root_key_id)
            .field(
                "bootstrap_identity_admin_person_ids",
                &self.bootstrap_identity_admin_person_ids,
            )
            .field(
                "admin_reauth_window_seconds",
                &self.admin_reauth_window_seconds,
            )
            .field("idle_ttl_seconds", &self.idle_ttl_seconds)
            .field("absolute_ttl_seconds", &self.absolute_ttl_seconds)
            .field("login_max_failures", &self.login_max_failures)
            .field(
                "login_failure_window_seconds",
                &self.login_failure_window_seconds,
            )
            .field("login_lock_seconds", &self.login_lock_seconds)
            .field("login_lock_max_seconds", &self.login_lock_max_seconds)
            .field(
                "authorization_code_ttl_seconds",
                &self.authorization_code_ttl_seconds,
            )
            .field("token_ttl_seconds", &self.token_ttl_seconds)
            .field("refresh_idle_ttl_seconds", &self.refresh_idle_ttl_seconds)
            .field(
                "refresh_absolute_ttl_seconds",
                &self.refresh_absolute_ttl_seconds,
            )
            .field("auth_request_ttl_seconds", &self.auth_request_ttl_seconds)
            .field(
                "public_metadata_cache_seconds",
                &self.public_metadata_cache_seconds,
            )
            .field(
                "rate_limit_per_ip_per_minute",
                &self.rate_limit_per_ip_per_minute,
            )
            .field(
                "rate_limit_per_client_per_minute",
                &self.rate_limit_per_client_per_minute,
            )
            .finish()
    }
}

impl CoreConfig {
    pub fn from_env() -> anyhow::Result<Self> {
        reject_retired_environment_variables()?;
        let issuers = IssuerRegistry::from_env()?;
        if !issuers.has_workload_keys() {
            bail!("issuer access requires PORTAL_WORKLOAD_KEYS");
        }
        let database_url = parse_database_url(env::var(DATABASE_URL_ENV).ok().as_deref())?;
        let admin_reauth_window_seconds =
            env_u64(ADMIN_REAUTH_WINDOW_ENV, DEFAULT_ADMIN_REAUTH_WINDOW_SECONDS)?;
        let idle_ttl_seconds = env_u64(SESSION_IDLE_TTL_ENV, DEFAULT_IDLE_TTL_SECONDS)?;
        let absolute_ttl_seconds = env_u64(SESSION_ABSOLUTE_TTL_ENV, DEFAULT_ABSOLUTE_TTL_SECONDS)?;
        let login_max_failures = env_u64(LOGIN_MAX_FAILURES_ENV, DEFAULT_LOGIN_MAX_FAILURES)?;
        let login_failure_window_seconds = env_u64(
            LOGIN_FAILURE_WINDOW_ENV,
            DEFAULT_LOGIN_FAILURE_WINDOW_SECONDS,
        )?;
        let login_lock_seconds = env_u64(LOGIN_LOCK_ENV, DEFAULT_LOGIN_LOCK_SECONDS)?;
        let login_lock_max_seconds = env_u64(LOGIN_LOCK_MAX_ENV, DEFAULT_LOGIN_LOCK_MAX_SECONDS)?;
        let root_key_path =
            env::var(ROOT_KEY_FILE_ENV).context("OIDC_ROOT_KEY_FILE is required")?;
        let root_key = read_root_key(Path::new(&root_key_path))?;
        let root_key_id = derive_root_key_id(&root_key);
        let previous_root_key = env::var(PREVIOUS_ROOT_KEY_FILE_ENV)
            .ok()
            .map(|value| read_root_key(Path::new(&value)))
            .transpose()?;
        let previous_root_key_id = previous_root_key.as_ref().map(derive_root_key_id);
        if previous_root_key == Some(root_key) {
            bail!("{PREVIOUS_ROOT_KEY_FILE_ENV} must differ from {ROOT_KEY_FILE_ENV}");
        }
        let authorization_code_ttl_seconds =
            env_u64(AUTH_CODE_TTL_ENV, DEFAULT_AUTH_CODE_TTL_SECONDS)?;
        let token_ttl_seconds = env_u64(TOKEN_TTL_ENV, DEFAULT_TOKEN_TTL_SECONDS)?;
        let refresh_idle_ttl_seconds =
            env_u64(REFRESH_IDLE_TTL_ENV, DEFAULT_REFRESH_IDLE_TTL_SECONDS)?;
        let refresh_absolute_ttl_seconds = env_u64(
            REFRESH_ABSOLUTE_TTL_ENV,
            DEFAULT_REFRESH_ABSOLUTE_TTL_SECONDS,
        )?;
        let auth_request_ttl_seconds =
            env_u64(AUTH_REQUEST_TTL_ENV, DEFAULT_AUTH_REQUEST_TTL_SECONDS)?;
        let rate_limit_per_ip_per_minute =
            env_u64(RATE_LIMIT_IP_ENV, DEFAULT_RATE_LIMIT_IP_PER_MINUTE)?;
        let rate_limit_per_client_per_minute =
            env_u64(RATE_LIMIT_CLIENT_ENV, DEFAULT_RATE_LIMIT_CLIENT_PER_MINUTE)?;
        if admin_reauth_window_seconds == 0
            || idle_ttl_seconds == 0
            || absolute_ttl_seconds == 0
            || idle_ttl_seconds > absolute_ttl_seconds
            || login_max_failures == 0
            || login_failure_window_seconds == 0
            || login_lock_seconds == 0
            || login_lock_max_seconds < login_lock_seconds
            || authorization_code_ttl_seconds == 0
            || token_ttl_seconds == 0
            || auth_request_ttl_seconds == 0
            || refresh_idle_ttl_seconds == 0
            || refresh_absolute_ttl_seconds < refresh_idle_ttl_seconds
            || rate_limit_per_ip_per_minute == 0
            || rate_limit_per_client_per_minute == 0
        {
            bail!("invalid session or OIDC duration configuration");
        }
        let bootstrap_identity_admin_person_ids = env::var(BOOTSTRAP_ADMINS_ENV)
            .ok()
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Ok(Self {
            bind_addr: env::var("BIND_ADDR").unwrap_or_else(|_| DEFAULT_BIND_ADDR.to_string()),
            database_url,
            issuers,
            bootstrap_identity_admin_person_ids,
            admin_reauth_window_seconds,
            idle_ttl_seconds,
            absolute_ttl_seconds,
            login_max_failures,
            login_failure_window_seconds,
            login_lock_seconds,
            login_lock_max_seconds,
            root_key,
            root_key_id,
            previous_root_key,
            previous_root_key_id,
            authorization_code_ttl_seconds,
            token_ttl_seconds,
            refresh_idle_ttl_seconds,
            refresh_absolute_ttl_seconds,
            auth_request_ttl_seconds,
            public_metadata_cache_seconds: DEFAULT_PUBLIC_METADATA_CACHE_SECONDS,
            rate_limit_per_ip_per_minute,
            rate_limit_per_client_per_minute,
        })
    }

    pub(crate) fn min_key_retire_wait_seconds(&self) -> u64 {
        self.token_ttl_seconds
            .saturating_add(self.public_metadata_cache_seconds)
            .saturating_add(30)
    }

    #[doc(hidden)]
    pub fn for_tests(database_url: String, issuers: IssuerRegistry, root_key: [u8; 32]) -> Self {
        Self {
            bind_addr: "127.0.0.1:0".to_string(),
            database_url,
            issuers,
            bootstrap_identity_admin_person_ids: Vec::new(),
            admin_reauth_window_seconds: DEFAULT_ADMIN_REAUTH_WINDOW_SECONDS,
            idle_ttl_seconds: DEFAULT_IDLE_TTL_SECONDS,
            absolute_ttl_seconds: DEFAULT_ABSOLUTE_TTL_SECONDS,
            login_max_failures: DEFAULT_LOGIN_MAX_FAILURES,
            login_failure_window_seconds: DEFAULT_LOGIN_FAILURE_WINDOW_SECONDS,
            login_lock_seconds: DEFAULT_LOGIN_LOCK_SECONDS,
            login_lock_max_seconds: DEFAULT_LOGIN_LOCK_MAX_SECONDS,
            root_key,
            root_key_id: derive_root_key_id(&root_key),
            previous_root_key: None,
            previous_root_key_id: None,
            authorization_code_ttl_seconds: DEFAULT_AUTH_CODE_TTL_SECONDS,
            token_ttl_seconds: DEFAULT_TOKEN_TTL_SECONDS,
            refresh_idle_ttl_seconds: DEFAULT_REFRESH_IDLE_TTL_SECONDS,
            refresh_absolute_ttl_seconds: DEFAULT_REFRESH_ABSOLUTE_TTL_SECONDS,
            auth_request_ttl_seconds: DEFAULT_AUTH_REQUEST_TTL_SECONDS,
            public_metadata_cache_seconds: DEFAULT_PUBLIC_METADATA_CACHE_SECONDS,
            rate_limit_per_ip_per_minute: DEFAULT_RATE_LIMIT_IP_PER_MINUTE,
            rate_limit_per_client_per_minute: DEFAULT_RATE_LIMIT_CLIENT_PER_MINUTE,
        }
    }
}

fn parse_database_url(value: Option<&str>) -> anyhow::Result<String> {
    let value = value.map(str::trim).unwrap_or_default();
    if value.is_empty() {
        bail!(
            "{DATABASE_URL_ENV} is required; set it to a PostgreSQL connection URL such as \
             postgres://adscope:<password>@postgres:5432/adscope"
        );
    }
    if !(value.starts_with("postgres://") || value.starts_with("postgresql://")) {
        bail!("{DATABASE_URL_ENV} must use the postgres:// or postgresql:// scheme");
    }
    Ok(value.to_string())
}

fn env_u64(name: &str, default: u64) -> anyhow::Result<u64> {
    match env::var(name) {
        Ok(value) => value
            .parse::<u64>()
            .with_context(|| format!("{name} must be a positive integer")),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn derive_root_key_id(key: &[u8; 32]) -> String {
    hex::encode(&Sha256::digest(key)[..8])
}

pub(crate) fn read_root_key(path: &Path) -> anyhow::Result<[u8; 32]> {
    let bytes = fs::read(path)
        .with_context(|| format!("failed to read OIDC root key at {}", path.display()))?;
    let key = if bytes.len() == 32 {
        bytes
    } else {
        let text = String::from_utf8(bytes).context("OIDC root key file is not valid UTF-8")?;
        let text = text.trim();
        let text = text.strip_prefix("0x").unwrap_or(text);
        anyhow::ensure!(
            text.len() == 64,
            "OIDC root key file must contain 32 raw bytes or 64 hex characters"
        );
        hex::decode(text).context("OIDC root key file does not contain hex")?
    };
    let key: [u8; 32] = key
        .try_into()
        .map_err(|_| anyhow::anyhow!("OIDC root key must be exactly 32 bytes"))?;
    if key.iter().all(|byte| *byte == 0) {
        bail!("OIDC root key must not be all zeros");
    }
    Ok(key)
}

pub(crate) fn reject_retired_environment_variables() -> anyhow::Result<()> {
    for retired in [
        "SESSION_URL",
        "OIDC_URL",
        "INTERNAL_SERVICE_KEY",
        "CORE_URL",
        "CORE_WORKLOAD_KEY",
        "SESSION_WORKLOAD_KEY",
        "OIDC_WORKLOAD_KEY",
        "MANAGEMENT_TOKEN",
        "SESSION_KEY",
        "SESSION_TTL_SECONDS",
        "OIDC_ISSUERS",
        "OIDC_ISSUER",
        "PORTAL_ACCESS_KEY",
        "PORTAL_ACCESS_KEYS",
        "OIDC_LOOPBACK_HTTP",
        "OIDC_PRIVATE_KEY_FILE",
        "ADSS_BIND_ADDR",
        "ADSCOPE_BIND_ADDR",
        "ADSS_PASSWORD_ENCRYPTION_KEY",
        "ADSCOPE_PASSWORD_ENCRYPTION_KEY",
        "ADSS_PASSWORD_HASH_PROVIDER",
        "ADSCOPE_PASSWORD_HASH_PROVIDER",
        "ADSS_USER_SESSION_KEY",
        "ADSCOPE_USER_SESSION_KEY",
        "ADSS_USER_SESSION_TTL_SECONDS",
        "ADSCOPE_USER_SESSION_TTL_SECONDS",
        "ADSS_MANAGEMENT_TOKEN",
        "ADSCOPE_MANAGEMENT_TOKEN",
        "ADSS_OIDC_ISSUER",
        "ADSCOPE_OIDC_ISSUER",
        "ADSS_OIDC_PRIVATE_KEY_FILE",
        "ADSCOPE_OIDC_PRIVATE_KEY_FILE",
        "ADSS_OIDC_ALLOW_INSECURE_WEB_LOOPBACK_REDIRECTS",
        "ADSCOPE_OIDC_ALLOW_INSECURE_WEB_LOOPBACK_REDIRECTS",
        "OIDC_ALLOW_INSECURE_WEB_LOOPBACK_REDIRECTS",
    ] {
        if env::var_os(retired).is_some() {
            bail!("{retired} is retired and must be removed");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_database_url, read_root_key};

    #[test]
    fn database_url_must_be_a_postgres_url() {
        assert_eq!(
            parse_database_url(Some(" postgres://adscope:secret@postgres:5432/adscope ")).unwrap(),
            "postgres://adscope:secret@postgres:5432/adscope"
        );
        assert_eq!(
            parse_database_url(Some("postgresql://adscope:secret@postgres:5432/adscope")).unwrap(),
            "postgresql://adscope:secret@postgres:5432/adscope"
        );
        assert!(parse_database_url(Some("sqlite://./data/adscope.db?mode=rwc")).is_err());
        assert!(parse_database_url(Some("   ")).is_err());
        assert!(parse_database_url(None).is_err());
    }

    #[test]
    fn root_key_accepts_raw_or_hex_and_rejects_short_or_zero_keys() {
        let directory =
            std::env::temp_dir().join(format!("adscope-oidc-root-key-test-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let raw = directory.join("raw.key");
        let hex = directory.join("hex.key");
        let zero = directory.join("zero.key");
        std::fs::write(&raw, [9_u8; 32]).unwrap();
        std::fs::write(&hex, format!("{}\n", "11".repeat(32))).unwrap();
        std::fs::write(&zero, [0_u8; 32]).unwrap();
        assert_eq!(read_root_key(&raw).unwrap(), [9_u8; 32]);
        assert_eq!(read_root_key(&hex).unwrap(), [0x11_u8; 32]);
        assert!(read_root_key(&zero).is_err());
        std::fs::remove_dir_all(directory).ok();
    }
}
