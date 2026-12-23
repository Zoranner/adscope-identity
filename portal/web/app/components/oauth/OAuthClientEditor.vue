<script setup lang="ts">
import { Button, Checkbox, Input, RadioGroup, Select, Textarea, Toggle } from '@stellar/ui'
import type { IssuerClientType, IssuerScope, OidcApplication, TrustLevel } from '~/types/admin'
import EditorForm from '~/components/shell/EditorForm.vue'

interface OAuthClientEditorModel {
  issuer: string
  application_id: string
  name: string
  client_type: IssuerClientType
  redirect_uris: string
  post_logout_redirect_uris: string
  backchannel_logout_uri: string
  allowed_scopes: IssuerScope[]
  allowed_resources: string
  allowed_groups: string
  allow_refresh: boolean
  can_introspect: boolean
  trust_level: TrustLevel
  enabled: boolean
}

const form = defineModel<OAuthClientEditorModel>({ required: true })

const props = defineProps<{
  editingId: string | null
  editingClientId?: string | null
  issuers: string[]
  applications: OidcApplication[]
  allowUnassignedApplication?: boolean
  saving?: boolean
}>()

defineEmits<{
  save: []
  rotateSecret: []
  retireNextSecret: []
}>()

const clientTypes = [
  { value: 'confidential', label: '机密客户端（有客户端密钥）' },
  { value: 'public', label: '公共客户端（仅 PKCE）' },
]
const trustLevels = [
  { value: 'standard', label: '标准（首次授权需要用户确认）' },
  { value: 'trusted', label: '受信（跳过授权确认页）' },
]
const scopes: Array<{ value: IssuerScope; label: string }> = [
  { value: 'openid', label: 'OpenID（必选）' },
  { value: 'profile', label: '用户资料' },
  { value: 'email', label: '邮箱' },
  { value: 'groups', label: '安全组映射' },
  { value: 'offline_access', label: '离线访问（Refresh Token）' },
]
const issuerOptions = computed(() =>
  props.issuers.map((issuer) => ({ value: issuer, label: issuer })),
)
const applicationOptions = computed(() => [
  ...(props.allowUnassignedApplication === false
    ? []
    : [{ value: '', label: '不归属应用' }]),
  ...props.applications.map((application) => ({
    value: application.id,
    label: application.name,
  })),
])
</script>

<template>
  <EditorForm form-id="oauth-client-form" @submit="$emit('save')">
    <Input
      v-if="editingId"
      :model-value="editingClientId ?? editingId"
      label="Client ID"
      readonly
      spellcheck="false"
    />

    <div class="grid grid-cols-2 gap-[var(--spacing-lg)] max-[720px]:grid-cols-1">
      <Select
        v-model="form.issuer"
        label="Issuer"
        :options="issuerOptions"
        :disabled="!!editingId"
      />
      <Select
        v-model="form.application_id"
        label="所属应用"
        :options="applicationOptions"
        :disabled="!!editingId"
      />
    </div>

    <Input v-model="form.name" label="名称" :maxlength="100" required />

    <RadioGroup
      v-model="form.client_type"
      label="客户端类型"
      :options="clientTypes"
      :disabled="!!editingId"
    />

    <Textarea
      v-model="form.redirect_uris"
      label="Redirect URI"
      placeholder="每行一个完整 URI，必须精确匹配"
      :rows="4"
      spellcheck="false"
      required
    />

    <Textarea
      v-model="form.post_logout_redirect_uris"
      label="退出后回跳地址"
      placeholder="每行一个 HTTPS URI（可选）"
      :rows="3"
      spellcheck="false"
    />

    <Input
      v-model="form.backchannel_logout_uri"
      label="Back-Channel Logout URI"
      placeholder="HTTPS 地址（可选）"
      spellcheck="false"
    />

    <section class="grid gap-[var(--spacing-sm)]">
      <span class="text-[var(--text-sm)] font-medium">允许的 Scope</span>
      <div class="flex flex-wrap items-center gap-[var(--spacing-lg)]">
        <Checkbox
          v-for="scopeOption in scopes"
          :key="scopeOption.value"
          v-model="form.allowed_scopes"
          :value="scopeOption.value"
          :label="scopeOption.label"
          :disabled="scopeOption.value === 'openid' || saving"
        />
      </div>
    </section>

    <div class="grid grid-cols-2 gap-[var(--spacing-lg)] max-[720px]:grid-cols-1">
      <Textarea
        v-model="form.allowed_resources"
        label="允许的资源（audience）"
        placeholder="每行一个资源标识（可选）"
        :rows="3"
        spellcheck="false"
      />
      <Textarea
        v-model="form.allowed_groups"
        label="可声明的组标识"
        placeholder="每行一个稳定组标识（可选）"
        :rows="3"
        spellcheck="false"
      />
    </div>

    <RadioGroup
      v-model="form.trust_level"
      label="信任级别"
      :options="trustLevels"
    />

    <div class="flex flex-wrap items-center gap-[var(--spacing-xl)]">
      <Toggle v-model="form.allow_refresh" label="允许 Refresh Token" :disabled="saving" />
      <Toggle
        v-model="form.can_introspect"
        label="允许调用 Introspection"
        :disabled="saving"
      />
      <Toggle v-model="form.enabled" label="启用客户端" :disabled="saving" />
    </div>

    <section
      v-if="editingId && form.client_type === 'confidential'"
      class="flex flex-wrap items-center gap-[var(--spacing-md)] border-t border-[var(--st-border-divider)] pt-[var(--spacing-md)]"
    >
      <Button
        type="button"
        icon="ph:arrows-clockwise"
        :disabled="saving"
        @click="$emit('rotateSecret')"
      >
        轮换客户端密钥
      </Button>
      <Button
        type="button"
        icon="ph:prohibit"
        :disabled="saving"
        @click="$emit('retireNextSecret')"
      >
        停用待切换密钥
      </Button>
    </section>
  </EditorForm>
</template>
