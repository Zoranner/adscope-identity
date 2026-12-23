use super::http_utils::single_header;
use super::*;

impl AppState {
    pub(super) async fn enforce_ip_rate_limit(
        &self,
        issuer: &str,
        endpoint: &str,
        headers: &HeaderMap,
        now: i64,
    ) -> Result<(), OidcApiError> {
        let ip = single_header(headers, CLIENT_IP_HEADER).unwrap_or("unknown");
        let key = format!(
            "ip:{issuer}:{endpoint}:{}",
            ip.chars().take(64).collect::<String>()
        );
        let allowed = self
            .oidc_store
            .check_rate_limit(&key, self.config.rate_limit_per_ip_per_minute, 60, now)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
        if allowed {
            Ok(())
        } else {
            Err(OidcApiError::RateLimited)
        }
    }

    pub(super) async fn enforce_client_rate_limit(
        &self,
        issuer: &str,
        client_id: &str,
        endpoint: &str,
        now: i64,
    ) -> Result<(), OidcApiError> {
        let key = format!("client:{issuer}:{client_id}:{endpoint}");
        let allowed = self
            .oidc_store
            .check_rate_limit(&key, self.config.rate_limit_per_client_per_minute, 60, now)
            .await
            .map_err(|_| OidcApiError::ServerError)?;
        if allowed {
            Ok(())
        } else {
            Err(OidcApiError::RateLimited)
        }
    }
}
