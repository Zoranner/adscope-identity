use adscope_syncer::{ConfiguredDirectoryClient, LdapDirectoryConfig, SyncerProcessConfig};

#[test]
fn syncer_process_config_uses_explicit_values_and_defaults() {
    let config = SyncerProcessConfig::new(
        "https://sync.example.com",
        "domain-a",
        "syncer-a-key",
        "syncer-state.json",
        15,
        LdapDirectoryConfig {
            url: "ldap://dc-a.example.com:389".to_string(),
            server_fqdn: "dc-a.example.com".to_string(),
        },
    );

    assert_eq!(config.core_url, "https://sync.example.com");
    assert_eq!(config.domain_id, "domain-a");
    assert_eq!(config.syncer_key, "syncer-a-key");
    assert_eq!(config.state_path, "syncer-state.json");
    assert_eq!(config.interval_seconds, 15);
    assert_eq!(config.http_timeout_seconds, 60);
    assert_eq!(config.operation_timeout_seconds, 60);
    assert_eq!(config.ldap.url, "ldap://dc-a.example.com:389");
}

#[test]
fn syncer_process_config_debug_redacts_secrets() {
    let config = SyncerProcessConfig::new(
        "https://sync.example.com",
        "domain-a",
        "syncer-a-key",
        "syncer-state.json",
        30,
        LdapDirectoryConfig {
            url: "ldap://dc-a.example.com:389".to_string(),
            server_fqdn: "dc-a.example.com".to_string(),
        },
    );

    let debug = format!("{config:?}");

    assert!(!debug.contains("syncer-a-key"));
    assert!(debug.matches("[redacted]").count() >= 1);
}

#[test]
fn syncer_process_config_rejects_zero_timeouts_from_env() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for name in [
        "CORE_REQUEST_TIMEOUT_SECONDS",
        "DIRECTORY_OPERATION_TIMEOUT_SECONDS",
    ] {
        clear_syncer_env();
        unsafe {
            std::env::set_var("CORE_URL", "https://sync.example.com");
            std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
            std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
            std::env::set_var("DOMAIN_CONTROLLER_LDAP_URL", "ldap://dc-a.example.com:389");
            std::env::set_var(name, "0");
        }

        let error = SyncerProcessConfig::from_env().unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&format!("{name} must be greater than 0"))
        );
    }
    clear_syncer_env();
}

#[test]
fn syncer_process_config_rejects_retired_adss_environment_variables() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("ADSS_CENTER_URL", "https://sync.example.com");
    }

    let error = SyncerProcessConfig::from_env().unwrap_err();

    assert_eq!(
        error.to_string(),
        "ADSS_CENTER_URL is retired; use CORE_URL"
    );
    clear_syncer_env();
}

#[test]
fn syncer_process_config_uses_aligned_environment_variable_names() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("CORE_URL", "https://sync.example.com");
        std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
        std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
        std::env::set_var("SYNC_INTERVAL_SECONDS", "15");
        std::env::set_var("CORE_REQUEST_TIMEOUT_SECONDS", "20");
        std::env::set_var("DIRECTORY_OPERATION_TIMEOUT_SECONDS", "30");
        std::env::set_var("DOMAIN_CONTROLLER_LDAP_URL", "ldap://dc-a.example.com:389");
    }

    let config = SyncerProcessConfig::from_env().unwrap();

    assert_eq!(config.core_url, "https://sync.example.com");
    assert_eq!(config.domain_id, "domain-a");
    assert_eq!(config.syncer_key, "syncer-a-key");
    assert_eq!(config.interval_seconds, 15);
    assert_eq!(config.http_timeout_seconds, 20);
    assert_eq!(config.operation_timeout_seconds, 30);
    assert_eq!(config.ldap.url, "ldap://dc-a.example.com:389");
    clear_syncer_env();
}

#[test]
fn syncer_process_config_rejects_retired_adscope_environment_variables() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("ADSCOPE_CENTER_URL", "https://sync.example.com");
    }

    let error = SyncerProcessConfig::from_env().unwrap_err();

    assert_eq!(
        error.to_string(),
        "ADSCOPE_CENTER_URL is retired; use CORE_URL"
    );
    clear_syncer_env();
}

#[test]
fn syncer_process_config_rejects_removed_dry_run_variable() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("ADSCOPE_CONNECTOR_DRY_RUN", "1");
    }

    let error = SyncerProcessConfig::from_env().unwrap_err();

    assert_eq!(
        error.to_string(),
        "ADSCOPE_CONNECTOR_DRY_RUN is retired; no replacement is available"
    );
    clear_syncer_env();
}

#[test]
fn syncer_process_config_requires_https_core_url() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("CORE_URL", "http://sync.example.com");
        std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
        std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
        std::env::set_var("DOMAIN_CONTROLLER_LDAP_URL", "ldap://dc-a.example.com:389");
    }

    let error = SyncerProcessConfig::from_env().unwrap_err();

    assert!(error.to_string().contains("CORE_URL must use https://"));
    clear_syncer_env();
}

#[test]
fn syncer_process_config_rejects_zero_interval_from_env() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    unsafe {
        std::env::set_var("CORE_URL", "https://sync.example.com");
        std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
        std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
        std::env::set_var("SYNC_INTERVAL_SECONDS", "0");
    }

    let error = SyncerProcessConfig::from_env().unwrap_err();

    assert!(
        error
            .to_string()
            .contains("SYNC_INTERVAL_SECONDS must be greater than 0")
    );

    unsafe {
        std::env::remove_var("CORE_URL");
        std::env::remove_var("DIRECTORY_DOMAIN_ID");
        std::env::remove_var("SYNCER_ACCESS_KEY");
        std::env::remove_var("SYNC_INTERVAL_SECONDS");
        std::env::remove_var("CORE_REQUEST_TIMEOUT_SECONDS");
        std::env::remove_var("DIRECTORY_OPERATION_TIMEOUT_SECONDS");
    }
}

#[test]
fn syncer_process_config_requires_domain_controller_ldap_url() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("CORE_URL", "https://sync.example.com");
        std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
        std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
    }

    let error = SyncerProcessConfig::from_env().unwrap_err();

    assert!(
        error
            .to_string()
            .contains("DOMAIN_CONTROLLER_LDAP_URL is required")
    );

    clear_syncer_env();
}

#[test]
fn syncer_process_config_accepts_domain_controller_ldap_url() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("CORE_URL", "https://sync.example.com");
        std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
        std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
        std::env::set_var("DOMAIN_CONTROLLER_LDAP_URL", "ldap://dc-a.example.com:389");
    }

    let config = SyncerProcessConfig::from_env().unwrap();
    assert_eq!(config.ldap.url, "ldap://dc-a.example.com:389");

    clear_syncer_env();
}

#[test]
fn syncer_process_config_rejects_invalid_domain_controller_ldap_url() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    clear_syncer_env();
    unsafe {
        std::env::set_var("CORE_URL", "https://sync.example.com");
        std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
        std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
        std::env::set_var("DOMAIN_CONTROLLER_LDAP_URL", "http://dc-a.example.com");
    }

    let error = SyncerProcessConfig::from_env().unwrap_err();

    assert!(
        error
            .to_string()
            .contains("DOMAIN_CONTROLLER_LDAP_URL must be ldap://<FQDN>:389")
    );

    clear_syncer_env();
}

#[test]
fn syncer_process_config_rejects_ldap_downgrade_and_legacy_credentials() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for url in [
        "ldaps://dc-a.example.com:636",
        "ldap://192.168.2.6:389",
        "ldap://dc-a.example.com:1389",
        "ldap://dc-a.example.com:389/ou=Mirror",
        "ldap://dc-a.example.com:389?starttls=1",
        "ldap://user@dc-a.example.com:389",
        "ldap://dc-a.example.com:389#fragment",
    ] {
        clear_syncer_env();
        unsafe {
            std::env::set_var("CORE_URL", "https://sync.example.com");
            std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
            std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
            std::env::set_var("DOMAIN_CONTROLLER_LDAP_URL", url);
        }
        assert!(SyncerProcessConfig::from_env().is_err(), "accepted {url}");
    }

    for legacy_name in [
        "ADSCOPE_LDAP_BIND_DN",
        "ADSCOPE_LDAP_BIND_PASSWORD",
        "ADSCOPE_LDAP_ACCEPT_INVALID_CERTS",
    ] {
        clear_syncer_env();
        unsafe {
            std::env::set_var("CORE_URL", "https://sync.example.com");
            std::env::set_var("DIRECTORY_DOMAIN_ID", "domain-a");
            std::env::set_var("SYNCER_ACCESS_KEY", "syncer-a-key");
            std::env::set_var("DOMAIN_CONTROLLER_LDAP_URL", "ldap://dc-a.example.com:389");
            std::env::set_var(legacy_name, "legacy");
        }
        let error = SyncerProcessConfig::from_env().unwrap_err();
        assert!(error.to_string().contains(legacy_name));
    }

    clear_syncer_env();
}

#[test]
fn configured_directory_client_selects_ldap() {
    let config = SyncerProcessConfig::new(
        "https://sync.example.com",
        "domain-a",
        "syncer-a-key",
        "syncer-state.json",
        30,
        LdapDirectoryConfig {
            url: "ldap://dc-a.example.com:389".to_string(),
            server_fqdn: "dc-a.example.com".to_string(),
        },
    );

    let _client = ConfiguredDirectoryClient::from_process_config(&config).unwrap();
}

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn clear_syncer_env() {
    unsafe {
        std::env::remove_var("ADSS_CENTER_URL");
        std::env::remove_var("CORE_URL");
        std::env::remove_var("ADSCOPE_CENTER_URL");
        std::env::remove_var("ADSCOPE_DOMAIN_ID");
        std::env::remove_var("DIRECTORY_DOMAIN_ID");
        std::env::remove_var("ADSCOPE_CONNECTOR_KEY");
        std::env::remove_var("SYNCER_ACCESS_KEY");
        std::env::remove_var("ADSCOPE_CONNECTOR_INTERVAL_SECONDS");
        std::env::remove_var("SYNC_INTERVAL_SECONDS");
        std::env::remove_var("ADSCOPE_CONNECTOR_HTTP_TIMEOUT_SECONDS");
        std::env::remove_var("CORE_REQUEST_TIMEOUT_SECONDS");
        std::env::remove_var("ADSCOPE_CONNECTOR_OPERATION_TIMEOUT_SECONDS");
        std::env::remove_var("DIRECTORY_OPERATION_TIMEOUT_SECONDS");
        std::env::remove_var("ADSCOPE_CONNECTOR_DRY_RUN");
        std::env::remove_var("ADSCOPE_LDAP_URL");
        std::env::remove_var("DOMAIN_CONTROLLER_LDAP_URL");
        std::env::remove_var("ADSCOPE_LDAP_BIND_DN");
        std::env::remove_var("ADSCOPE_LDAP_BIND_PASSWORD");
        std::env::remove_var("ADSCOPE_LDAP_ACCEPT_INVALID_CERTS");
        std::env::remove_var("ADSCOPE_ADOPT_EXISTING_USERS_BY_USERNAME");
        std::env::remove_var("MATCH_LEGACY_USERS_BY_USERNAME");
    }
}
