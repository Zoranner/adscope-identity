use super::*;

impl Repository {
    pub async fn list_organizational_units(&self) -> anyhow::Result<Vec<OrganizationalUnit>> {
        use entities::organizational_unit;

        organizational_unit::Entity::find()
            .order_by_asc(organizational_unit::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(OrganizationalUnit::try_from)
            .collect()
    }

    pub async fn get_organizational_unit(
        &self,
        ou_id: &str,
    ) -> anyhow::Result<Option<OrganizationalUnit>> {
        use entities::organizational_unit;

        organizational_unit::Entity::find_by_id(ou_id)
            .one(&self.db)
            .await?
            .map(OrganizationalUnit::try_from)
            .transpose()
    }

    pub async fn list_users(&self, filter: UserListFilter) -> anyhow::Result<Vec<User>> {
        use entities::user;

        let mut query = user::Entity::find();
        if let Some(person_id) = filter.person_id {
            query = query.filter(user::Column::PersonId.eq(person_id));
        }
        if let Some(username) = filter.username {
            query = query.filter(user::Column::Username.eq(username));
        }
        if let Some(organizational_unit_id) = filter.organizational_unit_id {
            query = query.filter(user::Column::OrganizationalUnitId.eq(organizational_unit_id));
        }
        if let Some(status) = filter.status {
            query = query.filter(user::Column::Status.eq(user_status_to_storage(status)));
        }

        query
            .order_by_asc(user::Column::PersonId)
            .all(&self.db)
            .await?
            .into_iter()
            .map(User::try_from)
            .collect()
    }

    pub async fn get_user(&self, person_id: &str) -> anyhow::Result<Option<User>> {
        use entities::user;

        user::Entity::find_by_id(person_id)
            .one(&self.db)
            .await?
            .map(User::try_from)
            .transpose()
    }

    pub async fn get_user_by_username(&self, username: &str) -> anyhow::Result<Option<User>> {
        use entities::user;

        user::Entity::find()
            .filter(user::Column::Username.eq(username))
            .one(&self.db)
            .await?
            .map(User::try_from)
            .transpose()
    }

    pub async fn create_user_with_initial_credential(
        &self,
        input: UserCreateInput,
    ) -> anyhow::Result<Option<(User, u64, u64)>> {
        self.create_user_with_initial_credential_with_audit(input, None)
            .await
    }

    pub async fn create_user_with_initial_credential_with_audit(
        &self,
        input: UserCreateInput,
        audit: Option<&crate::models::AuditEventInput>,
    ) -> anyhow::Result<Option<(User, u64, u64)>> {
        use entities::{user, user_credential};

        let UserCreateInput {
            directory,
            credential,
        } = input;

        for _ in 0..MAX_REVISION_ALLOCATION_ATTEMPTS {
            let transaction = self.db.begin().await?;
            let person_id = new_person_id();
            if person_id_is_deleted(&transaction, transaction.get_database_backend(), &person_id)
                .await?
            {
                transaction.rollback().await?;
                continue;
            }
            let directory_revision = match try_allocate_directory_revision(&transaction).await {
                Ok(Some(revision)) => revision,
                Ok(None) => {
                    transaction.rollback().await?;
                    continue;
                }
                Err(error) => {
                    transaction.rollback().await?;
                    return Err(error);
                }
            };

            let created = match (user::ActiveModel {
                person_id: Set(person_id.clone()),
                username: Set(directory.username.clone()),
                display_name: Set(directory.display_name.clone()),
                surname: Set(directory.surname.clone()),
                given_name: Set(directory.given_name.clone()),
                email: Set(directory.email.clone()),
                mobile: Set(directory.mobile.clone()),
                telephone: Set(directory.telephone.clone()),
                organizational_unit_id: Set(directory.organizational_unit_id.clone()),
                status: Set(user_status_to_storage(directory.status).to_string()),
                changed_revision: Set(directory_revision),
            })
            .insert(&transaction)
            .await
            {
                Ok(user) => user,
                Err(error)
                    if matches!(error.sql_err(), Some(SqlErr::UniqueConstraintViolation(_))) =>
                {
                    transaction.rollback().await?;
                    return Ok(None);
                }
                Err(error) => {
                    transaction.rollback().await?;
                    return Err(error.into());
                }
            };

            let credential_revision = match try_allocate_credential_revision(&transaction).await {
                Ok(Some(revision)) => revision,
                Ok(None) => {
                    transaction.rollback().await?;
                    continue;
                }
                Err(error) => {
                    transaction.rollback().await?;
                    return Err(error);
                }
            };

            if let Err(error) = (user_credential::ActiveModel {
                person_id: Set(person_id.clone()),
                password_ciphertext: Set(credential.password_ciphertext.clone()),
                password_verifier: Set(credential.password_verifier.clone()),
                changed_revision: Set(credential_revision),
            }
            .insert(&transaction)
            .await)
            {
                transaction.rollback().await?;
                return Err(error.into());
            }
            crate::identity::ensure_security_version_in_tx(&transaction, &person_id).await?;

            let user = match User::try_from(created) {
                Ok(user) => user,
                Err(error) => {
                    transaction.rollback().await?;
                    return Err(error);
                }
            };
            let directory_revision = match i64_to_u64_revision(directory_revision) {
                Ok(revision) => revision,
                Err(error) => {
                    transaction.rollback().await?;
                    return Err(error);
                }
            };
            let credential_revision = match i64_to_u64_revision(credential_revision) {
                Ok(revision) => revision,
                Err(error) => {
                    transaction.rollback().await?;
                    return Err(error);
                }
            };

            if let Some(audit) = audit {
                let mut event = audit.clone();
                if event.target.is_none() {
                    event.target = Some(person_id.clone());
                }
                crate::identity::insert_audit_event_in_tx(&transaction, &event).await?;
            }
            transaction.commit().await?;
            return Ok(Some((user, directory_revision, credential_revision)));
        }

        anyhow::bail!("failed to allocate revisions after retries")
    }

    pub async fn update_user_contact(
        &self,
        person_id: &str,
        contact: UserContactPatch,
    ) -> anyhow::Result<(User, u64)> {
        use entities::user;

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
                anyhow::bail!("unknown user: {person_id}");
            };

            user::Entity::delete_by_id(person_id)
                .exec(&transaction)
                .await?;
            let updated = user::ActiveModel {
                person_id: Set(existing.person_id),
                username: Set(existing.username),
                display_name: Set(existing.display_name),
                surname: Set(existing.surname),
                given_name: Set(existing.given_name),
                email: Set(contact.email),
                mobile: Set(contact.mobile),
                telephone: Set(contact.telephone),
                organizational_unit_id: Set(existing.organizational_unit_id),
                status: Set(existing.status),
                changed_revision: Set(revision),
            }
            .insert(&transaction)
            .await?;

            transaction.commit().await?;
            return Ok((User::try_from(updated)?, i64_to_u64_revision(revision)?));
        }

        anyhow::bail!("failed to allocate directory revision after retries")
    }

    pub async fn delete_ou(&self, ou_id: &str) -> anyhow::Result<DeleteOuOutcome> {
        self.delete_ou_with_audit(ou_id, None).await
    }

    pub async fn delete_ou_with_audit(
        &self,
        ou_id: &str,
        audit: Option<&crate::models::AuditEventInput>,
    ) -> anyhow::Result<DeleteOuOutcome> {
        use entities::{group, organizational_unit, user};

        for _ in 0..MAX_REVISION_ALLOCATION_ATTEMPTS {
            let transaction = self.db.begin().await?;
            let Some(_revision) = try_allocate_directory_revision(&transaction).await? else {
                transaction.rollback().await?;
                continue;
            };
            if organizational_unit::Entity::find_by_id(ou_id)
                .one(&transaction)
                .await?
                .is_none()
            {
                transaction.rollback().await?;
                return Ok(DeleteOuOutcome::NotFound);
            }

            let has_children = organizational_unit::Entity::find()
                .filter(organizational_unit::Column::ParentId.eq(ou_id))
                .count(&transaction)
                .await?
                > 0;
            let has_users = user::Entity::find()
                .filter(user::Column::OrganizationalUnitId.eq(ou_id))
                .count(&transaction)
                .await?
                > 0;
            let has_groups = group::Entity::find()
                .filter(group::Column::OrganizationalUnitId.eq(ou_id))
                .count(&transaction)
                .await?
                > 0;
            if has_children || has_users || has_groups {
                transaction.rollback().await?;
                return Ok(DeleteOuOutcome::NotEmpty);
            }

            organizational_unit::Entity::delete_by_id(ou_id)
                .exec(&transaction)
                .await?;
            if let Some(audit) = audit {
                crate::identity::insert_audit_event_in_tx(&transaction, audit).await?;
            }
            transaction.commit().await?;
            return Ok(DeleteOuOutcome::Deleted);
        }

        anyhow::bail!("failed to allocate directory revision after retries")
    }

    pub async fn delete_user(&self, person_id: &str) -> anyhow::Result<Option<u64>> {
        self.delete_user_with_audit(person_id, None).await
    }
}
