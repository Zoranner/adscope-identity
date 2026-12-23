use super::*;

const BACKCHANNEL_RETRY_BASE_SECONDS: i64 = 5;
const BACKCHANNEL_RETRY_MAX_SECONDS: i64 = 3_600;

pub(super) fn retry_delay_seconds(attempts: u64) -> i64 {
    let factor = 1_i64 << attempts.min(10) as u32;
    BACKCHANNEL_RETRY_BASE_SECONDS
        .saturating_mul(factor)
        .min(BACKCHANNEL_RETRY_MAX_SECONDS)
}

pub(crate) async fn notify_session_revoked(
    state: &AppState,
    issuer: &str,
    sid: &str,
    now: i64,
) -> anyhow::Result<()> {
    notify_session_revoked_with(&state.oidc_store, &state.config, issuer, sid, now).await
}

pub(crate) async fn notify_session_revoked_with(
    store: &crate::oidc::store::OidcStore,
    config: &crate::config::CoreConfig,
    issuer: &str,
    sid: &str,
    now: i64,
) -> anyhow::Result<()> {
    let grants = store.revoke_grants_for_session(issuer, sid, now).await?;
    for task in tasks_for_grants(store, config, grants, now).await? {
        store.insert_backchannel_task(&task).await?;
    }
    Ok(())
}

pub(crate) async fn session_revocation_tasks(
    store: &crate::oidc::store::OidcStore,
    config: &crate::config::CoreConfig,
    issuer: &str,
    sid: &str,
    now: i64,
) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
    let grants = store.list_grants_for_session(issuer, sid).await?;
    tasks_for_grants(store, config, grants, now).await
}

pub(crate) async fn person_revocation_tasks(
    store: &crate::oidc::store::OidcStore,
    config: &crate::config::CoreConfig,
    person_id: &str,
    now: i64,
) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
    let grants = store.list_grants_for_person(person_id).await?;
    tasks_for_grants(store, config, grants, now).await
}

async fn tasks_for_grants(
    store: &crate::oidc::store::OidcStore,
    config: &crate::config::CoreConfig,
    grants: Vec<GrantRecord>,
    now: i64,
) -> anyhow::Result<Vec<BackchannelTaskRecord>> {
    let mut tasks = Vec::new();
    for grant in grants {
        let Some(client) = store
            .get_client_by_issuer_id(&grant.issuer, &grant.client_id)
            .await?
        else {
            continue;
        };
        let Some(uri) = client.backchannel_logout_uri else {
            continue;
        };
        let logout_token = tokens::issue_logout_token_parts(
            store,
            config,
            &grant.issuer,
            &client.client_id,
            &grant.session_sid,
            &grant.person_id,
            now.max(0) as u64,
        )
        .await?;
        tasks.push(BackchannelTaskRecord {
            id: format!("bc_{}", random_id()),
            issuer: grant.issuer,
            client_id: client.client_id,
            sid: grant.session_sid,
            person_id: grant.person_id,
            logout_token,
            uri,
            attempts: 0,
            next_attempt_at: now,
            delivered_at: None,
            last_error: None,
        });
    }
    Ok(tasks)
}

impl AppState {
    pub(crate) async fn deliver_backchannel_once(&self) -> anyhow::Result<usize> {
        let now = crate::oidc::crypto::now_unix_seconds();
        let tasks = self.oidc_store.pending_backchannel_tasks(now, 50).await?;
        let mut delivered = 0;
        for task in tasks {
            let result = self
                .http
                .post(&task.uri)
                .form(&[("logout_token", task.logout_token.as_str())])
                .send()
                .await;
            match result {
                Ok(response) if response.status().is_success() => {
                    let event = AuditEventInput {
                        issuer: Some(task.issuer.clone()),
                        actor_person_id: Some(task.person_id.clone()),
                        actor_client_id: Some(task.client_id.clone()),
                        action: "backchannel.delivered".to_string(),
                        outcome: "success".to_string(),
                        reason_code: None,
                        correlation_id: None,
                        target: Some(task.sid.clone()),
                        metadata: None,
                    };
                    self.oidc_store
                        .mark_backchannel_delivered(&task.id, now, Some(&event))
                        .await?;
                    delivered += 1;
                }
                Ok(response) => {
                    let delay = retry_delay_seconds(task.attempts);
                    let error = format!("http {}", response.status().as_u16());
                    let event = (task.attempts == 0).then(|| AuditEventInput {
                        issuer: Some(task.issuer.clone()),
                        actor_person_id: Some(task.person_id.clone()),
                        actor_client_id: Some(task.client_id.clone()),
                        action: "backchannel.failed".to_string(),
                        outcome: "failure".to_string(),
                        reason_code: Some(error.clone()),
                        correlation_id: None,
                        target: Some(task.sid.clone()),
                        metadata: None,
                    });
                    self.oidc_store
                        .mark_backchannel_failed(&task.id, now + delay, &error, now, event.as_ref())
                        .await?;
                }
                Err(error) => {
                    let delay = retry_delay_seconds(task.attempts);
                    let error_text = error
                        .without_url()
                        .to_string()
                        .chars()
                        .take(200)
                        .collect::<String>();
                    let event = (task.attempts == 0).then(|| AuditEventInput {
                        issuer: Some(task.issuer.clone()),
                        actor_person_id: Some(task.person_id.clone()),
                        actor_client_id: Some(task.client_id.clone()),
                        action: "backchannel.failed".to_string(),
                        outcome: "failure".to_string(),
                        reason_code: Some(error_text.clone()),
                        correlation_id: None,
                        target: Some(task.sid.clone()),
                        metadata: None,
                    });
                    self.oidc_store
                        .mark_backchannel_failed(
                            &task.id,
                            now + delay,
                            &error_text,
                            now,
                            event.as_ref(),
                        )
                        .await?;
                }
            }
        }
        Ok(delivered)
    }
}
