export interface OidcAuthorizationUser {
  person_id: string
  username: string
  display_name: string
}

export interface OidcAuthorizationContext {
  request_id: string
  client_name: string
  user: OidcAuthorizationUser
  claims: Record<string, unknown>
  scopes: string[]
  csrf_token: string
}
