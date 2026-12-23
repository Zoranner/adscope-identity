import { useNotification } from '@stellar/ui'
import type {
  PasswordChangeResponse,
  SessionState,
  UserContactUpdateResponse,
  UserProfile,
  WebAuthnCredentialSummary,
} from '~/types/user'
import { assertionPayload, registrationPayload, toCreationOptions, toRequestOptions } from '~/utils/webauthn'

const ADMIN_REAUTH_WINDOW_SECONDS = 900

function requestErrorMessage(error: unknown, fallback: string): string {
  return error instanceof Error ? error.message : fallback
}

function responseErrorCode(payload: unknown): string {
  if (
    payload &&
    typeof payload === 'object' &&
    'error' in payload &&
    typeof (payload as { error?: unknown }).error === 'string'
  ) {
    return (payload as { error: string }).error
  }
  return ''
}

function errorMessageFor(status: number, code: string, statusText: string): string {
  if (status === 401) {
    return '登录已失效，请重新登录'
  }
  if (status === 403) {
    return code === 'reauth_required' ? '需要重新进行 WebAuthn 验证' : '请求被拒绝'
  }
  if (status === 409) {
    return '当前账号未登记 WebAuthn 凭据'
  }
  if (status === 429) {
    return '请求过于频繁，请稍后重试'
  }
  return code ? `请求失败（${code}）` : `${status} ${statusText}`
}

export function useUserApi() {
  const notifications = useNotification()
  const session = useState<SessionState | null>('adscope-session', () => null)
  const profile = useState<UserProfile | null>('user-profile', () => null)
  const credentials = useState<WebAuthnCredentialSummary[]>('user-webauthn-credentials', () => [])
  const pending = useState('user-pending', () => 0)
  const authenticated = computed(() => session.value?.authenticated === true)
  const csrfToken = computed(() => session.value?.csrf_token ?? '')
  const loading = computed(() => pending.value > 0)
  const reauthFresh = computed(() => {
    const current = session.value
    if (!current?.authenticated || current.acr !== 'webauthn' || !current.auth_time) {
      return false
    }
    const now = Math.floor(Date.now() / 1000)
    return now >= current.auth_time - 30 && now - current.auth_time <= ADMIN_REAUTH_WINDOW_SECONDS
  })

  function applySession(payload: SessionState) {
    session.value = payload
  }

  function clearSessionData() {
    session.value = null
    profile.value = null
    credentials.value = []
  }

  async function trackRequest<T>(request: () => Promise<T>): Promise<T> {
    pending.value += 1
    try {
      return await request()
    } finally {
      pending.value -= 1
    }
  }

  async function sessionFetch<T>(path: string, init: RequestInit = {}): Promise<T> {
    const method = (init.method ?? 'GET').toUpperCase()
    const stateChanging = !['GET', 'HEAD', 'OPTIONS'].includes(method)
    const headers: Record<string, string> = {
      ...(init.body ? { 'content-type': 'application/json' } : {}),
      ...(stateChanging && csrfToken.value ? { 'x-adscope-csrf-token': csrfToken.value } : {}),
      ...(init.headers as Record<string, string> | undefined),
    }
    return await trackRequest(async () => {
      const response = await fetch(path, {
        ...init,
        credentials: 'same-origin',
        headers,
      })
      if (!response.ok) {
        const payload = await response.json().catch(() => null)
        const code = responseErrorCode(payload)
        if (response.status === 401) {
          clearSessionData()
        }
        throw new Error(errorMessageFor(response.status, code, response.statusText))
      }
      if (response.status === 204) {
        return undefined as T
      }
      return (await response.json()) as T
    })
  }

  async function restoreSession(): Promise<boolean> {
    try {
      const payload = await trackRequest(async () => {
        const response = await fetch('/api/auth/session', { credentials: 'same-origin' })
        if (!response.ok) {
          return null
        }
        return (await response.json()) as SessionState
      })
      if (!payload?.authenticated) {
        clearSessionData()
        return false
      }
      applySession(payload)
      return true
    } catch {
      clearSessionData()
      return false
    }
  }

  async function logout(showMessage = true) {
    try {
      if (authenticated.value) {
        await trackRequest(() =>
          fetch('/api/auth/logout', {
            method: 'POST',
            credentials: 'same-origin',
            headers: csrfToken.value ? { 'x-adscope-csrf-token': csrfToken.value } : {},
          }),
        )
      }
    } catch {
      // 服务端不可达时仍需清理本地登录状态。
    } finally {
      clearSessionData()
      if (showMessage) {
        notifications.success('已退出登录')
      }
    }
  }

  async function login(username: string, password: string): Promise<boolean> {
    const trimmedUsername = username.trim()
    if (!trimmedUsername || !password) {
      notifications.error('请输入用户名和密码')
      return false
    }
    try {
      const payload = await trackRequest(async () => {
        const response = await fetch('/api/auth/login', {
          method: 'POST',
          credentials: 'same-origin',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ username: trimmedUsername, password }),
        })
        if (!response.ok) {
          const body = await response.json().catch(() => null)
          const code = responseErrorCode(body)
          throw new Error(
            response.status === 401
              ? '用户名或密码错误'
              : errorMessageFor(response.status, code, response.statusText),
          )
        }
        return (await response.json()) as SessionState
      })
      applySession(payload)
      const profileLoaded = await loadMe(false)
      if (!profileLoaded) {
        throw new Error('登录成功，但无法读取用户资料')
      }
      notifications.success('已登录')
      return true
    } catch (error) {
      clearSessionData()
      notifications.error(requestErrorMessage(error, '登录失败'))
      return false
    }
  }

  async function loadMe(showError = true): Promise<boolean> {
    try {
      profile.value = await sessionFetch<UserProfile>('/api/me')
      return true
    } catch (error) {
      if (showError) {
        notifications.error(requestErrorMessage(error, '无法读取用户资料'))
      }
      return false
    }
  }

  async function updateContact(email: string | null, mobile: string | null): Promise<boolean> {
    try {
      const response = await sessionFetch<UserContactUpdateResponse>('/api/me/contact', {
        method: 'PATCH',
        body: JSON.stringify({
          email,
          mobile,
          telephone: profile.value?.telephone ?? null,
        }),
      })
      profile.value = response.profile
      notifications.success('联系方式已保存')
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '联系方式保存失败'))
      return false
    }
  }

  async function changePassword(currentPassword: string, newPassword: string): Promise<boolean> {
    if (!currentPassword || !newPassword) {
      notifications.error('请输入当前密码和新密码')
      return false
    }
    try {
      await sessionFetch<PasswordChangeResponse>('/api/me/password', {
        method: 'POST',
        body: JSON.stringify({
          current_password: currentPassword,
          new_password: newPassword,
        }),
      })
      clearSessionData()
      notifications.success('密码已修改，请重新登录')
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '密码修改失败'))
      return false
    }
  }

  async function reauthWithPassword(password: string): Promise<boolean> {
    if (!password) {
      notifications.error('请输入密码')
      return false
    }
    try {
      const payload = await sessionFetch<SessionState>('/api/auth/reauth/password', {
        method: 'POST',
        body: JSON.stringify({ password }),
      })
      applySession(payload)
      notifications.success('身份验证成功')
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '身份验证失败'))
      return false
    }
  }

  async function reauthWithWebAuthn(): Promise<boolean> {
    try {
      if (!import.meta.client || !navigator.credentials) {
        throw new Error('当前浏览器不支持 WebAuthn')
      }
      const options = await sessionFetch<{
        challenge_id: string
        publicKey: Parameters<typeof toRequestOptions>[0]
      }>('/api/auth/reauth/webauthn/options', { method: 'POST' })
      const credential = (await navigator.credentials.get({
        publicKey: toRequestOptions(options.publicKey),
      })) as PublicKeyCredential | null
      if (!credential) {
        throw new Error('未选择安全密钥')
      }
      const payload = await sessionFetch<SessionState>(
        '/api/auth/reauth/webauthn/complete',
        {
          method: 'POST',
          body: JSON.stringify(assertionPayload(options.challenge_id, credential)),
        },
      )
      applySession(payload)
      notifications.success('安全密钥验证成功')
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '安全密钥验证失败'))
      return false
    }
  }

  async function loadWebAuthnCredentials(): Promise<boolean> {
    try {
      const response = await sessionFetch<{ credentials: WebAuthnCredentialSummary[] }>(
        '/api/me/webauthn/credentials',
      )
      credentials.value = response.credentials
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '无法读取安全密钥'))
      return false
    }
  }

  async function registerWebAuthn(name: string): Promise<boolean> {
    try {
      if (!import.meta.client || !navigator.credentials) {
        throw new Error('当前浏览器不支持 WebAuthn')
      }
      const options = await sessionFetch<{
        challenge_id: string
        publicKey: Parameters<typeof toCreationOptions>[0]
      }>('/api/me/webauthn/register/options', { method: 'POST' })
      const credential = (await navigator.credentials.create({
        publicKey: toCreationOptions(options.publicKey),
      })) as PublicKeyCredential | null
      if (!credential) {
        throw new Error('未创建安全密钥')
      }
      await sessionFetch('/api/me/webauthn/register/complete', {
        method: 'POST',
        body: JSON.stringify(registrationPayload(options.challenge_id, credential, name)),
      })
      await loadWebAuthnCredentials()
      notifications.success('安全密钥已添加')
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '添加安全密钥失败'))
      return false
    }
  }

  async function deleteWebAuthnCredential(credentialId: string): Promise<boolean> {
    try {
      await sessionFetch(`/api/me/webauthn/credentials/${encodeURIComponent(credentialId)}`, {
        method: 'DELETE',
      })
      clearSessionData()
      notifications.success('安全密钥已移除，请重新登录')
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '移除安全密钥失败'))
      return false
    }
  }

  async function unlockLogin(username: string, ip?: string): Promise<boolean> {
    const trimmed = username.trim()
    if (!trimmed) {
      notifications.error('请输入用户名')
      return false
    }
    try {
      await sessionFetch('/api/auth/unlock', {
        method: 'POST',
        body: JSON.stringify({ username: trimmed, ...(ip?.trim() ? { ip: ip.trim() } : {}) }),
      })
      notifications.success('已解除登录锁定')
      return true
    } catch (error) {
      notifications.error(requestErrorMessage(error, '解除登录锁定失败'))
      return false
    }
  }

  return {
    session,
    authenticated,
    csrfToken,
    reauthFresh,
    loading,
    profile,
    credentials,
    clearSessionData,
    restoreSession,
    sessionFetch,
    logout,
    login,
    loadMe,
    updateContact,
    changePassword,
    reauthWithPassword,
    reauthWithWebAuthn,
    loadWebAuthnCredentials,
    registerWebAuthn,
    deleteWebAuthnCredential,
    unlockLogin,
  }
}
