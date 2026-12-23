import type {
  IssuerClientType,
  IssuerScope,
  OAuthClient,
  TrustLevel,
  UpdateOAuthClientRequest,
} from '~/types/admin'

export type OAuthClientEditorDrawerView = 'editor' | 'secret'

export interface OAuthClientEditorModel {
  issuer: string
  application_id: string
  name: string
  client_type: IssuerClientType
  redirect_uris: string
  post_logout_redirect_uris: string
  backchannel_logout_uri: string
  allowed_scopes: IssuerScope[]
  allowed_resources: string
  allowed_groups: string
  allow_refresh: boolean
  can_introspect: boolean
  trust_level: TrustLevel
  enabled: boolean
}

export function splitOAuthClientLines(value: string): string[] {
  return value
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean)
}

export function blankOAuthClientEditorForm(
  issuer = '',
  applicationId = '',
): OAuthClientEditorModel {
  return {
    issuer,
    application_id: applicationId,
    name: '',
    client_type: 'confidential',
    redirect_uris: '',
    post_logout_redirect_uris: '',
    backchannel_logout_uri: '',
    allowed_scopes: ['openid'],
    allowed_resources: '',
    allowed_groups: '',
    allow_refresh: false,
    can_introspect: false,
    trust_level: 'standard',
    enabled: true,
  }
}

export function oauthClientEditorFormValues(client: OAuthClient): OAuthClientEditorModel {
  return {
    issuer: client.issuer,
    application_id: client.application_id ?? '',
    name: client.name,
    client_type: client.client_type,
    redirect_uris: client.redirect_uris.join('\n'),
    post_logout_redirect_uris: client.post_logout_redirect_uris.join('\n'),
    backchannel_logout_uri: client.backchannel_logout_uri ?? '',
    allowed_scopes: [...client.allowed_scopes],
    allowed_resources: client.allowed_resources.join('\n'),
    allowed_groups: client.allowed_groups.join('\n'),
    allow_refresh: client.allow_refresh,
    can_introspect: client.can_introspect,
    trust_level: client.trust_level,
    enabled: client.enabled,
  }
}

export function oauthClientUpdateRequest(
  form: OAuthClientEditorModel,
): UpdateOAuthClientRequest {
  return {
    name: form.name.trim(),
    redirect_uris: splitOAuthClientLines(form.redirect_uris),
    post_logout_redirect_uris: splitOAuthClientLines(form.post_logout_redirect_uris),
    backchannel_logout_uri: form.backchannel_logout_uri.trim() || null,
    allowed_scopes: [...form.allowed_scopes],
    allowed_resources: splitOAuthClientLines(form.allowed_resources),
    allowed_groups: splitOAuthClientLines(form.allowed_groups),
    allow_refresh: form.allow_refresh,
    can_introspect: form.can_introspect,
    trust_level: form.trust_level,
    enabled: form.enabled,
  }
}
