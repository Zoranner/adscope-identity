<script setup lang="ts">
import { Badge, Button, Card, Input, Select, useNotification } from '@stellar/ui'
import type { AdminRole, AdminRoleRecord } from '~/types/admin'

const {
  tokenReady,
  users,
  personRoles,
  pending,
  loadUsers,
  loadRoles,
  assignRole,
  revokeRole,
  runAction,
} = useAdminApi()
const { unlockLogin } = useUserApi()
const notifications = useNotification()

const selectedPersonId = ref('')
const roleDraft = ref<AdminRole>('directory_admin')
const scopeDraft = ref('')
const unlockUsername = ref('')
const unlockIp = ref('')
const saving = ref(false)

const busy = computed(() => saving.value || pending.value > 0)
const userOptions = computed(() =>
  users.value.map((user) => ({
    value: user.person_id,
    label: `${user.display_name}（${user.username} / ${user.person_id}）`,
  })),
)
const roleOptions = [
  { value: 'directory_admin', label: '目录管理员' },
  { value: 'identity_platform_admin', label: '身份平台管理员' },
  { value: 'application_admin', label: '应用管理员' },
]

function roleLabel(role: AdminRole): string {
  return {
    directory_admin: '目录管理员',
    identity_platform_admin: '身份平台管理员',
    application_admin: '应用管理员',
  }[role]
}

watch(selectedPersonId, async (personId) => {
  if (personId && tokenReady.value) {
    await runAction(() => loadRoles(personId))
  }
})

watch(tokenReady, async (ready) => {
  if (!ready) {
    return
  }
  await runAction(async () => {
    await loadUsers()
    const next =
      selectedPersonId.value && users.value.some((user) => user.person_id === selectedPersonId.value)
        ? selectedPersonId.value
        : (users.value[0]?.person_id ?? '')
    if (next !== selectedPersonId.value) {
      selectedPersonId.value = next
    } else if (next) {
      await loadRoles(next)
    }
  })
}, { immediate: true })

async function addRole() {
  if (!selectedPersonId.value || saving.value) {
    return
  }
  if (roleDraft.value === 'application_admin' && !scopeDraft.value.trim()) {
    notifications.error('应用管理员必须填写应用 ID')
    return
  }
  saving.value = true
  try {
    await runAction(async () => {
      await assignRole(
        selectedPersonId.value,
        roleDraft.value,
        roleDraft.value === 'application_admin' ? scopeDraft.value.trim() : null,
      )
      scopeDraft.value = ''
    }, { successMessage: '角色已分配' })
  } finally {
    saving.value = false
  }
}

async function removeRole(record: AdminRoleRecord) {
  saving.value = true
  try {
    await runAction(
      () => revokeRole(record.person_id, record.role, record.scope_id),
      { successMessage: '角色已撤销' },
    )
  } finally {
    saving.value = false
  }
}

async function unlock() {
  saving.value = true
  try {
    await unlockLogin(unlockUsername.value, unlockIp.value || undefined)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <AdminShell title="管理员角色" :busy="busy">
    <div class="grid gap-[var(--spacing-lg)] xl:grid-cols-2">
      <Card title="角色分配" :hoverable="false">
        <div class="grid gap-[var(--spacing-lg)]">
          <Select
            v-model="selectedPersonId"
            label="人员"
            :options="userOptions"
            :disabled="busy || userOptions.length === 0"
          />
          <div class="grid gap-[var(--spacing-md)] sm:grid-cols-2">
            <Select v-model="roleDraft" label="角色" :options="roleOptions" :disabled="busy" />
            <Input
              v-if="roleDraft === 'application_admin'"
              v-model="scopeDraft"
              label="应用 ID"
              placeholder="应用记录 ID"
              :disabled="busy"
            />
          </div>
          <div>
            <Button
              variant="solid"
              semantic="primary"
              icon="ph:user-plus"
              :disabled="busy || !selectedPersonId"
              @click="addRole"
            >
              分配角色
            </Button>
          </div>

          <div class="grid gap-[var(--spacing-sm)] border-t border-[var(--st-border-divider)] pt-[var(--spacing-md)]">
            <p class="m-0 text-[var(--text-sm)] font-medium">当前人员角色</p>
            <p
              v-if="personRoles.length === 0"
              class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]"
            >
              尚未分配管理角色。
            </p>
            <div
              v-for="record in personRoles"
              :key="`${record.person_id}:${record.role}:${record.scope_id ?? ''}`"
              class="flex flex-wrap items-center justify-between gap-[var(--spacing-sm)]"
            >
              <div class="flex flex-wrap items-center gap-[var(--spacing-sm)]">
                <Badge :text="roleLabel(record.role)" semantic="info" />
                <span
                  v-if="record.scope_id"
                  class="font-mono text-[var(--text-xs)] text-[var(--st-text-muted)]"
                >
                  {{ record.scope_id }}
                </span>
              </div>
              <Button
                size="small"
                semantic="error"
                :disabled="busy"
                @click="removeRole(record)"
              >
                撤销
              </Button>
            </div>
          </div>
        </div>
      </Card>

      <Card title="解除登录锁定" :hoverable="false">
        <div class="grid gap-[var(--spacing-lg)]">
          <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
            清除指定用户名在当前 issuer 下的连续失败计数和锁定。
          </p>
          <Input v-model="unlockUsername" label="用户名" autocomplete="off" :disabled="busy" />
          <Input
            v-model="unlockIp"
            label="来源 IP（可选）"
            placeholder="同时清除该 IP 的失败计数"
            autocomplete="off"
            :disabled="busy"
          />
          <div>
            <Button
              icon="ph:lock-open"
              :disabled="busy || !unlockUsername.trim()"
              @click="unlock"
            >
              解除锁定
            </Button>
          </div>
        </div>
      </Card>
    </div>
  </AdminShell>
</template>
