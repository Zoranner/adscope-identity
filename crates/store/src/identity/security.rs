use super::*;

impl Repository {
    pub async fn get_security_version(&self, person_id: &str) -> anyhow::Result<u64> {
        let backend = self.db.get_database_backend();
        match self
            .db
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT security_version FROM person_security WHERE person_id = ?",
                ),
                [person_id.into()],
            ))
            .await?
        {
            Some(row) => i64_to_u64_revision(row.try_get("", "security_version")?),
            None => Ok(1),
        }
    }

    pub async fn bump_security_version(&self, person_id: &str) -> anyhow::Result<u64> {
        let transaction = self.db.begin().await?;
        let version = increment_security_version_in_tx(&transaction, person_id).await?;
        transaction.commit().await?;
        Ok(version)
    }

    pub async fn revoke_all_sessions_with_audit(
        &self,
        person_id: &str,
        audit: Option<&AuditEventInput>,
    ) -> anyhow::Result<Option<u64>> {
        let transaction = self.db.begin().await?;
        let backend = transaction.get_database_backend();
        let exists = transaction
            .query_one_raw(Statement::from_sql_and_values(
                backend,
                bind_placeholders(
                    backend,
                    "SELECT 1 AS present FROM users WHERE person_id = ?",
                ),
                [person_id.into()],
            ))
            .await?;
        if exists.is_none() {
            transaction.rollback().await?;
            return Ok(None);
        }
        let version = increment_security_version_in_tx(&transaction, person_id).await?;
        if let Some(audit) = audit {
            insert_audit_event_in_tx(&transaction, audit).await?;
        }
        transaction.commit().await?;
        Ok(Some(version))
    }

    pub async fn get_security_snapshot(
        &self,
        person_id: &str,
    ) -> anyhow::Result<PersonSecuritySnapshot> {
        let user = user::Entity::find_by_id(person_id).one(&self.db).await?;
        let security_version = self.get_security_version(person_id).await?;
        let groups = self.list_groups_for_person(person_id).await?;
        Ok(match user {
            Some(user) => {
                let status = crate::mapping::user_status_from_storage(&user.status)?;
                PersonSecuritySnapshot {
                    person_id: user.person_id,
                    exists: true,
                    active: status == UserStatus::Active,
                    security_version,
                    username: Some(user.username),
                    display_name: Some(user.display_name),
                    email: user.email,
                    mobile: user.mobile,
                    telephone: user.telephone,
                    groups,
                }
            }
            None => PersonSecuritySnapshot {
                person_id: person_id.to_string(),
                exists: false,
                active: false,
                security_version,
                username: None,
                display_name: None,
                email: None,
                mobile: None,
                telephone: None,
                groups: Vec::new(),
            },
        })
    }

    pub async fn list_groups_for_person(&self, person_id: &str) -> anyhow::Result<Vec<String>> {
        let mut groups = Vec::new();
        for record in group::Entity::find()
            .order_by_asc(group::Column::Id)
            .all(&self.db)
            .await?
        {
            let members: Vec<String> = serde_json::from_str(&record.member_person_ids)?;
            if members.iter().any(|member| member == person_id) {
                groups.push(record.id);
            }
        }
        Ok(groups)
    }
}
