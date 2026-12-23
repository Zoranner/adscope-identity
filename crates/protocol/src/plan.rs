use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

use crate::models::{
    DirectoryBatch, DomainDirectoryConfig, Group, OrganizationalUnit, User, UserStatus,
};

const AD_SYSTEM_ATTRIBUTES: &[&str] = &["objectGUID", "objectSid", "distinguishedName"];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DirectoryOperationKind {
    EnsureOu,
    EnsureUser,
    EnsureUserPlacement,
    EnsureGroup,
    EnsureGroupMembers,
    DisableUser,
    MoveUserToQuarantine,
    RetireUser,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DirectoryOperation {
    pub kind: DirectoryOperationKind,
    pub subject: String,
    pub target: Option<DirectoryOperationTarget>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum DirectoryOperationTarget {
    OrganizationalUnit(OrganizationalUnit),
    User(User),
    UserOrganizationalUnitId(String),
    Group(Group),
    QuarantineDn(String),
    GroupMembers {
        group: Group,
        member_person_ids: Vec<String>,
    },
}

impl DirectoryOperation {
    pub fn new(kind: DirectoryOperationKind, subject: impl Into<String>) -> Self {
        Self {
            kind,
            subject: subject.into(),
            target: None,
        }
    }

    pub fn with_target(mut self, target: DirectoryOperationTarget) -> Self {
        self.target = Some(target);
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DirectoryPlan {
    pub target_revision: u64,
    pub operations: Vec<DirectoryOperation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DirectoryPlanError {
    DuplicateOuId(String),
    CyclicOuHierarchy(String),
}

impl fmt::Display for DirectoryPlanError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateOuId(id) => write!(formatter, "duplicate OU ID: {id}"),
            Self::CyclicOuHierarchy(id) => write!(formatter, "cyclic OU hierarchy at: {id}"),
        }
    }
}

impl std::error::Error for DirectoryPlanError {}

impl DirectoryPlan {
    pub fn from_batch(batch: &DirectoryBatch, domain: &DomainDirectoryConfig) -> Self {
        Self::try_from_batch(batch, domain).expect("valid directory batch")
    }

    pub fn try_from_batch(
        batch: &DirectoryBatch,
        domain: &DomainDirectoryConfig,
    ) -> Result<Self, DirectoryPlanError> {
        let mut operations = Vec::new();

        for ou in ordered_organizational_units(&batch.organizational_units)? {
            operations.push(
                DirectoryOperation::new(DirectoryOperationKind::EnsureOu, ou.id.clone())
                    .with_target(DirectoryOperationTarget::OrganizationalUnit(ou.clone())),
            );
        }

        operations.extend(batch.users.iter().map(|user| {
            DirectoryOperation::new(DirectoryOperationKind::EnsureUser, user.person_id.clone())
                .with_target(DirectoryOperationTarget::User(user.clone()))
        }));
        operations.extend(
            batch
                .users
                .iter()
                .filter(|user| user.status == UserStatus::Active)
                .map(|user| {
                    DirectoryOperation::new(
                        DirectoryOperationKind::EnsureUserPlacement,
                        user.person_id.clone(),
                    )
                    .with_target(
                        DirectoryOperationTarget::UserOrganizationalUnitId(
                            user.organizational_unit_id.clone(),
                        ),
                    )
                }),
        );
        operations.extend(batch.groups.iter().map(|group| {
            DirectoryOperation::new(DirectoryOperationKind::EnsureGroup, group.id.clone())
                .with_target(DirectoryOperationTarget::Group(group.clone()))
        }));
        operations.extend(batch.groups.iter().map(|group| {
            DirectoryOperation::new(DirectoryOperationKind::EnsureGroupMembers, group.id.clone())
                .with_target(DirectoryOperationTarget::GroupMembers {
                    group: group.clone(),
                    member_person_ids: group.member_person_ids.clone(),
                })
        }));

        for user in batch
            .users
            .iter()
            .filter(|user| user.status == UserStatus::Disabled)
        {
            operations.push(DirectoryOperation::new(
                DirectoryOperationKind::DisableUser,
                user.person_id.clone(),
            ));
            operations.push(
                DirectoryOperation::new(
                    DirectoryOperationKind::MoveUserToQuarantine,
                    user.person_id.clone(),
                )
                .with_target(DirectoryOperationTarget::QuarantineDn(
                    domain.quarantine_ou_dn.clone(),
                )),
            );
        }

        let current_user_ids: std::collections::BTreeSet<&str> = batch
            .users
            .iter()
            .map(|user| user.person_id.as_str())
            .collect();
        for deleted_user in batch
            .deleted_users
            .iter()
            .filter(|user| !current_user_ids.contains(user.person_id.as_str()))
        {
            operations.push(
                DirectoryOperation::new(
                    DirectoryOperationKind::RetireUser,
                    deleted_user.person_id.clone(),
                )
                .with_target(DirectoryOperationTarget::QuarantineDn(
                    domain.quarantine_ou_dn.clone(),
                )),
            );
        }

        Ok(Self {
            target_revision: batch.batch_revision,
            operations,
        })
    }
}

fn ordered_organizational_units(
    organizational_units: &[OrganizationalUnit],
) -> Result<Vec<&OrganizationalUnit>, DirectoryPlanError> {
    let mut by_id = BTreeMap::new();

    for ou in organizational_units {
        if by_id.insert(ou.id.as_str(), ou).is_some() {
            return Err(DirectoryPlanError::DuplicateOuId(ou.id.clone()));
        }
    }

    let mut ordered = Vec::new();
    let mut visiting = BTreeMap::new();

    for ou in organizational_units {
        visit_organizational_unit(ou, &by_id, &mut visiting, &mut ordered)?;
    }

    Ok(ordered)
}

fn visit_organizational_unit<'a>(
    ou: &'a OrganizationalUnit,
    by_id: &BTreeMap<&str, &'a OrganizationalUnit>,
    visiting: &mut BTreeMap<&'a str, bool>,
    ordered: &mut Vec<&'a OrganizationalUnit>,
) -> Result<(), DirectoryPlanError> {
    match visiting.get(ou.id.as_str()) {
        Some(true) => return Ok(()),
        Some(false) => return Err(DirectoryPlanError::CyclicOuHierarchy(ou.id.clone())),
        None => {}
    }

    visiting.insert(ou.id.as_str(), false);
    if let Some(parent_id) = &ou.parent_id
        && let Some(parent) = by_id.get(parent_id.as_str())
    {
        visit_organizational_unit(parent, by_id, visiting, ordered)?;
    }
    if matches!(visiting.get(ou.id.as_str()), Some(false)) {
        ordered.push(ou);
        visiting.insert(ou.id.as_str(), true);
    }

    Ok(())
}

pub fn sanitize_user_attributes(
    attributes: BTreeMap<String, String>,
    whitelist: &[&str],
) -> BTreeMap<String, String> {
    attributes
        .into_iter()
        .filter(|(key, _)| whitelist.contains(&key.as_str()))
        .filter(|(key, _)| !AD_SYSTEM_ATTRIBUTES.contains(&key.as_str()))
        .collect()
}
