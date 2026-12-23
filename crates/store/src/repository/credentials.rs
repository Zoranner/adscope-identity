use super::*;

impl Repository {
    pub async fn change_user_password(
        &self,
        person_id: &str,
        input: UserCredentialInput,
    ) -> anyhow::Result<u64> {
        self.change_user_password_with_audit(person_id, input, None)
            .await
    }

    pub async fn get_credential_record(
        &self,
        person_id: &str,
    ) -> anyhow::Result<Option<CredentialRecord>> {
        use entities::user_credential;

        user_credential::Entity::find_by_id(person_id)
            .one(&self.db)
            .await?
            .map(CredentialRecord::try_from)
            .transpose()
    }

    pub async fn list_credentials_changed_after(
        &self,
        domain_id: &str,
        applied_revision: u64,
        rebuild: bool,
        limit: usize,
    ) -> anyhow::Result<CredentialCiphertextBatch> {
        self.list_credentials_changed_after_for_domain(domain_id, applied_revision, rebuild, limit)
            .await
    }

    async fn list_credentials_changed_after_for_domain(
        &self,
        domain_id: &str,
        applied_revision: u64,
        rebuild: bool,
        limit: usize,
    ) -> anyhow::Result<CredentialCiphertextBatch> {
        use entities::{user, user_credential};

        let domain = self.require_domain(domain_id).await?;
        let server_revision = self.current_credential_revision().await?;
        let threshold = if rebuild { 0 } else { applied_revision };
        let threshold = u64_to_i64_revision(threshold)?;
        if applied_revision > domain.applied_credential_revision {
            anyhow::bail!("requested credential revision exceeds confirmed domain revision");
        }
        if !rebuild && applied_revision > server_revision {
            anyhow::bail!("applied credential revision exceeds server revision");
        }

        let mut revisions = user_credential::Entity::find()
            .filter(user_credential::Column::ChangedRevision.gt(threshold))
            .order_by_asc(user_credential::Column::ChangedRevision)
            .all(&self.db)
            .await?
            .into_iter()
            .map(|model| i64_to_u64_revision(model.changed_revision))
            .collect::<anyhow::Result<Vec<_>>>()?;
        revisions.sort_unstable();
        revisions.dedup();

        let limit = limit.max(1);
        let has_more = revisions.len() > limit;
        let batch_revision = revisions
            .get(limit - 1)
            .or_else(|| revisions.last())
            .copied()
            .unwrap_or(server_revision);

        let credential_models = user_credential::Entity::find()
            .filter(user_credential::Column::ChangedRevision.gt(threshold))
            .filter(
                user_credential::Column::ChangedRevision.lte(u64_to_i64_revision(batch_revision)?),
            )
            .order_by_asc(user_credential::Column::ChangedRevision)
            .order_by_asc(user_credential::Column::PersonId)
            .all(&self.db)
            .await?;
        let mut credentials = Vec::with_capacity(credential_models.len());
        for model in credential_models {
            let status = user::Entity::find_by_id(model.person_id.as_str())
                .one(&self.db)
                .await?
                .map(|user| user_status_from_storage(&user.status))
                .transpose()?
                .unwrap_or(UserStatus::Active);
            credentials.push(CredentialCiphertextEntry {
                person_id: model.person_id,
                password_ciphertext: model.password_ciphertext,
                status,
                changed_revision: i64_to_u64_revision(model.changed_revision)?,
            });
        }

        Ok(CredentialCiphertextBatch {
            server_revision,
            batch_revision,
            credentials,
            has_more,
        })
    }
}
