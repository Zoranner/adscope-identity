use adscope_protocol::{
    CredentialEntry, DirectoryOperation, DirectoryOperationKind, DirectoryOperationTarget, Group,
    OrganizationalUnit, User, UserStatus,
};
use async_trait::async_trait;
use ldap3::{Ldap, LdapConnAsync, LdapConnSettings, Mod};
use std::collections::HashSet;
use std::time::Duration;

use crate::config::{LdapDirectoryConfig, validate_ldap_attribute_name};
use crate::directory::{DirectoryBatchSession, DirectoryClient, DirectoryExecutionContext};

use super::helpers::{
    dn_is_under_parent, dn_rdn, encode_ad_unicode_password, escape_ldap_dn_value, find_group_dn,
    find_user_dn, ldap_attr, managed_group_marker, replace_string, require_group_dn,
    require_user_dn, search_base_exists, user_attrs, user_mods,
};

#[derive(Clone)]
pub struct LdapDirectoryClient {
    config: LdapDirectoryConfig,
    connection_timeout: Duration,
}

pub struct LdapDirectoryBatch {
    client: LdapDirectoryClient,
    ldap: Ldap,
}

impl LdapDirectoryClient {
    pub fn new(config: LdapDirectoryConfig) -> Self {
        Self::with_connection_timeout(config, Duration::from_secs(60))
    }

    pub fn with_connection_timeout(
        config: LdapDirectoryConfig,
        connection_timeout: Duration,
    ) -> Self {
        Self {
            config,
            connection_timeout,
        }
    }

    pub fn config(&self) -> &LdapDirectoryConfig {
        &self.config
    }

    async fn ensure_ou(
        &self,
        ldap: &mut Ldap,
        ou: &OrganizationalUnit,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let dn = context.organizational_unit_dn(&ou.id)?;
        if search_base_exists(ldap, dn, "(objectClass=organizationalUnit)").await? {
            ldap.modify(
                dn,
                vec![
                    replace_string("ou", &ou.name),
                    replace_string("name", &ou.name),
                ],
            )
            .await?
            .success()?;
            return Ok(());
        }

        ldap.add(
            dn,
            vec![
                ldap_attr("objectClass", &["top", "organizationalUnit"]),
                ldap_attr("ou", &[&ou.name]),
                ldap_attr("name", &[&ou.name]),
            ],
        )
        .await?
        .success()?;
        Ok(())
    }

    async fn ensure_user(
        &self,
        ldap: &mut Ldap,
        user: &User,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let user_account_control = match user.status {
            UserStatus::Active => "512",
            UserStatus::Disabled => "514",
        };

        if let Some(dn) = find_user_dn(ldap, context, &user.person_id).await? {
            ldap.modify(
                &dn,
                user_mods(
                    user,
                    &context.domain.person_id_attribute,
                    &context.domain.upn_suffix,
                    user_account_control,
                ),
            )
            .await?
            .success()?;
            return Ok(());
        }

        let ou_dn = context.organizational_unit_dn(&user.organizational_unit_id)?;
        let dn = format!("CN={},{}", escape_ldap_dn_value(&user.username), ou_dn);
        ldap.add(
            &dn,
            user_attrs(
                user,
                &context.domain.person_id_attribute,
                &context.domain.upn_suffix,
                "514",
            ),
        )
        .await?
        .success()?;
        Ok(())
    }

    async fn ensure_user_placement(
        &self,
        ldap: &mut Ldap,
        person_id: &str,
        organizational_unit_id: &str,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let dn = require_user_dn(ldap, context, person_id).await?;
        let target_parent_dn = context.organizational_unit_dn(organizational_unit_id)?;
        if dn_is_under_parent(&dn, target_parent_dn) {
            return Ok(());
        }
        let rdn = dn_rdn(&dn)?;
        ldap.modifydn(&dn, rdn, true, Some(target_parent_dn))
            .await?
            .success()?;
        Ok(())
    }

    async fn ensure_group(
        &self,
        ldap: &mut Ldap,
        group: &Group,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        validate_ldap_attribute_name(&context.domain.managed_group_id_attribute)?;
        if let Some(mut dn) = find_group_dn(ldap, context, &group.id).await? {
            let target_parent_dn = context.organizational_unit_dn(&group.organizational_unit_id)?;
            if !dn_is_under_parent(&dn, target_parent_dn) {
                let rdn = dn_rdn(&dn)?;
                ldap.modifydn(&dn, rdn, true, Some(target_parent_dn))
                    .await?
                    .success()?;
                dn = format!("{rdn},{target_parent_dn}");
            }
            ldap.modify(
                &dn,
                vec![
                    replace_string("sAMAccountName", &group.name),
                    replace_string(
                        &context.domain.managed_group_id_attribute,
                        &managed_group_marker(&group.id),
                    ),
                ],
            )
            .await?
            .success()?;
            return Ok(());
        }

        let dn = format!(
            "CN={},{}",
            escape_ldap_dn_value(&group.name),
            context.organizational_unit_dn(&group.organizational_unit_id)?
        );
        ldap.add(
            &dn,
            vec![
                ldap_attr("objectClass", &["top", "group"]),
                ldap_attr("cn", &[&group.name]),
                ldap_attr("sAMAccountName", &[&group.name]),
                ldap_attr("groupType", &["-2147483646"]),
                ldap_attr(
                    &context.domain.managed_group_id_attribute,
                    &[&managed_group_marker(&group.id)],
                ),
            ],
        )
        .await?
        .success()?;
        Ok(())
    }

    async fn ensure_group_members(
        &self,
        ldap: &mut Ldap,
        group: &Group,
        member_person_ids: &[String],
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let group_dn = require_group_dn(ldap, context, &group.id).await?;
        let mut member_dns = HashSet::new();
        for person_id in member_person_ids {
            member_dns.insert(
                require_user_dn(ldap, context, person_id)
                    .await?
                    .into_bytes(),
            );
        }
        ldap.modify(
            &group_dn,
            vec![Mod::Replace(b"member".to_vec(), member_dns)],
        )
        .await?
        .success()?;
        Ok(())
    }

    async fn disable_user(
        &self,
        ldap: &mut Ldap,
        person_id: &str,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let dn = require_user_dn(ldap, context, person_id).await?;
        ldap.modify(&dn, vec![replace_string("userAccountControl", "514")])
            .await?
            .success()?;
        Ok(())
    }

    async fn move_user_to_quarantine(
        &self,
        ldap: &mut Ldap,
        person_id: &str,
        quarantine_dn: &str,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let dn = require_user_dn(ldap, context, person_id).await?;
        if dn_is_under_parent(&dn, quarantine_dn) {
            return Ok(());
        }
        let rdn = dn_rdn(&dn)?;
        ldap.modifydn(&dn, rdn, true, Some(quarantine_dn))
            .await?
            .success()?;
        Ok(())
    }

    async fn retire_user(
        &self,
        ldap: &mut Ldap,
        person_id: &str,
        quarantine_dn: &str,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let Some(dn) = find_user_dn(ldap, context, person_id).await? else {
            // The user may have been deleted before its first synchronization.
            return Ok(());
        };
        ldap.modify(&dn, vec![replace_string("userAccountControl", "514")])
            .await?
            .success()?;
        if dn_is_under_parent(&dn, quarantine_dn) {
            return Ok(());
        }
        let rdn = dn_rdn(&dn)?;
        ldap.modifydn(&dn, rdn, true, Some(quarantine_dn))
            .await?
            .success()?;
        Ok(())
    }
}

#[async_trait]
impl DirectoryClient for LdapDirectoryClient {
    type Batch = LdapDirectoryBatch;

    async fn open_batch(&self) -> anyhow::Result<Self::Batch> {
        let settings = LdapConnSettings::new().set_conn_timeout(self.connection_timeout);
        let (connection, mut ldap) =
            LdapConnAsync::with_settings(settings, &self.config.url).await?;
        tokio::spawn(async move {
            if let Err(error) = connection.drive().await {
                tracing::warn!(error = %error, "LDAP batch connection failed");
            }
        });
        ldap.sasl_gssapi_bind(&self.config.server_fqdn)
            .await?
            .success()?;
        Ok(LdapDirectoryBatch {
            client: self.clone(),
            ldap,
        })
    }
}

#[async_trait]
impl DirectoryBatchSession for LdapDirectoryBatch {
    async fn apply(
        &mut self,
        operation: &DirectoryOperation,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        match (operation.kind, operation.target.as_ref()) {
            (
                DirectoryOperationKind::EnsureOu,
                Some(DirectoryOperationTarget::OrganizationalUnit(ou)),
            ) => self.client.ensure_ou(&mut self.ldap, ou, context).await,
            (DirectoryOperationKind::EnsureUser, Some(DirectoryOperationTarget::User(user))) => {
                self.client.ensure_user(&mut self.ldap, user, context).await
            }
            (
                DirectoryOperationKind::EnsureUserPlacement,
                Some(DirectoryOperationTarget::UserOrganizationalUnitId(ou_id)),
            ) => {
                self.client
                    .ensure_user_placement(&mut self.ldap, &operation.subject, ou_id, context)
                    .await
            }
            (DirectoryOperationKind::EnsureGroup, Some(DirectoryOperationTarget::Group(group))) => {
                self.client
                    .ensure_group(&mut self.ldap, group, context)
                    .await
            }
            (
                DirectoryOperationKind::EnsureGroupMembers,
                Some(DirectoryOperationTarget::GroupMembers {
                    group,
                    member_person_ids,
                }),
            ) => {
                self.client
                    .ensure_group_members(&mut self.ldap, group, member_person_ids, context)
                    .await
            }
            (DirectoryOperationKind::DisableUser, None) => {
                self.client
                    .disable_user(&mut self.ldap, &operation.subject, context)
                    .await
            }
            (
                DirectoryOperationKind::MoveUserToQuarantine,
                Some(DirectoryOperationTarget::QuarantineDn(quarantine_dn)),
            ) => {
                self.client
                    .move_user_to_quarantine(
                        &mut self.ldap,
                        &operation.subject,
                        quarantine_dn,
                        context,
                    )
                    .await
            }
            (
                DirectoryOperationKind::RetireUser,
                Some(DirectoryOperationTarget::QuarantineDn(quarantine_dn)),
            ) => {
                self.client
                    .retire_user(&mut self.ldap, &operation.subject, quarantine_dn, context)
                    .await
            }
            _ => anyhow::bail!("directory operation target does not match operation kind"),
        }
    }

    async fn set_password(
        &mut self,
        credential: &CredentialEntry,
        context: &DirectoryExecutionContext,
    ) -> anyhow::Result<()> {
        let dn = require_user_dn(&mut self.ldap, context, &credential.person_id).await?;
        self.ldap
            .modify(
                &dn,
                vec![Mod::Replace(
                    b"unicodePwd".to_vec(),
                    HashSet::from([encode_ad_unicode_password(&credential.plaintext_password)]),
                )],
            )
            .await?
            .success()?;
        let user_account_control = match credential.status {
            UserStatus::Active => "512",
            UserStatus::Disabled => "514",
        };
        self.ldap
            .modify(
                &dn,
                vec![replace_string("userAccountControl", user_account_control)],
            )
            .await?
            .success()?;
        Ok(())
    }

    async fn close(mut self) -> anyhow::Result<()> {
        self.ldap.unbind().await?;
        Ok(())
    }
}
