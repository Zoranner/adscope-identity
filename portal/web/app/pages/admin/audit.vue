<script setup lang="ts">
import { Badge, Button, Card, RadioGroup } from '@stellar/ui'

const { tokenReady, auditEvents, pending, loadAudit, loadOidcAudit, runAction } = useAdminApi()

const source = ref<'core' | 'oidc'>('core')
const sourceOptions = [
  { value: 'core', label: 'Core 管理操作' },
  { value: 'oidc', label: 'OIDC 协议事件' },
]

async function reload() {
  await runAction(async () => {
    if (source.value === 'core') {
      await loadAudit(200)
    } else {
      await loadOidcAudit(200)
    }
  })
}

watch([source, tokenReady], ([, ready]) => {
  if (ready) {
    void reload()
  }
})

function formatTime(timestamp: number): string {
  return new Date(timestamp * 1000).toLocaleString('zh-CN')
}
</script>

<template>
  <AdminShell title="审计" :busy="pending > 0">
    <template #actions>
      <Button icon="ph:arrows-clockwise" @click="reload">刷新</Button>
    </template>

    <Card :hoverable="false">
      <RadioGroup v-model="source" label="审计来源" :options="sourceOptions" />
    </Card>

    <p v-if="auditEvents.length === 0" class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
      暂无审计记录。
    </p>

    <div v-else class="grid gap-[var(--spacing-sm)]">
      <Card v-for="event in auditEvents" :key="event.id" :hoverable="false" :padded="false">
        <div class="grid gap-[var(--spacing-xs)] p-[var(--spacing-md)]">
          <div class="flex flex-wrap items-center justify-between gap-[var(--spacing-sm)]">
            <div class="flex flex-wrap items-center gap-[var(--spacing-sm)]">
              <strong class="text-[var(--text-sm)]">{{ event.action }}</strong>
              <Badge
                :semantic="event.outcome === 'success' ? 'success' : 'error'"
                :text="event.outcome"
              />
              <span v-if="event.reason_code" class="text-[var(--text-xs)] text-[var(--st-text-muted)]">
                {{ event.reason_code }}
              </span>
            </div>
            <span class="text-[var(--text-xs)] text-[var(--st-text-muted)]">
              {{ formatTime(event.occurred_at) }}
            </span>
          </div>
          <p class="m-0 break-all text-[var(--text-xs)] text-[var(--st-text-muted)]">
            <span v-if="event.issuer">issuer: {{ event.issuer }} · </span>
            <span v-if="event.actor_person_id">人员: {{ event.actor_person_id }} · </span>
            <span v-if="event.actor_client_id">客户端: {{ event.actor_client_id }} · </span>
            <span v-if="event.target">对象: {{ event.target }}</span>
          </p>
        </div>
      </Card>
    </div>
  </AdminShell>
</template>
