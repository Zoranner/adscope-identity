<script setup lang="ts">
import { Badge, Button, Card, Select, useNotification } from '@stellar/ui'
import type { OidcSigningKey } from '~/types/admin'

const {
  tokenReady,
  issuers,
  signingKeys,
  pending,
  loadIssuers,
  loadSigningKeys,
  rotateSigningKey,
  keyAction,
  runAction,
} = useAdminApi()
const { confirm } = useConfirm()
const notifications = useNotification()

const selectedIssuer = ref('')
const saving = ref(false)

const issuerOptions = computed(() =>
  issuers.value.map((issuer) => ({ value: issuer, label: issuer })),
)
const busy = computed(() => saving.value || pending.value > 0)

watch(selectedIssuer, async (issuer) => {
  if (issuer && tokenReady.value) {
    await runAction(() => loadSigningKeys(issuer))
  }
})

watch(tokenReady, async (ready) => {
  if (!ready) {
    return
  }
  await runAction(async () => {
    await loadIssuers()
    const next =
      selectedIssuer.value && issuers.value.includes(selectedIssuer.value)
        ? selectedIssuer.value
        : (issuers.value[0] ?? '')
    if (next !== selectedIssuer.value) {
      selectedIssuer.value = next
    } else if (next) {
      await loadSigningKeys(next)
    }
  })
}, { immediate: true })

function formatTime(timestamp: number | null): string {
  if (!timestamp) {
    return '-'
  }
  return new Date(timestamp * 1000).toLocaleString('zh-CN')
}

function stateLabel(state: OidcSigningKey['state']): string {
  return {
    pending: '待发布',
    active: '活动',
    retiring: '退役中',
    retired: '已退役',
    revoked: '已撤销',
  }[state]
}

function stateSemantic(
  state: OidcSigningKey['state'],
): 'success' | 'warning' | 'error' | 'info' | undefined {
  return {
    pending: 'info',
    active: 'success',
    retiring: 'warning',
    retired: undefined,
    revoked: 'error',
  }[state] as 'success' | 'warning' | 'error' | 'info' | undefined
}

async function rotateKey() {
  if (!selectedIssuer.value || saving.value) {
    return
  }
  saving.value = true
  try {
    await runAction(async () => {
      await rotateSigningKey(selectedIssuer.value)
    }, { successMessage: '已生成待发布密钥，公钥已加入 JWKS' })
  } finally {
    saving.value = false
  }
}

async function applyKeyAction(key: OidcSigningKey, action: 'activate' | 'retire' | 'revoke') {
  if (!selectedIssuer.value || saving.value) {
    return
  }
  if (action === 'revoke') {
    const confirmed = await confirm({
      title: '紧急撤销签名密钥',
      message: `立即撤销 ${key.kid}？`,
      description: '该密钥签发的 Token 会在自然过期前验证失败；系统会立即启用新密钥。',
      confirmText: '撤销',
      danger: true,
    })
    if (!confirmed) {
      return
    }
  }
  saving.value = true
  try {
    await runAction(async () => {
      await keyAction(selectedIssuer.value, key.kid, action)
    }, {
      successMessage:
        action === 'activate'
          ? '密钥已激活'
          : action === 'retire'
            ? '密钥已退役'
            : '密钥已紧急撤销',
    })
  } catch (error) {
    notifications.error(error instanceof Error ? error.message : '密钥操作失败')
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <AdminShell title="签名密钥" :busy="busy">
    <template #actions>
      <Button
        variant="solid"
        semantic="primary"
        icon="ph:arrows-clockwise"
        :disabled="busy || !selectedIssuer"
        @click="rotateKey"
      >
        轮换（生成待发布密钥）
      </Button>
    </template>

    <Card :hoverable="false">
      <div class="grid gap-[var(--spacing-lg)]">
        <Select
          v-model="selectedIssuer"
          label="Issuer"
          :options="issuerOptions"
          :disabled="busy"
        />
        <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
          新密钥先进入“待发布”并出现在 JWKS，等待缓存时间后才可激活。旧密钥在其余 Token
          超过有效期与缓存时间后退役。紧急撤销会立即使泄露密钥失效。
        </p>
      </div>
    </Card>

    <div v-if="signingKeys.length === 0" class="text-[var(--text-sm)] text-[var(--st-text-muted)]">
      该 issuer 没有可显示的签名密钥。
    </div>

    <div v-else class="grid gap-[var(--spacing-md)]">
      <Card v-for="key in signingKeys" :key="key.kid" :hoverable="false">
        <div class="flex flex-wrap items-start justify-between gap-[var(--spacing-lg)]">
          <div class="grid min-w-0 gap-[var(--spacing-xs)]">
            <div class="flex flex-wrap items-center gap-[var(--spacing-sm)]">
              <span class="break-all font-mono text-[var(--text-sm)]">{{ key.kid }}</span>
              <Badge :semantic="stateSemantic(key.state)" :text="stateLabel(key.state)" />
            </div>
            <p class="m-0 text-[var(--text-xs)] text-[var(--st-text-muted)]">
              创建：{{ formatTime(key.created_at) }} · 激活：{{ formatTime(key.activated_at) }} ·
              退役：{{ formatTime(key.retired_at) }} · 撤销：{{ formatTime(key.revoked_at) }}
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-[var(--spacing-sm)]">
            <Button
              v-if="key.state === 'pending'"
              size="small"
              variant="solid"
              semantic="primary"
              :disabled="busy"
              @click="applyKeyAction(key, 'activate')"
            >
              激活
            </Button>
            <Button
              v-if="key.state === 'retiring'"
              size="small"
              :disabled="busy"
              @click="applyKeyAction(key, 'retire')"
            >
              退役
            </Button>
            <Button
              v-if="key.state !== 'revoked' && key.state !== 'retired'"
              size="small"
              semantic="error"
              :disabled="busy"
              @click="applyKeyAction(key, 'revoke')"
            >
              紧急撤销
            </Button>
          </div>
        </div>
      </Card>
    </div>
  </AdminShell>
</template>
