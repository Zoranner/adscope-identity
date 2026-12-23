use super::*;

impl Repository {
    pub async fn assign_role(
        &self,
        person_id: &str,
        role: AdminRole,
        scope_id: Option<&str>,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let scope = if role == AdminRole::ApplicationAdmin {
            scope_id.unwrap_or("").trim()
        } else {
            ""
        };
        let result = transaction
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "INSERT INTO person_roles (person_id, role, scope_id) VALUES (?, ?, ?) \
                     ON CONFLICT (person_id, role, scope_id) DO NOTHING",
                ),
                [person_id.into(), role.as_str().into(), scope.into()],
            ))
            .await?;
        let inserted = result.rows_affected() == 1;
        if inserted && let Some(audit) = audit {
            insert_audit_event_in_tx(&transaction, audit).await?;
        }
        transaction.commit().await?;
        Ok(inserted)
    }

    pub async fn revoke_role(
        &self,
        person_id: &str,
        role: AdminRole,
        scope_id: Option<&str>,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<bool> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let scope = if role == AdminRole::ApplicationAdmin {
            scope_id.unwrap_or("").trim()
        } else {
            ""
        };
        let result = transaction
            .execute_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "DELETE FROM person_roles WHERE person_id = ? AND role = ? AND scope_id = ?",
                ),
                [person_id.into(), role.as_str().into(), scope.into()],
            ))
            .await?;
        let removed = result.rows_affected() == 1;
        if removed && let Some(audit) = audit {
            insert_audit_event_in_tx(&transaction, audit).await?;
        }
        transaction.commit().await?;
        Ok(removed)
    }

    pub async fn list_roles(&self, person_id: &str) -> anyhow::Result<Vec<PersonRoleRecord>> {
        let backend = self.db.get_database_backend();
        let rows = self
            .db
            .query_all_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT role, scope_id FROM person_roles WHERE person_id = ? \
                     ORDER BY role, scope_id",
                ),
                [person_id.into()],
            ))
            .await?;
        rows.into_iter()
            .map(|row| {
                let role_text: String = row.try_get("", "role")?;
                let scope_id: String = row.try_get("", "scope_id")?;
                let role = role_text
                    .parse::<AdminRole>()
                    .map_err(|error| anyhow::anyhow!(error))?;
                Ok(PersonRoleRecord {
                    person_id: person_id.to_string(),
                    role,
                    scope_id: (!scope_id.is_empty()).then_some(scope_id),
                })
            })
            .collect()
    }

    pub async fn has_role(
        &self,
        person_id: &str,
        role: AdminRole,
        scope_id: Option<&str>,
    ) -> anyhow::Result<bool> {
        let roles = self.list_roles(person_id).await?;
        Ok(roles.iter().any(|record| {
            record.role == role
                && (role != AdminRole::ApplicationAdmin
                    || scope_id.is_none()
                    || record.scope_id.as_deref() == scope_id)
        }))
    }

    pub async fn ensure_bootstrap_identity_admins(
        &self,
        person_ids: &[String],
    ) -> anyhow::Result<()> {
        for person_id in person_ids {
            if person_id.trim().is_empty() {
                continue;
            }
            let audit = AuditEventInput {
                issuer: None,
                actor_person_id: None,
                actor_client_id: None,
                action: "role.bootstrap".to_string(),
                outcome: "success".to_string(),
                reason_code: None,
                correlation_id: None,
                target: Some(person_id.clone()),
                metadata: None,
            };
            self.assign_role(
                person_id,
                AdminRole::IdentityPlatformAdmin,
                None,
                Some(&audit),
            )
            .await?;
        }
        Ok(())
    }
}
