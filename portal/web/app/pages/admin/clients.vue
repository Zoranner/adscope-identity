<script setup lang="ts">
import { Alert, Button, Card, Drawer, Input, Modal, Select, useNotification } from '@stellar/ui'
import OAuthClientEditor from '~/components/oauth/OAuthClientEditor.vue'
import OAuthClientTable from '~/components/oauth/OAuthClientTable.vue'
import type {
  CreateOAuthClientRequest,
  OAuthClient,
  OAuthClientSecretResponse,
  OAuthClientUpdateResponse,
} from '~/types/admin'
import {
  blankOAuthClientEditorForm,
  oauthClientEditorFormValues,
  oauthClientUpdateRequest,
  splitOAuthClientLines,
  type OAuthClientEditorDrawerView,
  type OAuthClientEditorModel,
} from '~/composables/oauthClientEditor'

type DrawerView = OAuthClientEditorDrawerView

const {
  tokenReady,
  oauthClients,
  applications,
  issuers,
  roles,
  applicationAdminScopes,
  clientsLoading,
  pending,
  createOAuthClient,
  updateOAuthClient,
  rotateOAuthClientSecret,
  retireOAuthClientNextSecret,
  loadOAuthClients,
  loadApplications,
  loadIssuers,
  runAction,
  adminFetch,
} = useAdminApi()
const notifications = useNotification()
const { confirm } = useConfirm()

const drawerOpen = ref(false)
const drawerView = ref<DrawerView>('editor')
const selectedClientId = ref<string | null>(null)
const selectedClientKey = ref<string | null>(null)
const saving = ref(false)
const secret = ref<OAuthClientSecretResponse | null>(null)
const editorForm = reactive<OAuthClientEditorModel>(blankOAuthClientEditorForm())
const applicationModalOpen = ref(false)
const applicationName = ref('')
const applicationSaving = ref(false)

const busy = computed(() => saving.value || pending.value > 0)
const identityAdmin = computed(() =>
  roles.value.some((role) => role.role === 'identity_platform_admin'),
)
const selectedApplicationScope = ref('')
const applicationScopeOptions = computed(() =>
  applicationAdminScopes.value.map((scope) => ({
    value: scope,
    label: `已分配应用 ${scope}`,
  })),
)
const availableApplications = computed(() =>
  identityAdmin.value
    ? applications.value
    : applicationAdminScopes.value.map((scope) => ({
        id: scope,
        name: `已分配应用 ${scope}`,
        created_at: 0,
      })),
)
const drawerTitle = computed(() => {
  if (drawerView.value === 'secret') {
    return '客户端密钥'
  }
  return selectedClientId.value ? '编辑 issuer 客户端' : '新建 issuer 客户端'
})

watch(tokenReady, async (ready) => {
  if (!ready) {
    return
  }
  await runAction(async () => {
    await loadIssuers()
    if (!identityAdmin.value) {
      if (
        !selectedApplicationScope.value ||
        !applicationAdminScopes.value.includes(selectedApplicationScope.value)
      ) {
        selectedApplicationScope.value = applicationAdminScopes.value[0] ?? ''
      }
    }
    await loadOAuthClients(identityAdmin.value ? null : selectedApplicationScope.value || null)
    if (identityAdmin.value) {
      await loadApplications()
    }
  })
}, { immediate: true })

watch(selectedApplicationScope, async (scope) => {
  if (!tokenReady.value || identityAdmin.value) {
    return
  }
  await runAction(() => loadOAuthClients(scope || null))
})

function openEditor(client?: OAuthClient) {
  selectedClientId.value = client?.id ?? null
  selectedClientKey.value = client?.client_id ?? null
  secret.value = null
  drawerView.value = 'editor'
  const defaultIssuer = issuers.value[0] ?? ''
  const defaultApplication = identityAdmin.value ? '' : selectedApplicationScope.value
  Object.assign(
    editorForm,
    client
      ? oauthClientEditorFormValues(client)
      : blankOAuthClientEditorForm(defaultIssuer, defaultApplication),
  )
  drawerOpen.value = true
}

async function saveClient() {
  if (saving.value) {
    return
  }
  if (!editorForm.name.trim()) {
    notifications.error('请输入客户端名称')
    return
  }
  if (!editorForm.issuer) {
    notifications.error('请选择 issuer')
    return
  }
  if (splitOAuthClientLines(editorForm.redirect_uris).length === 0) {
    notifications.error('请至少填写一个 Redirect URI')
    return
  }
  if (!editorForm.allowed_scopes.includes('openid')) {
    notifications.error('必须包含 openid scope')
    return
  }
  if (!identityAdmin.value && !editorForm.application_id) {
    notifications.error('请选择已分配的应用')
    return
  }

  saving.value = true
  const clientId = selectedClientId.value
  try {
    await runAction(
      async () => {
        if (clientId) {
          const response = await updateOAuthClient(
            clientId,
            oauthClientUpdateRequest(editorForm),
          ) as OAuthClientUpdateResponse
          selectedClientKey.value = response.client.client_id
          drawerOpen.value = false
          return
        }
        const createRequest: CreateOAuthClientRequest = {
          ...oauthClientUpdateRequest(editorForm),
          issuer: editorForm.issuer,
          application_id: editorForm.application_id || null,
          client_type: editorForm.client_type,
        }
        const response = await createOAuthClient(createRequest)
        selectedClientId.value = response.client.id
        selectedClientKey.value = response.client.client_id
        if (response.client_secret) {
          secret.value = {
            client_id: response.client.client_id,
            client_secret: response.client_secret,
          }
          drawerView.value = 'secret'
          return
        }
        drawerOpen.value = false
      },
      { successMessage: clientId ? '客户端已更新' : '客户端已创建' },
    )
  } finally {
    saving.value = false
  }
}

async function toggleClient(client: OAuthClient) {
  const enabled = !client.enabled
  saving.value = true
  try {
    await runAction(
      async () => {
        await updateOAuthClient(client.id, {
          name: client.name,
          redirect_uris: [...client.redirect_uris],
          post_logout_redirect_uris: [...client.post_logout_redirect_uris],
          backchannel_logout_uri: client.backchannel_logout_uri,
          allowed_scopes: [...client.allowed_scopes],
          allowed_resources: [...client.allowed_resources],
          allowed_groups: [...client.allowed_groups],
          allow_refresh: client.allow_refresh,
          can_introspect: client.can_introspect,
          trust_level: client.trust_level,
          enabled,
        })
      },
      { successMessage: enabled ? '客户端已启用' : '客户端已停用' },
    )
  } finally {
    saving.value = false
  }
}

async function rotateSecret() {
  const clientId = selectedClientId.value
  if (!clientId) {
    return
  }
  const confirmed = await confirm({
    title: '轮换客户端密钥',
    message: `为“${editorForm.name}”签发新的客户端密钥？`,
    description: '当前密钥会保留为 next 状态用于平滑切换，直到你停用旧密钥。',
    confirmText: '轮换',
    danger: true,
  })
  if (!confirmed) {
    return
  }
  saving.value = true
  try {
    await runAction(async () => {
      const response = await rotateOAuthClientSecret(clientId)
      secret.value = response
      selectedClientKey.value = response.client_id
      drawerView.value = 'secret'
    })
  } finally {
    saving.value = false
  }
}

async function retireNextSecret() {
  const clientId = selectedClientId.value
  if (!clientId) {
    return
  }
  const confirmed = await confirm({
    title: '停用待切换密钥',
    message: '停用旧密钥后，仅当前密钥有效。',
    confirmText: '停用',
    danger: true,
  })
  if (!confirmed) {
    return
  }
  saving.value = true
  try {
    await runAction(async () => {
      await retireOAuthClientNextSecret(clientId)
    }, { successMessage: '旧密钥已停用' })
  } finally {
    saving.value = false
  }
}

async function copySecret() {
  const value = secret.value?.client_secret
  if (!value || !import.meta.client || !navigator.clipboard) {
    notifications.error('无法访问剪贴板，请手动复制客户端密钥')
    return
  }
  try {
    await navigator.clipboard.writeText(value)
    notifications.success('客户端密钥已复制')
  } catch {
    notifications.error('复制失败，请手动复制客户端密钥')
  }
}

async function refreshClients() {
  await runAction(
    async () => {
      await loadIssuers()
      await loadOAuthClients(identityAdmin.value ? null : selectedApplicationScope.value || null)
      if (identityAdmin.value) {
        await loadApplications()
      }
    },
    { successMessage: '接入配置已刷新' },
  )
}

function openApplicationModal() {
  applicationName.value = ''
  applicationModalOpen.value = true
}

async function createApplication() {
  const name = applicationName.value.trim()
  if (!name || saving.value) {
    return
  }
  saving.value = true
  try {
    await runAction(async () => {
      await adminFetch('/api/admin/oidc/applications', {
        method: 'POST',
        body: JSON.stringify({ name }),
      })
      await loadApplications()
      applicationModalOpen.value = false
    }, { successMessage: '应用已创建' })
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <AdminShell title="应用接入">
    <template #actions>
      <Button icon="ph:arrows-clockwise" @click="refreshClients">刷新</Button>
      <Button
        v-if="identityAdmin"
        icon="ph:app-window"
        :disabled="busy"
        @click="openApplicationModal"
      >
        新建应用
      </Button>
      <Button
        variant="solid"
        semantic="primary"
        icon="ph:plus"
        :disabled="busy"
        @click="openEditor()"
      >
        新建客户端
      </Button>
    </template>

    <OAuthClientTable
      :clients="oauthClients"
      :loading="clientsLoading"
      :busy="busy"
      @edit="openEditor"
      @toggle="toggleClient"
    />

    <Card
      v-if="!identityAdmin && applicationScopeOptions.length > 0"
      :hoverable="false"
    >
      <Select
        v-model="selectedApplicationScope"
        label="管理范围"
        :options="applicationScopeOptions"
        :disabled="busy"
      />
    </Card>

    <Drawer
      v-model:visible="drawerOpen"
      :title="drawerTitle"
      :blocked="saving"
      :disabled="saving"
      size="large"
    >
      <div v-if="drawerView === 'secret' && secret" class="grid gap-[var(--spacing-lg)]">
        <Alert semantic="warning" title="客户端密钥仅显示一次">
          关闭后无法再次查看，需要重新生成密钥。
        </Alert>
        <Input label="Client ID" :model-value="secret.client_id" readonly spellcheck="false" />
        <Input label="Client Secret" :model-value="secret.client_secret" readonly spellcheck="false" />
        <div class="flex gap-[var(--spacing-sm)]">
          <Button icon="ph:copy" @click="copySecret">复制密钥</Button>
        </div>
      </div>

      <OAuthClientEditor
        v-else
        v-model="editorForm"
        :editing-id="selectedClientId"
        :editing-client-id="selectedClientKey"
        :issuers="issuers"
        :applications="availableApplications"
        :allow-unassigned-application="identityAdmin"
        :saving="saving"
        @save="saveClient"
        @rotate-secret="rotateSecret"
        @retire-next-secret="retireNextSecret"
      />

      <template #footer>
        <Button :disabled="saving" @click="drawerOpen = false">
          {{ drawerView === 'secret' ? '关闭' : '取消' }}
        </Button>
        <Button
          v-if="drawerView === 'editor'"
          form="oauth-client-form"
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
      v-model:visible="applicationModalOpen"
      title="新建应用"
      :blocked="saving"
      :disabled="saving"
    >
      <form id="application-form" class="grid gap-[var(--spacing-lg)]" @submit.prevent="createApplication">
        <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
          同一个应用可以分别在多个 issuer 下登记客户端，各自拥有独立回调、范围和密钥。
        </p>
        <Input v-model="applicationName" label="应用名称" :maxlength="100" required />
      </form>
      <template #footer>
        <Button :disabled="saving" @click="applicationModalOpen = false">取消</Button>
        <Button
          form="application-form"
          type="submit"
          variant="solid"
          semantic="primary"
          :disabled="saving"
        >
          创建
        </Button>
      </template>
    </Modal>
  </AdminShell>
</template>
