<script setup lang="ts">
import { Button, Card, Input } from '@stellar/ui'
import { resolveLoginContinue } from '~/utils/oidc'

const {
  loading,
  session,
  authenticated,
  restoreSession,
  login,
  reauthWithPassword,
  reauthWithWebAuthn,
} = useUserApi()
const route = useRoute()

const username = ref('')
const password = ref('')
const reauthPassword = ref('')
const initialized = ref(false)
const authorizationContinue = computed(() => {
  if (!import.meta.client) {
    return null
  }
  return resolveLoginContinue(route.query.continue, window.location.origin)
})
const requiresWebAuthn = computed(() => route.query.acr === 'webauthn')
const forceReauth = computed(() => route.query.reauth === '1')
const needsReauth = computed(
  () =>
    authenticated.value &&
    (forceReauth.value ||
      (requiresWebAuthn.value && session.value?.acr !== 'webauthn')),
)
const canUsePasswordReauth = computed(
  () => needsReauth.value && !requiresWebAuthn.value,
)

function finishNavigation() {
  if (authorizationContinue.value) {
    window.location.assign(authorizationContinue.value)
    return
  }
  return navigateTo('/me', { replace: true })
}

onMounted(async () => {
  await restoreSession()
  initialized.value = true
  if (authenticated.value && !needsReauth.value) {
    await finishNavigation()
  }
})

async function submitLogin() {
  const ok = await login(username.value, password.value)
  if (!ok) {
    return
  }
  password.value = ''
  if (requiresWebAuthn.value) {
    return
  }
  await finishNavigation()
}

async function submitPasswordReauth() {
  if (!reauthPassword.value) {
    return
  }
  const ok = await reauthWithPassword(reauthPassword.value)
  if (!ok) {
    return
  }
  reauthPassword.value = ''
  await finishNavigation()
}

async function submitWebAuthn() {
  const ok = await reauthWithWebAuthn()
  if (!ok) {
    return
  }
  await finishNavigation()
}

async function continueWithoutReauth() {
  if (authorizationContinue.value) {
    window.location.assign(authorizationContinue.value)
    return
  }
  await navigateTo('/me', { replace: true })
}
</script>

<template>
  <UserShell title="Adscope Portal">
    <main class="grid place-items-center p-[var(--spacing-xl)]">
      <div class="w-full max-w-[var(--max-width-md)]">
        <Card v-if="!initialized" title="正在检查登录状态" :hoverable="false">
          <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">请稍候。</p>
        </Card>

        <Card v-else-if="needsReauth" title="确认身份" :hoverable="false">
          <div class="grid gap-[var(--spacing-lg)]">
            <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
              {{ requiresWebAuthn ? '该应用要求使用安全密钥重新验证。' : '请重新验证身份后继续。' }}
            </p>
            <form
              v-if="canUsePasswordReauth"
              class="grid gap-[var(--spacing-md)]"
              @submit.prevent="submitPasswordReauth"
            >
              <Input
                v-model="reauthPassword"
                label="当前密码"
                type="password"
                autocomplete="current-password"
                required
              />
              <Button
                type="submit"
                variant="solid"
                semantic="primary"
                icon="ph:sign-in"
                :disabled="loading || !reauthPassword"
              >
                使用密码验证
              </Button>
            </form>
            <Button
              type="button"
              :variant="requiresWebAuthn ? 'solid' : 'outline'"
              :semantic="requiresWebAuthn ? 'primary' : undefined"
              icon="ph:key"
              :disabled="loading"
              @click="submitWebAuthn"
            >
              使用安全密钥验证
            </Button>
            <Button
              v-if="!requiresWebAuthn"
              type="button"
              variant="text"
              :disabled="loading"
              @click="continueWithoutReauth"
            >
              暂不重新验证，继续
            </Button>
          </div>
        </Card>

        <Card v-else title="用户登录" :hoverable="false">
          <form class="grid gap-[var(--spacing-lg)]" @submit.prevent="submitLogin">
          <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
            使用中心账号登录，查看本人资料、维护联系方式和密码。
          </p>
          <Input v-model="username" label="用户名" autocomplete="username" autofocus required />
          <Input
            v-model="password"
            label="密码"
            type="password"
            autocomplete="current-password"
            required
          />
          <Button
            type="submit"
            variant="solid"
            semantic="primary"
            icon="ph:sign-in"
            :disabled="loading || !username.trim() || !password"
          >
            登录
          </Button>
          </form>
        </Card>
      </div>
    </main>
  </UserShell>
</template>
