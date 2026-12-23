use super::*;

impl Repository {
    pub async fn list_domains(&self) -> anyhow::Result<Vec<DomainRecord>> {
        use entities::domain;

        domain::Entity::find()
            .order_by_asc(domain::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(DomainRecord::try_from)
            .collect()
    }

    pub async fn upsert_domain(&self, domain: DomainRecord) -> anyhow::Result<DomainRecord> {
        use entities::domain;

        let transaction = self.db.begin().await?;
        domain::Entity::delete_by_id(domain.id.as_str())
            .exec(&transaction)
            .await?;
        let domain = domain_active_model(domain)?.insert(&transaction).await?;
        transaction.commit().await?;
        DomainRecord::try_from(domain)
    }

    pub async fn create_domain(
        &self,
        domain: DomainRecord,
    ) -> anyhow::Result<Option<DomainRecord>> {
        self.create_domain_with_audit(domain, None).await
    }

    pub async fn create_domain_with_audit(
        &self,
        domain: DomainRecord,
        audit: Option<&crate::models::AuditEventInput>,
    ) -> anyhow::Result<Option<DomainRecord>> {
        let domain = domain_active_model(domain)?;
        let transaction = self.db.begin().await?;
        match domain.insert(&transaction).await {
            Ok(domain) => {
                if let Some(audit) = audit {
                    crate::identity::insert_audit_event_in_tx(&transaction, audit).await?;
                }
                let record = DomainRecord::try_from(domain)?;
                transaction.commit().await?;
                Ok(Some(record))
            }
            Err(error) if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) => {
                transaction.rollback().await?;
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn update_domain(
        &self,
        domain_id: &str,
        patch: DomainPatch,
    ) -> anyhow::Result<Option<DomainRecord>> {
        self.update_domain_with_audit(domain_id, patch, None).await
    }

    pub async fn update_domain_with_audit(
        &self,
        domain_id: &str,
        patch: DomainPatch,
        audit: Option<&crate::models::AuditEventInput>,
    ) -> anyhow::Result<Option<DomainRecord>> {
        use entities::domain;

        let mut domain = domain::ActiveModel {
            id: Set(domain_id.to_string()),
            ..Default::default()
        };

        if let Some(name) = patch.name {
            domain.name = Set(name);
        }
        if let Some(enabled) = patch.enabled {
            domain.enabled = Set(enabled);
        }
        if let Some(mirror_root_dn) = patch.mirror_root_dn {
            domain.mirror_root_dn = Set(mirror_root_dn);
        }
        if let Some(quarantine_ou_dn) = patch.quarantine_ou_dn {
            domain.quarantine_ou_dn = Set(quarantine_ou_dn);
        }
        if let Some(upn_suffix) = patch.upn_suffix {
            domain.upn_suffix = Set(upn_suffix);
        }
        if let Some(person_id_attribute) = patch.person_id_attribute {
            domain.person_id_attribute = Set(person_id_attribute);
        }
        if let Some(managed_group_id_attribute) = patch.managed_group_id_attribute {
            domain.managed_group_id_attribute = Set(managed_group_id_attribute);
        }
        if let Some(syncer_key_hash) = patch.syncer_key_hash {
            domain.syncer_key_hash = Set(syncer_key_hash);
        }

        let transaction = self.db.begin().await?;
        match domain.update(&transaction).await {
            Ok(domain) => {
                if let Some(audit) = audit {
                    crate::identity::insert_audit_event_in_tx(&transaction, audit).await?;
                }
                let record = DomainRecord::try_from(domain)?;
                transaction.commit().await?;
                Ok(Some(record))
            }
            Err(DbErr::RecordNotUpdated) => {
                transaction.rollback().await?;
                Ok(None)
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn seed_domain(&self, domain: DomainRecord) -> anyhow::Result<()> {
        self.upsert_domain(domain).await.map(|_| ())
    }

    pub async fn get_domain(&self, domain_id: &str) -> anyhow::Result<Option<DomainRecord>> {
        use entities::domain;

        let Some(model) = domain::Entity::find_by_id(domain_id).one(&self.db).await? else {
            return Ok(None);
        };

        Ok(Some(DomainRecord::try_from(model)?))
    }
}
