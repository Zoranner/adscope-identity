use adscope_protocol::User;
use ldap3::{Ldap, Mod, Scope, SearchEntry};
use std::collections::HashSet;

use crate::config::validate_ldap_attribute_name;
use crate::directory::DirectoryExecutionContext;

pub(super) async fn search_base_exists(
    ldap: &mut Ldap,
    dn: &str,
    filter: &str,
) -> anyhow::Result<bool> {
    let (entries, _) = ldap
        .search(dn, Scope::Base, filter, vec!["distinguishedName"])
        .await?
        .success()?;
    Ok(!entries.is_empty())
}

pub(super) async fn find_user_dn(
    ldap: &mut Ldap,
    context: &DirectoryExecutionContext,
    person_id: &str,
) -> anyhow::Result<Option<String>> {
    validate_ldap_attribute_name(&context.domain.person_id_attribute)?;
    let filter = format!(
        "(&(objectClass=user)({}={}))",
        context.domain.person_id_attribute,
        escape_ldap_filter_value(person_id)
    );
    search_managed_dn(ldap, context, &filter).await
}

pub(super) async fn require_user_dn(
    ldap: &mut Ldap,
    context: &DirectoryExecutionContext,
    person_id: &str,
) -> anyhow::Result<String> {
    find_user_dn(ldap, context, person_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("managed AD user not found for person {person_id}"))
}

pub(super) async fn find_group_dn(
    ldap: &mut Ldap,
    context: &DirectoryExecutionContext,
    group_id: &str,
) -> anyhow::Result<Option<String>> {
    validate_ldap_attribute_name(&context.domain.managed_group_id_attribute)?;
    let filter = format!(
        "(&(objectClass=group)({}={}))",
        context.domain.managed_group_id_attribute,
        escape_ldap_filter_value(&managed_group_marker(group_id))
    );
    search_managed_dn(ldap, context, &filter).await
}

pub(super) async fn require_group_dn(
    ldap: &mut Ldap,
    context: &DirectoryExecutionContext,
    group_id: &str,
) -> anyhow::Result<String> {
    find_group_dn(ldap, context, group_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("managed AD group not found: {group_id}"))
}

async fn search_managed_dn(
    ldap: &mut Ldap,
    context: &DirectoryExecutionContext,
    filter: &str,
) -> anyhow::Result<Option<String>> {
    let mut matched_dn = None;
    for base in managed_search_bases(context) {
        let (entries, _) = ldap
            .search(&base, Scope::Subtree, filter, vec!["distinguishedName"])
            .await?
            .success()?;
        for entry in entries {
            let dn = SearchEntry::construct(entry).dn;
            if matched_dn.is_some() {
                anyhow::bail!("managed AD search returned more than one object for {filter}");
            }
            matched_dn = Some(dn);
        }
    }
    Ok(matched_dn)
}

fn managed_search_bases(context: &DirectoryExecutionContext) -> Vec<String> {
    if context.domain.quarantine_ou_dn == context.domain.mirror_root_dn {
        vec![context.domain.mirror_root_dn.clone()]
    } else {
        vec![
            context.domain.mirror_root_dn.clone(),
            context.domain.quarantine_ou_dn.clone(),
        ]
    }
}

pub(super) fn managed_group_marker(group_id: &str) -> String {
    format!("adscope:group:{group_id}")
}

pub(super) fn user_attrs(
    user: &User,
    person_id_attribute: &str,
    upn_suffix: &str,
    user_account_control: &str,
) -> Vec<(Vec<u8>, HashSet<Vec<u8>>)> {
    let mut attrs = vec![
        ldap_attr(
            "objectClass",
            &["top", "person", "organizationalPerson", "user"],
        ),
        ldap_attr("cn", &[&user.username]),
        ldap_attr("sn", &[&user.surname]),
        ldap_attr("displayName", &[&user.display_name]),
        ldap_attr("sAMAccountName", &[&user.username]),
        ldap_attr(
            "userPrincipalName",
            &[&format!("{}@{}", user.username, upn_suffix)],
        ),
        ldap_attr(person_id_attribute, &[&user.person_id]),
        ldap_attr("userAccountControl", &[user_account_control]),
    ];
    push_optional_attr(&mut attrs, "mail", user.email.as_deref());
    push_optional_attr(
        &mut attrs,
        "givenName",
        (!user.given_name.is_empty()).then_some(user.given_name.as_str()),
    );
    push_optional_attr(&mut attrs, "mobile", user.mobile.as_deref());
    push_optional_attr(&mut attrs, "telephoneNumber", user.telephone.as_deref());
    attrs
}

pub(super) fn user_mods(
    user: &User,
    person_id_attribute: &str,
    upn_suffix: &str,
    user_account_control: &str,
) -> Vec<Mod<Vec<u8>>> {
    vec![
        replace_string("sn", &user.surname),
        replace_optional(
            "givenName",
            (!user.given_name.is_empty()).then_some(user.given_name.as_str()),
        ),
        replace_string("displayName", &user.display_name),
        replace_string("sAMAccountName", &user.username),
        replace_string(
            "userPrincipalName",
            &format!("{}@{}", user.username, upn_suffix),
        ),
        replace_string(person_id_attribute, &user.person_id),
        replace_string("userAccountControl", user_account_control),
        replace_optional("mail", user.email.as_deref()),
        replace_optional("mobile", user.mobile.as_deref()),
        replace_optional("telephoneNumber", user.telephone.as_deref()),
    ]
}

pub(super) fn ldap_attr(name: &str, values: &[&str]) -> (Vec<u8>, HashSet<Vec<u8>>) {
    (
        name.as_bytes().to_vec(),
        values
            .iter()
            .map(|value| value.as_bytes().to_vec())
            .collect(),
    )
}

fn push_optional_attr(
    attrs: &mut Vec<(Vec<u8>, HashSet<Vec<u8>>)>,
    name: &str,
    value: Option<&str>,
) {
    if let Some(value) = value {
        attrs.push(ldap_attr(name, &[value]));
    }
}

pub(super) fn replace_string(name: &str, value: &str) -> Mod<Vec<u8>> {
    Mod::Replace(
        name.as_bytes().to_vec(),
        HashSet::from([value.as_bytes().to_vec()]),
    )
}

fn replace_optional(name: &str, value: Option<&str>) -> Mod<Vec<u8>> {
    Mod::Replace(
        name.as_bytes().to_vec(),
        value
            .map(|value| HashSet::from([value.as_bytes().to_vec()]))
            .unwrap_or_default(),
    )
}

pub(super) fn dn_is_under_parent(dn: &str, parent_dn: &str) -> bool {
    dn.len() > parent_dn.len()
        && dn.ends_with(parent_dn)
        && dn.as_bytes().get(dn.len() - parent_dn.len() - 1).copied() == Some(b',')
}

pub(super) fn dn_rdn(dn: &str) -> anyhow::Result<&str> {
    let mut escaped = false;
    for (index, character) in dn.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if character == ',' {
            return Ok(&dn[..index]);
        }
    }
    anyhow::bail!("DN has no parent component: {dn}")
}

pub fn escape_ldap_filter_value(value: &str) -> String {
    let mut escaped = String::new();
    for character in value.chars() {
        match character {
            '*' => escaped.push_str(r"\2a"),
            '(' => escaped.push_str(r"\28"),
            ')' => escaped.push_str(r"\29"),
            '\\' => escaped.push_str(r"\5c"),
            '\0' => escaped.push_str(r"\00"),
            _ => escaped.push(character),
        }
    }
    escaped
}

pub fn escape_ldap_dn_value(value: &str) -> String {
    let mut escaped = String::new();
    let mut chars = value.char_indices().peekable();

    while let Some((index, character)) = chars.next() {
        let is_first = index == 0;
        let is_last = chars.peek().is_none();
        if (is_first && (character == ' ' || character == '#'))
            || (is_last && character == ' ')
            || matches!(character, ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=')
        {
            escaped.push('\\');
        }
        escaped.push(character);
    }

    escaped
}

pub fn encode_ad_unicode_password(password: &str) -> Vec<u8> {
    format!("\"{password}\"")
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect()
}
