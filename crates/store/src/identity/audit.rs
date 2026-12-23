use super::*;

impl Repository {
    pub async fn append_audit_event(
        &self,
        event: AuditEventInput,
    ) -> anyhow::Result<AuditEventRecord> {
        let transaction = self.db.begin().await?;
        let id = insert_audit_event_in_tx(&transaction, &event).await?;
        transaction.commit().await?;
        Ok(AuditEventRecord {
            id,
            occurred_at: now_unix_seconds(),
            issuer: event.issuer,
            actor_person_id: event.actor_person_id,
            actor_client_id: event.actor_client_id,
            action: event.action,
            outcome: event.outcome,
            reason_code: event.reason_code,
            correlation_id: event.correlation_id,
            target: event.target,
            metadata: event.metadata,
        })
    }

    pub async fn list_audit_events(&self, limit: usize) -> anyhow::Result<Vec<AuditEventRecord>> {
        let backend = self.db.get_database_backend();
        let rows = self
            .db
            .query_all_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT id, occurred_at, issuer, actor_person_id, actor_client_id, action, \
                     outcome, reason_code, correlation_id, target, metadata \
                     FROM audit_events ORDER BY occurred_at DESC, id DESC LIMIT ?",
                ),
                [(limit.clamp(1, 1000) as i64).into()],
            ))
            .await?;
        rows.into_iter()
            .map(|row| {
                Ok(AuditEventRecord {
                    id: row.try_get("", "id")?,
                    occurred_at: row.try_get("", "occurred_at")?,
                    issuer: row.try_get("", "issuer")?,
                    actor_person_id: row.try_get("", "actor_person_id")?,
                    actor_client_id: row.try_get("", "actor_client_id")?,
                    action: row.try_get("", "action")?,
                    outcome: row.try_get("", "outcome")?,
                    reason_code: row.try_get("", "reason_code")?,
                    correlation_id: row.try_get("", "correlation_id")?,
                    target: row.try_get("", "target")?,
                    metadata: row.try_get("", "metadata")?,
                })
            })
            .collect()
    }

    pub async fn change_user_password_with_audit(
        &self,
        person_id: &str,
        input: UserCredentialInput,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<u64> {
        for _ in 0..MAX_REVISION_ALLOCATION_ATTEMPTS {
            let transaction = self.db.begin().await?;
            let Some(revision) = try_allocate_credential_revision(&transaction).await? else {
                transaction.rollback().await?;
                continue;
            };

            user_credential::Entity::delete_by_id(person_id)
                .exec(&transaction)
                .await?;
            user_credential::ActiveModel {
                person_id: Set(person_id.to_string()),
                password_ciphertext: Set(input.password_ciphertext.clone()),
                password_verifier: Set(input.password_verifier.clone()),
                changed_revision: Set(revision),
            }
            .insert(&transaction)
            .await?;
            increment_security_version_in_tx(&transaction, person_id).await?;
            if let Some(audit) = audit {
                insert_audit_event_in_tx(&transaction, audit).await?;
            }
            transaction.commit().await?;
            return i64_to_u64_revision(revision);
        }

        anyhow::bail!("failed to allocate credential revision after retries")
    }

    pub async fn delete_user_with_audit(
        &self,
        person_id: &str,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<Option<u64>> {
        for _ in 0..MAX_REVISION_ALLOCATION_ATTEMPTS {
            let transaction = self.db.begin().await?;
            let Some(revision) = try_allocate_directory_revision(&transaction).await? else {
                transaction.rollback().await?;
                continue;
            };
            if user::Entity::find_by_id(person_id)
                .one(&transaction)
                .await?
                .is_none()
            {
                transaction.rollback().await?;
                return Ok(None);
            }

            increment_security_version_in_tx(&transaction, person_id).await?;
            user_credential::Entity::delete_by_id(person_id)
                .exec(&transaction)
                .await?;
            let backend = transaction.get_database_backend();
            transaction
                .execute_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(
                        backend,
                        "DELETE FROM webauthn_credentials WHERE person_id = ?",
                    ),
                    [person_id.into()],
                ))
                .await?;
            transaction
                .execute_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(backend, "DELETE FROM person_roles WHERE person_id = ?"),
                    [person_id.into()],
                ))
                .await?;
            user::Entity::delete_by_id(person_id)
                .exec(&transaction)
                .await?;

            let groups = group::Entity::find().all(&transaction).await?;
            for record in groups {
                let mut members: Vec<String> = serde_json::from_str(&record.member_person_ids)?;
                if !members.iter().any(|member| member == person_id) {
                    continue;
                }
                members.retain(|member| member != person_id);
                group::Entity::delete_by_id(record.id.as_str())
                    .exec(&transaction)
                    .await?;
                group::ActiveModel {
                    id: Set(record.id),
                    name: Set(record.name),
                    organizational_unit_id: Set(record.organizational_unit_id),
                    member_person_ids: Set(serde_json::to_string(&members)?),
                    changed_revision: Set(revision),
                }
                .insert(&transaction)
                .await?;
            }

            transaction
                .execute_raw(Statement::from_sql_and_values(
                    backend,
                    bind_placeholders(
                        backend,
                        "INSERT INTO deleted_users (person_id, changed_revision) VALUES (?, ?) \
                         ON CONFLICT (person_id) DO UPDATE \
                         SET changed_revision = excluded.changed_revision",
                    ),
                    [person_id.into(), revision.into()],
                ))
                .await?;
            if let Some(audit) = audit {
                insert_audit_event_in_tx(&transaction, audit).await?;
            }

            transaction.commit().await?;
            return Ok(Some(i64_to_u64_revision(revision)?));
        }

        anyhow::bail!("failed to allocate directory revision after retries")
    }

    pub async fn set_user_status_with_audit(
        &self,
        person_id: &str,
        status: UserStatus,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<Option<(User, u64)>> {
        for _ in 0..MAX_REVISION_ALLOCATION_ATTEMPTS {
            let transaction = self.db.begin().await?;
            let Some(revision) = try_allocate_directory_revision(&transaction).await? else {
                transaction.rollback().await?;
                continue;
            };
            let Some(existing) = user::Entity::find_by_id(person_id)
                .one(&transaction)
                .await?
            else {
                transaction.rollback().await?;
                return Ok(None);
            };
            let existing_status = existing.status.clone();
            let new_status = crate::mapping::user_status_to_storage(status);
            ensure_security_version_in_tx(&transaction, person_id).await?;
            if existing_status == "active" && new_status == "disabled" {
                increment_security_version_in_tx(&transaction, person_id).await?;
            }

            user::Entity::delete_by_id(person_id)
                .exec(&transaction)
                .await?;
            let updated = user::ActiveModel {
                person_id: Set(existing.person_id),
                username: Set(existing.username),
                display_name: Set(existing.display_name),
                surname: Set(existing.surname),
                given_name: Set(existing.given_name),
                email: Set(existing.email),
                mobile: Set(existing.mobile),
                telephone: Set(existing.telephone),
                organizational_unit_id: Set(existing.organizational_unit_id),
                status: Set(new_status.to_string()),
                changed_revision: Set(revision),
            }
            .insert(&transaction)
            .await?;
            if let Some(audit) = audit {
                insert_audit_event_in_tx(&transaction, audit).await?;
            }
            transaction.commit().await?;
            return Ok(Some((
                User::try_from(updated)?,
                i64_to_u64_revision(revision)?,
            )));
        }

        anyhow::bail!("failed to allocate directory revision after retries")
    }
}
