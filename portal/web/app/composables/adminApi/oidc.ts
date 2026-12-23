import type {
  AdminRole,
  AdminRoleRecord,
  CreateOAuthClientRequest,
  OAuthClient,
  OAuthClientCreateResponse,
  OAuthClientSecretResponse,
  OAuthClientUpdateResponse,
  OidcApplication,
  OidcSigningKey,
  UpdateOAuthClientRequest,
} from '~/types/admin'

export function useAdminOidcApi(
  adminFetch: <T>(path: string, init?: RequestInit) => Promise<T>,
) {
  const oauthClients = useState<OAuthClient[]>('admin-oauth-clients', () => [])
  const applications = useState<OidcApplication[]>('admin-oidc-applications', () => [])
  const issuers = useState<string[]>('admin-oidc-issuers', () => [])
  const signingKeys = useState<OidcSigningKey[]>('admin-oidc-signing-keys', () => [])
  const personRoles = useState<AdminRoleRecord[]>('admin-person-roles', () => [])
  const clientsLoading = useState('admin-clients-loading', () => false)

  async function loadOAuthClients(applicationId?: string | null) {
    clientsLoading.value = true
    try {
      const query = applicationId ? `?application_id=${encodeURIComponent(applicationId)}` : ''
      const response = await adminFetch<{ clients: OAuthClient[] }>(
        `/api/admin/oidc/clients${query}`,
      )
      oauthClients.value = response.clients
    } finally {
      clientsLoading.value = false
    }
  }

  async function loadApplications() {
    const response = await adminFetch<{ applications: OidcApplication[] }>(
      '/api/admin/oidc/applications',
    )
    applications.value = response.applications
  }

  async function loadIssuers() {
    const response = await adminFetch<{ issuers: string[] }>('/api/admin/oidc/issuers')
    issuers.value = response.issuers
  }

  async function loadSigningKeys(issuer: string) {
    const response = await adminFetch<{ keys: OidcSigningKey[] }>(
      `/api/admin/oidc/keys?issuer=${encodeURIComponent(issuer)}`,
    )
    signingKeys.value = response.keys
  }

  async function loadRoles(personId: string) {
    const response = await adminFetch<{ roles: AdminRoleRecord[] }>(
      `/api/admin/roles?person_id=${encodeURIComponent(personId)}`,
    )
    personRoles.value = response.roles
  }


  async function createOAuthClient(
    request: CreateOAuthClientRequest,
  ): Promise<OAuthClientCreateResponse> {
    const response = await adminFetch<OAuthClientCreateResponse>('/api/admin/oidc/clients', {
      method: 'POST',
      body: JSON.stringify(request),
    })
    oauthClients.value = [...oauthClients.value, response.client]
    return response
  }

  async function updateOAuthClient(
    id: string,
    request: UpdateOAuthClientRequest,
  ): Promise<OAuthClientUpdateResponse> {
    const response = await adminFetch<OAuthClientUpdateResponse>(
      `/api/admin/oidc/clients/${encodeURIComponent(id)}`,
      {
        method: 'PATCH',
        body: JSON.stringify(request),
      },
    )
    oauthClients.value = oauthClients.value.map((client) =>
      client.id === response.client.id ? response.client : client,
    )
    return response
  }

  async function rotateOAuthClientSecret(id: string): Promise<OAuthClientSecretResponse> {
    return await adminFetch<OAuthClientSecretResponse>(
      `/api/admin/oidc/clients/${encodeURIComponent(id)}/rotate-secret`,
      { method: 'POST' },
    )
  }

  async function retireOAuthClientNextSecret(id: string): Promise<void> {
    await adminFetch<void>(`/api/admin/oidc/clients/${encodeURIComponent(id)}/retire-next-secret`, {
      method: 'POST',
    })
  }

  async function rotateSigningKey(issuer: string): Promise<OidcSigningKey> {
    const response = await adminFetch<{ key: OidcSigningKey }>('/api/admin/oidc/keys/rotate', {
      method: 'POST',
      body: JSON.stringify({ issuer }),
    })
    await loadSigningKeys(issuer)
    return response.key
  }

  async function keyAction(issuer: string, kid: string, action: string): Promise<void> {
    await adminFetch<void>('/api/admin/oidc/keys/action', {
      method: 'POST',
      body: JSON.stringify({ issuer, kid, action }),
    })
    await loadSigningKeys(issuer)
  }

  async function assignRole(personId: string, role: AdminRole, scopeId?: string | null) {
    const response = await adminFetch<AdminRoleRecord>('/api/admin/roles', {
      method: 'POST',
      body: JSON.stringify({
        person_id: personId,
        role,
        ...(scopeId ? { scope_id: scopeId } : {}),
      }),
    })
    personRoles.value = [
      ...personRoles.value.filter(
        (item) =>
          !(
            item.person_id === response.person_id &&
            item.role === response.role &&
            item.scope_id === response.scope_id
          ),
      ),
      response,
    ]
    return response
  }

  async function revokeRole(personId: string, role: AdminRole, scopeId?: string | null) {
    const query = scopeId ? `?scope_id=${encodeURIComponent(scopeId)}` : ''
    await adminFetch<void>(
      `/api/admin/roles/${encodeURIComponent(personId)}/${encodeURIComponent(role)}${query}`,
      { method: 'DELETE' },
    )
    personRoles.value = personRoles.value.filter(
      (item) =>
        !(item.person_id === personId && item.role === role && (item.scope_id ?? null) === (scopeId ?? null)),
    )
  }

  return {
    oauthClients,
    applications,
    issuers,
    signingKeys,
    personRoles,
    clientsLoading,
    loadOAuthClients,
    loadApplications,
    loadIssuers,
    loadSigningKeys,
    loadRoles,
    createOAuthClient,
    updateOAuthClient,
    rotateOAuthClientSecret,
    retireOAuthClientNextSecret,
    rotateSigningKey,
    keyAction,
    assignRole,
    revokeRole,
  }
}
