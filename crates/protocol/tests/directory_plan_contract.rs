use adscope_protocol::{
    DeletedUser, DirectoryBatch, DirectoryOperationKind, DirectoryOperationTarget, DirectoryPlan,
    DirectoryPlanError, DomainDirectoryConfig, Group, OrganizationalUnit, User, UserStatus,
};

#[test]
fn directory_plan_orders_current_objects_by_ad_dependencies() {
    let batch = DirectoryBatch {
        server_revision: 7,
        batch_revision: 7,
        organizational_units: vec![OrganizationalUnit {
            id: "ou-rd".to_string(),
            name: "研发部".to_string(),
            parent_id: None,
            changed_revision: 7,
        }],
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: vec![User {
            person_id: "person-1001".to_string(),
            username: "zhangsan".to_string(),
            display_name: "张三".to_string(),
            surname: "张".to_string(),
            given_name: "三".to_string(),
            email: Some("zhangsan@example.com".to_string()),
            mobile: Some("13800000000".to_string()),
            telephone: None,
            organizational_unit_id: "ou-rd".to_string(),
            status: UserStatus::Active,
            changed_revision: 7,
        }],
        groups: vec![Group {
            id: "dev".to_string(),
            name: "Developers".to_string(),
            organizational_unit_id: "ou-rd".to_string(),
            member_person_ids: vec!["person-1001".to_string()],
            changed_revision: 7,
        }],
        deleted_users: Vec::new(),
        has_more: false,
    };

    let plan = DirectoryPlan::try_from_batch(&batch, &DomainDirectoryConfig::example()).unwrap();
    let kinds: Vec<_> = plan
        .operations
        .iter()
        .map(|operation| operation.kind)
        .collect();

    assert_eq!(
        kinds,
        vec![
            DirectoryOperationKind::EnsureOu,
            DirectoryOperationKind::EnsureUser,
            DirectoryOperationKind::EnsureUserPlacement,
            DirectoryOperationKind::EnsureGroup,
            DirectoryOperationKind::EnsureGroupMembers,
        ]
    );
    assert_eq!(
        plan.operations[0].target,
        Some(DirectoryOperationTarget::OrganizationalUnit(
            batch.organizational_units[0].clone()
        ))
    );
    assert_eq!(
        plan.operations[1].target,
        Some(DirectoryOperationTarget::User(batch.users[0].clone()))
    );
    assert_eq!(
        plan.operations[2].target,
        Some(DirectoryOperationTarget::UserOrganizationalUnitId(
            "ou-rd".to_string()
        ))
    );
    assert_eq!(
        plan.operations[3].target,
        Some(DirectoryOperationTarget::Group(batch.groups[0].clone()))
    );
    if let Some(DirectoryOperationTarget::Group(group)) = &plan.operations[3].target {
        assert_eq!(group.organizational_unit_id, "ou-rd");
    } else {
        panic!("expected group target");
    }
    assert_eq!(
        plan.operations[4].target,
        Some(DirectoryOperationTarget::GroupMembers {
            group: batch.groups[0].clone(),
            member_person_ids: vec!["person-1001".to_string()]
        })
    );
}

#[test]
fn directory_plan_orders_parent_ou_before_child_ou() {
    let batch = DirectoryBatch {
        server_revision: 8,
        batch_revision: 8,
        organizational_units: vec![
            OrganizationalUnit {
                id: "ou-child".to_string(),
                name: "研发二部".to_string(),
                parent_id: Some("ou-parent".to_string()),
                changed_revision: 8,
            },
            OrganizationalUnit {
                id: "ou-parent".to_string(),
                name: "研发部".to_string(),
                parent_id: None,
                changed_revision: 8,
            },
        ],
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: false,
    };

    let plan = DirectoryPlan::try_from_batch(&batch, &DomainDirectoryConfig::example()).unwrap();
    let subjects: Vec<_> = plan
        .operations
        .iter()
        .map(|operation| operation.subject.as_str())
        .collect();

    assert_eq!(subjects, vec!["ou-parent", "ou-child"]);
    assert_eq!(
        plan.operations[1].target,
        Some(DirectoryOperationTarget::OrganizationalUnit(
            batch.organizational_units[0].clone()
        ))
    );
}

#[test]
fn directory_plan_rejects_duplicate_ou_ids() {
    let batch = DirectoryBatch {
        server_revision: 8,
        batch_revision: 8,
        organizational_units: vec![
            OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "研发部".to_string(),
                parent_id: None,
                changed_revision: 8,
            },
            OrganizationalUnit {
                id: "ou-rd".to_string(),
                name: "研发中心".to_string(),
                parent_id: None,
                changed_revision: 8,
            },
        ],
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: false,
    };

    let error = DirectoryPlan::try_from_batch(&batch, &DomainDirectoryConfig::example())
        .expect_err("duplicate OU IDs must fail planning");

    assert_eq!(
        error,
        DirectoryPlanError::DuplicateOuId("ou-rd".to_string())
    );
}

#[test]
fn directory_plan_rejects_cyclic_ou_hierarchy() {
    let batch = DirectoryBatch {
        server_revision: 8,
        batch_revision: 8,
        organizational_units: vec![
            OrganizationalUnit {
                id: "ou-a".to_string(),
                name: "A".to_string(),
                parent_id: Some("ou-b".to_string()),
                changed_revision: 8,
            },
            OrganizationalUnit {
                id: "ou-b".to_string(),
                name: "B".to_string(),
                parent_id: Some("ou-a".to_string()),
                changed_revision: 8,
            },
        ],
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: false,
    };

    let error = DirectoryPlan::try_from_batch(&batch, &DomainDirectoryConfig::example())
        .expect_err("cyclic OU hierarchy must fail planning");

    assert_eq!(
        error,
        DirectoryPlanError::CyclicOuHierarchy("ou-a".to_string())
    );
}

#[test]
fn disabled_users_are_ensured_then_disabled_and_moved_to_quarantine() {
    let batch = DirectoryBatch {
        server_revision: 9,
        batch_revision: 9,
        organizational_units: Vec::new(),
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: vec![User {
            person_id: "person-1002".to_string(),
            username: "lisi".to_string(),
            display_name: "李四".to_string(),
            surname: "李".to_string(),
            given_name: "四".to_string(),
            email: None,
            mobile: None,
            telephone: None,
            organizational_unit_id: "ou-rd".to_string(),
            status: UserStatus::Disabled,
            changed_revision: 9,
        }],
        groups: Vec::new(),
        deleted_users: Vec::new(),
        has_more: false,
    };

    let config = DomainDirectoryConfig::example();
    let plan = DirectoryPlan::try_from_batch(&batch, &config).unwrap();
    let kinds: Vec<_> = plan
        .operations
        .iter()
        .map(|operation| operation.kind)
        .collect();

    assert_eq!(
        kinds,
        vec![
            DirectoryOperationKind::EnsureUser,
            DirectoryOperationKind::DisableUser,
            DirectoryOperationKind::MoveUserToQuarantine,
        ]
    );
    assert_eq!(
        plan.operations[0].target,
        Some(DirectoryOperationTarget::User(batch.users[0].clone()))
    );
    assert_eq!(
        plan.operations[2].target,
        Some(DirectoryOperationTarget::QuarantineDn(
            config.quarantine_ou_dn
        ))
    );
}

#[test]
fn deleted_users_are_retired_to_quarantine() {
    let batch = DirectoryBatch {
        server_revision: 10,
        batch_revision: 10,
        organizational_units: Vec::new(),
        organizational_unit_dns: std::collections::BTreeMap::new(),
        users: Vec::new(),
        groups: Vec::new(),
        deleted_users: vec![DeletedUser {
            person_id: "person-1003".to_string(),
            changed_revision: 10,
        }],
        has_more: false,
    };

    let config = DomainDirectoryConfig::example();
    let plan = DirectoryPlan::try_from_batch(&batch, &config).unwrap();

    assert_eq!(plan.operations.len(), 1);
    assert_eq!(plan.operations[0].kind, DirectoryOperationKind::RetireUser);
    assert_eq!(plan.operations[0].subject, "person-1003");
    assert_eq!(
        plan.operations[0].target,
        Some(DirectoryOperationTarget::QuarantineDn(
            config.quarantine_ou_dn
        ))
    );
}
