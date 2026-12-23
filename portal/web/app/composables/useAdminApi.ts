import { useNotification } from '@stellar/ui'
import type {
  AdminRoleRecord,
  AdminSessionResponse,
  AuditEventRecord,
  Domain,
  DomainAttributeDefaults,
  DomainKeyResponse,
  GroupRecord,
  OrganizationalUnit,
  SyncDomain,
  UserRecord,
} from '~/types/admin'
import { useAdminOidcApi } from './adminApi/oidc'
interface AdminRequestOptions extends RequestInit {
  successMessage?: string
}

function requestErrorMessage(error: unknown, fallback: string): string {
  return error instanceof Error ? error.message : fallback
}

export function useAdminApi() {
  const notifications = useNotification()
  const userApi = useUserApi()
  const pending = useState('admin-pending', () => 0)
  const domains = useState<Domain[]>('admin-domains', () => [])
  const domainAttributeDefaults = useState<DomainAttributeDefaults>(
    'admin-domain-attribute-defaults',
    () => ({ person_id_attribute: '', managed_group_id_attribute: '' }),
  )
  const organizationalUnits = useState<OrganizationalUnit[]>('admin-ous', () => [])
  const users = useState<UserRecord[]>('admin-users', () => [])
  const groups = useState<GroupRecord[]>('admin-groups', () => [])
  const syncDomains = useState<SyncDomain[]>('admin-sync-domains', () => [])
  const roles = useState<AdminRoleRecord[]>('admin-roles', () => [])
  const auditEvents = useState<AuditEventRecord[]>('admin-audit-events', () => [])
  const adminPersonId = useState<string | null>('admin-person-id', () => null)
  const adminSessionLoaded = useState('admin-session-loaded', () => false)
  const ousLoading = useState('admin-ous-loading', () => false)
  const usersLoading = useState('admin-users-loading', () => false)
  const groupsLoading = useState('admin-groups-loading', () => false)
  const domainsLoading = useState('admin-domains-loading', () => false)
  const syncLoading = useState('admin-sync-loading', () => false)
  const oidc = useAdminOidcApi(adminFetch)
  const {
    oauthClients,
    applications,
    issuers,
    signingKeys,
    personRoles,
    clientsLoading,
  } = oidc

  const csrfToken = userApi.csrfToken
  const authenticated = userApi.authenticated
  const tokenReady = computed(
    () => userApi.authenticated.value && userApi.csrfToken.value.length > 0 && adminSessionLoaded.value,
  )
  const canManageDirectory = computed(() =>
    roles.value.some(
      (role) => role.role === 'directory_admin' || role.role === 'identity_platform_admin',
    ),
  )
  const canManageClients = computed(() =>
    roles.value.some(
      (role) => role.role === 'identity_platform_admin' || role.role === 'application_admin',
    ),
  )
  const canManageIdentity = computed(() =>
    roles.value.some((role) => role.role === 'identity_platform_admin'),
  )
  const applicationAdminScopes = computed(() => [
    ...new Set(
      roles.value
        .filter((role) => role.role === 'application_admin' && role.scope_id)
        .map((role) => role.scope_id as string),
    ),
  ])
  const directoryLoading = computed(
    () => ousLoading.value || usersLoading.value || groupsLoading.value,
  )

  function resetData() {
    domains.value = []
    organizationalUnits.value = []
    users.value = []
    groups.value = []
    syncDomains.value = []
    oauthClients.value = []
    applications.value = []
    issuers.value = []
    signingKeys.value = []
    roles.value = []
    personRoles.value = []
    auditEvents.value = []
  }

  function clearSession() {
    adminSessionLoaded.value = false
    adminPersonId.value = null
    resetData()
  }

  async function trackRequest<T>(request: () => Promise<T>): Promise<T> {
    pending.value += 1
    try {
      return await request()
    } finally {
      pending.value -= 1
    }
  }

  async function adminFetch<T>(path: string, init: RequestInit = {}): Promise<T> {
    if (!tokenReady.value) {
      throw new Error('管理会话尚未就绪，请重新验证身份')
    }
    return await trackRequest(() => userApi.sessionFetch<T>(path, init))
  }

  async function runAction(action: () => Promise<void>, options: AdminRequestOptions = {}) {
    try {
      await action()
      if (options.successMessage) {
        notifications.success(options.successMessage)
      }
    } catch (error) {
      notifications.error(requestErrorMessage(error, '请求失败'))
    }
  }

  async function loadAdminSession(): Promise<boolean> {
    try {
      const payload = await userApi.sessionFetch<AdminSessionResponse>('/api/admin/session')
      adminPersonId.value = payload.person_id
      roles.value = payload.roles
      adminSessionLoaded.value = true
      return true
    } catch {
      adminSessionLoaded.value = false
      adminPersonId.value = null
      roles.value = []
      return false
    }
  }

  async function restoreSession(): Promise<boolean> {
    clearSession()
    const restored = await userApi.restoreSession()
    if (!restored) {
      return false
    }
    if (!userApi.reauthFresh.value) {
      return false
    }
    if (!(await loadAdminSession())) {
      return false
    }
    try {
      await loadAll()
    } catch {
      notifications.error('部分管理数据加载失败，可稍后刷新')
    }
    return true
  }

  async function reauthForAdmin(): Promise<boolean> {
    const ok = await userApi.reauthWithWebAuthn()
    if (!ok) {
      return false
    }
    if (!(await loadAdminSession())) {
      return false
    }
    try {
      await loadAll()
    } catch {
      notifications.error('部分管理数据加载失败，可稍后刷新')
    }
    return true
  }

  async function loadDomains() {
    domainsLoading.value = true
    try {
      const response = await adminFetch<{
        domains: Domain[]
        attribute_defaults: DomainAttributeDefaults
      }>('/api/admin/domains')
      domains.value = response.domains
      domainAttributeDefaults.value = response.attribute_defaults
    } finally {
      domainsLoading.value = false
    }
  }

  async function loadOus() {
    ousLoading.value = true
    try {
      const response = await adminFetch<{ organizational_units: OrganizationalUnit[] }>(
        '/api/admin/ous/tree',
      )
      organizationalUnits.value = response.organizational_units
    } finally {
      ousLoading.value = false
    }
  }

  async function loadUsers() {
    usersLoading.value = true
    try {
      const response = await adminFetch<{ users: UserRecord[] }>('/api/admin/users')
      users.value = response.users
    } finally {
      usersLoading.value = false
    }
  }

  async function loadGroups() {
    groupsLoading.value = true
    try {
      const response = await adminFetch<{ groups: GroupRecord[] }>('/api/admin/groups')
      groups.value = response.groups
    } finally {
      groupsLoading.value = false
    }
  }

  async function loadSyncDomains() {
    syncLoading.value = true
    try {
      const response = await adminFetch<{ domains: SyncDomain[] }>('/api/admin/sync/domains')
      syncDomains.value = response.domains
    } finally {
      syncLoading.value = false
    }
  }

  async function loadAudit(limit = 100) {
    const response = await adminFetch<{ events: AuditEventRecord[] }>(
      `/api/admin/audit?limit=${limit}`,
    )
    auditEvents.value = response.events
  }

  async function loadOidcAudit(limit = 100) {
    const response = await adminFetch<{ events: AuditEventRecord[] }>(
      `/api/admin/oidc/audit?limit=${limit}`,
    )
    auditEvents.value = response.events
  }

  async function loadDirectory() {
    await Promise.all([loadOus(), loadUsers(), loadGroups()])
  }

  async function loadAll() {
    if (!canManageDirectory.value) {
      return
    }
    await Promise.all([loadDirectory(), loadDomains(), loadSyncDomains()])
  }

  async function refreshDirectory() {
    await runAction(async () => {
      await Promise.all([loadOus(), loadUsers(), loadGroups(), loadSyncDomains()])
    }, { successMessage: '目录数据已刷新' })
  }

  async function refreshAll() {
    await runAction(
      async () => {
        await loadAll()
      },
      { successMessage: '数据已刷新' },
    )
  }

  async function resetDomainSyncerKey(domainId: string): Promise<DomainKeyResponse> {
    return await adminFetch<DomainKeyResponse>(
      `/api/admin/domains/${encodeURIComponent(domainId)}/syncer-key`,
      { method: 'POST' },
    )
  }

  async function logout() {
    await userApi.logout(false)
    clearSession()
    notifications.success('已退出管理控制台')
    return true
  }

  return {
    ...oidc,
    csrfToken,
    authenticated,
    tokenReady,
    canManageDirectory,
    canManageClients,
    canManageIdentity,
    applicationAdminScopes,
    pending,
    domains,
    domainAttributeDefaults,
    organizationalUnits,
    users,
    groups,
    syncDomains,
    roles,
    auditEvents,
    adminPersonId,
    adminSessionLoaded,
    ousLoading,
    usersLoading,
    groupsLoading,
    domainsLoading,
    syncLoading,
    directoryLoading,
    adminFetch,
    runAction,
    restoreSession,
    loadAdminSession,
    reauthForAdmin,
    loadDomains,
    loadOus,
    loadUsers,
    loadGroups,
    loadSyncDomains,
    loadAudit,
    loadOidcAudit,
    loadDirectory,
    loadAll,
    refreshDirectory,
    refreshAll,
    resetDomainSyncerKey,
    clearSession,
    logout,
  }
}
