export type UserStatus = 'active' | 'disabled'

export type IssuerClientType = 'confidential' | 'public'

export type IssuerScope = 'openid' | 'profile' | 'email' | 'groups' | 'offline_access'

export type TrustLevel = 'standard' | 'trusted'

export interface OidcApplication {
  id: string
  name: string
  created_at: number
}

export interface OAuthClient {
  id: string
  issuer: string
  application_id: string | null
  client_id: string
  name: string
  client_type: IssuerClientType
  redirect_uris: string[]
  post_logout_redirect_uris: string[]
  backchannel_logout_uri: string | null
  allowed_scopes: IssuerScope[]
  allowed_resources: string[]
  allowed_groups: string[]
  allow_refresh: boolean
  can_introspect: boolean
  trust_level: TrustLevel
  trust_version: number
  enabled: boolean
  created_at: number
  updated_at: number
}

export interface CreateOAuthClientRequest {
  issuer: string
  application_id: string | null
  name: string
  client_type: IssuerClientType
  redirect_uris: string[]
  post_logout_redirect_uris: string[]
  backchannel_logout_uri: string | null
  allowed_scopes: IssuerScope[]
  allowed_resources: string[]
  allowed_groups: string[]
  allow_refresh: boolean
  can_introspect: boolean
  trust_level: TrustLevel
  enabled: boolean
}

export interface UpdateOAuthClientRequest {
  name: string
  redirect_uris: string[]
  post_logout_redirect_uris: string[]
  backchannel_logout_uri: string | null
  allowed_scopes: IssuerScope[]
  allowed_resources: string[]
  allowed_groups: string[]
  allow_refresh: boolean
  can_introspect: boolean
  trust_level: TrustLevel
  enabled: boolean
}

export interface OAuthClientCreateResponse {
  client: OAuthClient
  client_secret: string | null
}

export interface OAuthClientUpdateResponse {
  client: OAuthClient
}

export interface OAuthClientSecretResponse {
  client_id: string
  client_secret: string
}

export type AdminRole = 'directory_admin' | 'identity_platform_admin' | 'application_admin'

export interface AdminRoleRecord {
  person_id: string
  role: AdminRole
  scope_id: string | null
}

export interface AdminSessionResponse {
  person_id: string
  roles: AdminRoleRecord[]
  csrf_token: string
}

export interface AuditEventRecord {
  id: string
  occurred_at: number
  issuer: string | null
  actor_person_id: string | null
  actor_client_id: string | null
  action: string
  outcome: string
  reason_code: string | null
  correlation_id: string | null
  target: string | null
  metadata: string | null
}

export interface OidcSigningKey {
  issuer: string
  kid: string
  state: 'pending' | 'active' | 'retiring' | 'retired' | 'revoked'
  public_jwk: Record<string, unknown>
  created_at: number
  activated_at: number | null
  retired_at: number | null
  revoked_at: number | null
}

export interface Domain {
  id: string
  name: string
  enabled: boolean
  mirror_root_dn: string
  quarantine_ou_dn: string
  upn_suffix: string
  person_id_attribute: string
  managed_group_id_attribute: string
  applied_directory_revision: number
  applied_credential_revision: number
}

export interface DomainKeyResponse {
  domain: Domain
  syncer_key: string
}

export interface DomainUpdateResponse {
  domain: Domain
}

/** 域属性字段的后端默认值：表单占位使用，留空时后端按此回填。 */
export interface DomainAttributeDefaults {
  person_id_attribute: string
  managed_group_id_attribute: string
}

export interface OrganizationalUnit {
  id: string
  name: string
  parent_id: string | null
  changed_revision: number
}

export interface UserRecord {
  person_id: string
  username: string
  display_name: string
  surname: string
  given_name: string
  email: string | null
  mobile: string | null
  telephone: string | null
  organizational_unit_id: string
  status: UserStatus
}

export interface GroupRecord {
  id: string
  name: string
  organizational_unit_id: string
  member_person_ids: string[]
  changed_revision: number
}

export interface SyncDomain {
  domain_id: string
  enabled: boolean
  applied_directory_revision: number
  applied_credential_revision: number
  directory_lag: number
  credential_lag: number
}

export interface DomainForm {
  id: string
  name: string
  enabled: boolean
  mirror_root_dn: string
  quarantine_ou_dn: string
  upn_suffix: string
  person_id_attribute: string
  managed_group_id_attribute: string
}

export interface OuForm {
  id: string
  name: string
  parent_id: string
}

export interface UserForm {
  username: string
  display_name: string
  surname: string
  given_name: string
  email: string
  mobile: string
  organizational_unit_id: string
  status: UserStatus
  initial_password: string
}

export interface GroupForm {
  id: string
  name: string
  organizational_unit_id: string
  member_person_ids: string
}

export interface OuTreeItem {
  ou: OrganizationalUnit
  depth: number
}
