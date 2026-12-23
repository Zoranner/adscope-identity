use super::*;

impl Repository {
    pub async fn upsert_directory(
        &self,
        ous: Vec<OrganizationalUnit>,
        users: Vec<UserDirectoryPatch>,
        groups: Vec<Group>,
    ) -> anyhow::Result<u64> {
        self.upsert_directory_with_audit(ous, users, groups, None)
            .await
    }

    pub async fn upsert_directory_with_audit(
        &self,
        ous: Vec<OrganizationalUnit>,
        users: Vec<UserDirectoryPatch>,
        groups: Vec<Group>,
        audit: Option<&crate::models::AuditEventInput>,
    ) -> anyhow::Result<u64> {
        use entities::{group, organizational_unit, user};

        if ous.is_empty() && users.is_empty() && groups.is_empty() {
            return self.current_directory_revision().await;
        }

        for _ in 0..MAX_REVISION_ALLOCATION_ATTEMPTS {
            let transaction = self.db.begin().await?;
            let Some(revision) = try_allocate_directory_revision(&transaction).await? else {
                transaction.rollback().await?;
                continue;
            };

            for ou in &ous {
                organizational_unit::Entity::delete_by_id(ou.id.as_str())
                    .exec(&transaction)
                    .await?;
                organizational_unit::ActiveModel {
                    id: Set(ou.id.clone()),
                    name: Set(ou.name.clone()),
                    parent_id: Set(ou.parent_id.clone()),
                    changed_revision: Set(revision),
                }
                .insert(&transaction)
                .await?;
            }

            for user in &users {
                let existing = user::Entity::find_by_id(user.person_id.as_str())
                    .one(&transaction)
                    .await?;
                let backend = transaction.get_database_backend();
                if existing.is_none()
                    && person_id_is_deleted(&transaction, backend, &user.person_id).await?
                {
                    transaction.rollback().await?;
                    anyhow::bail!("deleted person_id cannot be reused: {}", user.person_id);
                }
                let existing_status = existing.map(|existing| existing.status);
                user::Entity::delete_by_id(user.person_id.as_str())
                    .exec(&transaction)
                    .await?;
                user::ActiveModel {
                    person_id: Set(user.person_id.clone()),
                    username: Set(user.username.clone()),
                    display_name: Set(user.display_name.clone()),
                    surname: Set(user.surname.clone()),
                    given_name: Set(user.given_name.clone()),
                    email: Set(user.email.clone()),
                    mobile: Set(user.mobile.clone()),
                    telephone: Set(user.telephone.clone()),
                    organizational_unit_id: Set(user.organizational_unit_id.clone()),
                    status: Set(user_status_to_storage(user.status).to_string()),
                    changed_revision: Set(revision),
                }
                .insert(&transaction)
                .await?;
                let new_status = user_status_to_storage(user.status);
                match existing_status.as_deref() {
                    None => {
                        crate::identity::ensure_security_version_in_tx(
                            &transaction,
                            &user.person_id,
                        )
                        .await?;
                    }
                    Some("active") if new_status == "disabled" => {
                        crate::identity::increment_security_version_in_tx(
                            &transaction,
                            &user.person_id,
                        )
                        .await?;
                    }
                    _ => {}
                }
            }

            for group in &groups {
                group::Entity::delete_by_id(group.id.as_str())
                    .exec(&transaction)
                    .await?;
                group::ActiveModel {
                    id: Set(group.id.clone()),
                    name: Set(group.name.clone()),
                    organizational_unit_id: Set(group.organizational_unit_id.clone()),
                    member_person_ids: Set(serde_json::to_string(&group.member_person_ids)?),
                    changed_revision: Set(revision),
                }
                .insert(&transaction)
                .await?;
            }

            if let Some(audit) = audit {
                crate::identity::insert_audit_event_in_tx(&transaction, audit).await?;
            }
            transaction.commit().await?;
            return i64_to_u64_revision(revision);
        }

        anyhow::bail!("failed to allocate directory revision after retries")
    }

    pub async fn list_directory_changed_after(
        &self,
        domain_id: &str,
        applied_revision: u64,
        rebuild: bool,
        limit: usize,
    ) -> anyhow::Result<DirectoryBatch> {
        use entities::{group, organizational_unit, user};

        let domain = self.require_domain(domain_id).await?;
        let server_revision = self.current_directory_revision().await?;
        let threshold = if rebuild { 0 } else { applied_revision };
        let threshold = u64_to_i64_revision(threshold)?;
        if applied_revision > domain.applied_directory_revision {
            anyhow::bail!("requested directory revision exceeds confirmed domain revision");
        }
        if !rebuild && applied_revision > server_revision {
            anyhow::bail!("applied directory revision exceeds server revision");
        }

        let mut revisions = organizational_unit::Entity::find()
            .select_only()
            .column(organizational_unit::Column::ChangedRevision)
            .filter(organizational_unit::Column::ChangedRevision.gt(threshold))
            .into_tuple::<i64>()
            .all(&self.db)
            .await?;
        revisions.extend(
            user::Entity::find()
                .select_only()
                .column(user::Column::ChangedRevision)
                .filter(user::Column::ChangedRevision.gt(threshold))
                .into_tuple::<i64>()
                .all(&self.db)
                .await?,
        );
        revisions.extend(
            group::Entity::find()
                .select_only()
                .column(group::Column::ChangedRevision)
                .filter(group::Column::ChangedRevision.gt(threshold))
                .into_tuple::<i64>()
                .all(&self.db)
                .await?,
        );
        revisions.extend(
            self.db
                .query_all_raw(Statement::from_sql_and_values(
                    self.db.get_database_backend(),
                    bind_placeholders(
                        self.db.get_database_backend(),
                        "SELECT changed_revision FROM deleted_users WHERE changed_revision > ?",
                    ),
                    [threshold.into()],
                ))
                .await?
                .into_iter()
                .map(|row| row.try_get::<i64>("", "changed_revision"))
                .collect::<Result<Vec<_>, _>>()?,
        );
        revisions.sort_unstable();
        revisions.dedup();

        let limit = limit.max(1);
        let has_more = revisions.len() > limit;
        let batch_revision = revisions
            .get(limit - 1)
            .or_else(|| revisions.last())
            .copied()
            .map(i64_to_u64_revision)
            .transpose()?
            .unwrap_or(server_revision);
        let batch_revision = u64_to_i64_revision(batch_revision)?;

        let users = user::Entity::find()
            .filter(user::Column::ChangedRevision.gt(threshold))
            .filter(user::Column::ChangedRevision.lte(batch_revision))
            .order_by_asc(user::Column::ChangedRevision)
            .order_by_asc(user::Column::PersonId)
            .all(&self.db)
            .await?
            .into_iter()
            .map(User::try_from)
            .collect::<anyhow::Result<Vec<_>>>()?;
        let groups = group::Entity::find()
            .filter(group::Column::ChangedRevision.gt(threshold))
            .filter(group::Column::ChangedRevision.lte(batch_revision))
            .order_by_asc(group::Column::ChangedRevision)
            .order_by_asc(group::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(Group::try_from)
            .collect::<anyhow::Result<Vec<_>>>()?;
        let organizational_units = organizational_unit::Entity::find()
            .filter(organizational_unit::Column::ChangedRevision.gt(threshold))
            .filter(organizational_unit::Column::ChangedRevision.lte(batch_revision))
            .order_by_asc(organizational_unit::Column::ChangedRevision)
            .order_by_asc(organizational_unit::Column::Id)
            .all(&self.db)
            .await?
            .into_iter()
            .map(OrganizationalUnit::try_from)
            .collect::<anyhow::Result<Vec<_>>>()?;
        let deleted_users = self
            .db
            .query_all_raw(Statement::from_sql_and_values(
                self.db.get_database_backend(),
                bind_placeholders(
                    self.db.get_database_backend(),
                    "SELECT person_id, changed_revision FROM deleted_users \
                     WHERE changed_revision > ? AND changed_revision <= ? \
                     ORDER BY changed_revision, person_id",
                ),
                [threshold.into(), batch_revision.into()],
            ))
            .await?
            .into_iter()
            .map(|row| {
                Ok(DeletedUser {
                    person_id: row.try_get("", "person_id")?,
                    changed_revision: i64_to_u64_revision(row.try_get("", "changed_revision")?)?,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;

        let organizational_unit_dns = self
            .organizational_unit_dns_for_batch(
                &domain.mirror_root_dn,
                &organizational_units,
                &users,
                &groups,
            )
            .await?;

        Ok(DirectoryBatch {
            server_revision,
            batch_revision: i64_to_u64_revision(batch_revision)?,
            organizational_units,
            organizational_unit_dns,
            users,
            groups,
            deleted_users,
            has_more,
        })
    }

    async fn organizational_unit_dns_for_batch(
        &self,
        mirror_root_dn: &str,
        organizational_units: &[OrganizationalUnit],
        users: &[User],
        groups: &[Group],
    ) -> anyhow::Result<BTreeMap<String, String>> {
        use entities::organizational_unit;

        let mut involved_ou_ids = BTreeSet::new();
        involved_ou_ids.extend(organizational_units.iter().map(|ou| ou.id.clone()));
        involved_ou_ids.extend(users.iter().map(|user| user.organizational_unit_id.clone()));
        involved_ou_ids.extend(
            groups
                .iter()
                .map(|group| group.organizational_unit_id.clone()),
        );

        let mut organizational_units_by_id: BTreeMap<String, OrganizationalUnit> = BTreeMap::new();
        let mut organizational_unit_dns: BTreeMap<String, String> = BTreeMap::new();
        for organizational_unit_id in involved_ou_ids {
            let mut chain = Vec::new();
            let mut current_id = organizational_unit_id;
            let mut visited = BTreeSet::new();

            loop {
                if organizational_unit_dns.contains_key(&current_id) {
                    break;
                }
                if !visited.insert(current_id.clone()) {
                    anyhow::bail!("cyclic OU hierarchy at {current_id}");
                }
                let organizational_unit = if let Some(organizational_unit) =
                    organizational_units_by_id.get(&current_id)
                {
                    organizational_unit.clone()
                } else {
                    let organizational_unit = organizational_unit::Entity::find_by_id(&current_id)
                        .one(&self.db)
                        .await?
                        .ok_or_else(|| {
                            anyhow::anyhow!("missing OU {current_id} required by directory batch")
                        })?;
                    let organizational_unit = OrganizationalUnit::try_from(organizational_unit)?;
                    organizational_units_by_id
                        .insert(current_id.clone(), organizational_unit.clone());
                    organizational_unit
                };
                current_id = match &organizational_unit.parent_id {
                    Some(parent_id) => parent_id.clone(),
                    None => {
                        chain.push(organizational_unit);
                        break;
                    }
                };
                chain.push(organizational_unit);
            }

            for organizational_unit in chain.into_iter().rev() {
                let parent_dn = match &organizational_unit.parent_id {
                    Some(parent_id) => organizational_unit_dns
                        .get(parent_id)
                        .ok_or_else(|| anyhow::anyhow!("missing parent OU DN {parent_id}"))?,
                    None => mirror_root_dn,
                };
                organizational_unit_dns.insert(
                    organizational_unit.id,
                    format!(
                        "OU={},{}",
                        escape_ldap_dn_value(&organizational_unit.name),
                        parent_dn
                    ),
                );
            }
        }

        Ok(organizational_unit_dns)
    }
}
