<script setup lang="ts">
import { Alert, Button, Drawer, Input, Modal, useNotification } from '@stellar/ui'
import DomainEditor from '~/components/domains/DomainEditor.vue'
import DomainTable from '~/components/domains/DomainTable.vue'
import type { Domain, DomainForm, DomainKeyResponse, DomainUpdateResponse } from '~/types/admin'
import { blankDomainForm } from '~/utils/forms'

const {
  domains,
  domainAttributeDefaults,
  domainsLoading,
  pending,
  adminFetch,
  runAction,
  loadDomains,
  loadSyncDomains,
  resetDomainSyncerKey,
} = useAdminApi()
const notifications = useNotification()
const { confirm } = useConfirm()

const selectedDomainId = ref<string | null>(null)
const drawerOpen = ref(false)
const saving = ref(false)
const resettingKey = ref(false)
const keyModalOpen = ref(false)
const syncerAccessKey = ref('')
const domainForm = reactive<DomainForm>(blankDomainForm())

const busy = computed(() => saving.value || resettingKey.value || pending.value > 0)
const drawerTitle = computed(() => (selectedDomainId.value ? '编辑域' : '新建域'))

watch(keyModalOpen, (open) => {
  if (!open) {
    syncerAccessKey.value = ''
  }
})

function openEditor(domain?: Domain) {
  selectedDomainId.value = domain?.id ?? null
  Object.assign(domainForm, {
    ...blankDomainForm(),
    ...(domain
      ? {
          id: domain.id,
          name: domain.name,
          enabled: domain.enabled,
          mirror_root_dn: domain.mirror_root_dn,
          quarantine_ou_dn: domain.quarantine_ou_dn,
          upn_suffix: domain.upn_suffix,
          employee_id_attribute: domain.employee_id_attribute,
          managed_group_id_attribute: domain.managed_group_id_attribute,
        }
      : {}),
  })
  drawerOpen.value = true
}

function showSyncerAccessKey(key: string) {
  syncerAccessKey.value = key
  keyModalOpen.value = true
}

async function saveDomain() {
  if (saving.value) {
    return
  }
  saving.value = true
  const editingId = selectedDomainId.value
  try {
    await runAction(
      async () => {
        const payload = {
          name: domainForm.name,
          enabled: domainForm.enabled,
          mirror_root_dn: domainForm.mirror_root_dn,
          quarantine_ou_dn: domainForm.quarantine_ou_dn,
          upn_suffix: domainForm.upn_suffix,
          employee_id_attribute: domainForm.employee_id_attribute,
          managed_group_id_attribute: domainForm.managed_group_id_attribute,
        }

        if (editingId) {
          const response = await adminFetch<DomainUpdateResponse>(
            `/api/admin/domains/${encodeURIComponent(editingId)}`,
            { method: 'PATCH', body: JSON.stringify(payload) },
          )
          selectedDomainId.value = response.domain.id
          drawerOpen.value = false
        } else {
          const response = await adminFetch<DomainKeyResponse>('/api/admin/domains', {
            method: 'POST',
            body: JSON.stringify({ id: domainForm.id, ...payload }),
          })
          selectedDomainId.value = response.domain.id
          drawerOpen.value = false
          await nextTick()
          showSyncerAccessKey(response.syncer_key)
        }

        await Promise.all([loadDomains(), loadSyncDomains()])
      },
      { successMessage: editingId ? '域配置已更新' : '域配置已创建' },
    )
  } finally {
    saving.value = false
  }
}

async function resetSyncerKey(domain: Domain) {
  if (resettingKey.value) {
    return
  }

  const confirmed = await confirm({
    title: '重置 Syncer 访问密钥',
    message: `为“${domain.name}”生成新的 Syncer 访问密钥？`,
    description:
      '重置后旧密钥立即失效，该域的 Syncer 需要更新 SYNCER_ACCESS_KEY 后才能继续同步。',
    confirmText: '重置密钥',
    danger: true,
  })
  if (!confirmed) {
    return
  }

  resettingKey.value = true
  try {
    await runAction(
      async () => {
        const response = await resetDomainSyncerKey(domain.id)
        showSyncerAccessKey(response.syncer_key)
        await loadDomains()
      },
      { successMessage: 'Syncer 访问密钥已重置' },
    )
  } finally {
    resettingKey.value = false
  }
}

async function copySyncerAccessKey() {
  if (!syncerAccessKey.value || !import.meta.client || !navigator.clipboard) {
    notifications.error('无法访问剪贴板，请手动复制 Syncer 访问密钥')
    return
  }
  try {
    await navigator.clipboard.writeText(syncerAccessKey.value)
    notifications.success('Syncer 访问密钥已复制')
  } catch {
    notifications.error('复制失败，请手动复制 Syncer 访问密钥')
  }
}

function closeKeyModal() {
  keyModalOpen.value = false
}

async function refreshDomains() {
  await runAction(
    async () => {
      await Promise.all([loadDomains(), loadSyncDomains()])
    },
    { successMessage: '域数据已刷新' },
  )
}
</script>

<template>
  <AdminShell title="域">
    <template #actions>
      <Button icon="ph:arrows-clockwise" @click="refreshDomains">刷新</Button>
      <Button
        variant="solid"
        semantic="primary"
        icon="ph:plus"
        :disabled="busy"
        @click="openEditor()"
      >
        新建
      </Button>
    </template>

    <DomainTable
      :domains="domains"
      :loading="domainsLoading"
      :busy="busy"
      @edit="openEditor"
      @reset-key="resetSyncerKey"
    />

    <Drawer
      v-model:visible="drawerOpen"
      :title="drawerTitle"
      :blocked="saving"
      :disabled="saving"
      size="large"
    >
      <DomainEditor
        v-model="domainForm"
        :editing-id="selectedDomainId"
        :saving="saving"
        :attribute-defaults="domainAttributeDefaults"
        @save="saveDomain"
      />

      <template #footer>
        <Button :disabled="saving" @click="drawerOpen = false">取消</Button>
        <Button
          form="domain-form"
          type="submit"
          variant="solid"
          semantic="primary"
          icon="ph:floppy-disk"
          :disabled="saving"
        >
          保存
        </Button>
      </template>
    </Drawer>

    <Modal
      v-model:visible="keyModalOpen"
      title="新的 Syncer 访问密钥"
      :close-on-overlay="false"
      :close-on-esc="false"
    >
      <div class="grid gap-[var(--spacing-lg)]">
        <Alert semantic="warning" title="Syncer 访问密钥仅显示一次">
          关闭后无法再次查看。请复制后写入该域 Syncer 的 SYNCER_ACCESS_KEY。
        </Alert>
        <Input
          label="SYNCER_ACCESS_KEY"
          :model-value="syncerAccessKey"
          readonly
          spellcheck="false"
        />
        <div class="flex gap-[var(--spacing-sm)]">
          <Button icon="ph:copy" @click="copySyncerAccessKey">复制密钥</Button>
        </div>
      </div>
      <template #footer>
        <Button @click="closeKeyModal">关闭</Button>
      </template>
    </Modal>
  </AdminShell>
</template>
