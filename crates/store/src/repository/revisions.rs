use super::*;

impl Repository {
    pub async fn confirm_directory_revision(
        &self,
        domain_id: &str,
        revision: u64,
    ) -> anyhow::Result<()> {
        let server_revision = self.current_directory_revision().await?;
        self.confirm_revision(
            domain_id,
            revision,
            server_revision,
            SyncRevisionChannel::Directory,
        )
        .await
    }

    pub async fn confirm_credential_revision(
        &self,
        domain_id: &str,
        revision: u64,
    ) -> anyhow::Result<()> {
        let server_revision = self.current_credential_revision().await?;
        self.confirm_revision(
            domain_id,
            revision,
            server_revision,
            SyncRevisionChannel::Credential,
        )
        .await
    }

    pub(super) async fn ensure_metadata(&self) -> anyhow::Result<()> {
        use entities::sync_metadata;

        if sync_metadata::Entity::find_by_id(METADATA_KEY)
            .one(&self.db)
            .await?
            .is_none()
        {
            sync_metadata::ActiveModel {
                key: Set(METADATA_KEY.to_string()),
                directory_revision: Set(0),
                credential_revision: Set(0),
            }
            .insert(&self.db)
            .await?;
        }
        Ok(())
    }

    pub async fn current_directory_revision(&self) -> anyhow::Result<u64> {
        i64_to_u64_revision(load_metadata(&self.db).await?.directory_revision)
    }

    pub async fn current_credential_revision(&self) -> anyhow::Result<u64> {
        i64_to_u64_revision(load_metadata(&self.db).await?.credential_revision)
    }

    pub(super) async fn require_domain(&self, domain_id: &str) -> anyhow::Result<DomainRecord> {
        self.get_domain(domain_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("unknown domain: {domain_id}"))
    }

    async fn confirm_revision(
        &self,
        domain_id: &str,
        revision: u64,
        server_revision: u64,
        channel: SyncRevisionChannel,
    ) -> anyhow::Result<()> {
        let revision = u64_to_i64_revision(revision)?;
        let server_revision = u64_to_i64_revision(server_revision)?;
        let backend = self.db.get_database_backend();
        let statement = Statement::from_sql_and_values(
            backend,
            confirm_revision_update_sql(backend, channel),
            vec![
                revision.into(),
                domain_id.into(),
                revision.into(),
                revision.into(),
                server_revision.into(),
            ],
        );
        let result = self.db.execute_raw(statement).await?;
        if result.rows_affected() != 1 {
            anyhow::bail!("confirmed revision was rejected");
        }
        Ok(())
    }
}
