<script setup lang="ts">
import {
  Avatar,
  Button,
  Card,
  DropdownMenu,
  Icon,
  MenuItem,
  NavBar,
  Spinner,
} from '@stellar/ui'
import PageHeader from '~/components/shell/PageHeader.vue'

const props = defineProps<{
  busy?: boolean
  title?: string
}>()

const route = useRoute()
const slots = useSlots()
const { theme, toggleTheme } = useTheme()
const userApi = useUserApi()
const {
  tokenReady,
  canManageDirectory,
  canManageClients,
  canManageIdentity,
  pending,
  restoreSession,
  reauthForAdmin,
  logout,
} = useAdminApi()
const restoring = ref(true)
const reauthing = ref(false)

const allNavigationItems = [
  { to: '/admin/directory', label: '目录', icon: 'ph:folders', permission: 'directory' },
  { to: '/admin/domains', label: '域', icon: 'ph:buildings', permission: 'directory' },
  { to: '/admin/clients', label: '应用接入', icon: 'ph:key', permission: 'clients' },
  { to: '/admin/keys', label: '签名密钥', icon: 'ph:lock-key', permission: 'identity' },
  { to: '/admin/roles', label: '角色', icon: 'ph:users-three', permission: 'identity' },
  { to: '/admin/audit', label: '审计', icon: 'ph:list-checks', permission: 'identity' },
]
const navigationItems = computed(() =>
  allNavigationItems.filter((item) => {
    if (item.permission === 'directory') {
      return canManageDirectory.value
    }
    if (item.permission === 'clients') {
      return canManageClients.value
    }
    return canManageIdentity.value
  }),
)

const shellBusy = computed(() => props.busy === true || pending.value > 0 || reauthing.value)
const themeLabel = computed(() => (theme.value === 'dark' ? '切换为浅色主题' : '切换为深色主题'))
const showPageHeader = computed(() => Boolean(props.title) || Boolean(slots['actions']))
const navigationBarItems = computed(() =>
  navigationItems.value.map((item) => ({
    label: item.label,
    icon: item.icon,
    active: isActive(item.to),
    disabled: shellBusy.value,
  })),
)
const adminLabel = computed(
  () => userApi.profile.value?.display_name || userApi.profile.value?.username || '管理员',
)

function trimmedPath(path: string): string {
  return path.replace(/\/+$/, '') || '/'
}

function isActive(to: string): boolean {
  const current = trimmedPath(route.path)
  const target = trimmedPath(to)
  return current === target || current.startsWith(`${target}/`)
}

function routeAllowed(path: string): boolean {
  const current = trimmedPath(path)
  return navigationItems.value.some((item) => {
    const target = trimmedPath(item.to)
    return current === target || current.startsWith(`${target}/`)
  })
}

function onNavigationClick(item: { label: string }) {
  const target = navigationItems.value.find((navigation) => navigation.label === item.label)
  if (!target || shellBusy.value) {
    return
  }
  void navigateTo(target.to)
}

onMounted(async () => {
  let restored = false
  try {
    restored = await restoreSession()
  } finally {
    restoring.value = false
  }
  if (restored) {
    if (!routeAllowed(route.path)) {
      const fallback = navigationItems.value[0]?.to ?? '/me'
      await navigateTo(fallback, { replace: true })
    }
    return
  }
  if (!userApi.authenticated.value) {
    await navigateTo(
      { path: '/login', query: { continue: route.fullPath } },
      { replace: true },
    )
  }
})

async function verifyWebAuthn() {
  reauthing.value = true
  try {
    await reauthForAdmin()
  } finally {
    reauthing.value = false
  }
}

function handleExitFromMenu(close: () => void) {
  close()
  void exitSession()
}

async function exitSession() {
  await logout()
  await navigateTo('/login', { replace: true })
}

</script>

<template>
  <main
    v-if="restoring"
    class="grid min-h-screen place-items-center p-[var(--spacing-xl)]"
  >
    <Spinner centered vertical size="lg" text="正在恢复管理会话" semantic="primary" />
  </main>

  <main
    v-else-if="!tokenReady"
    class="grid min-h-screen place-items-center p-[var(--spacing-xl)]"
  >
    <div class="w-full max-w-[var(--max-width-md)]">
      <Card title="管理入口需要重新验证" :hoverable="false">
        <div class="grid gap-[var(--spacing-lg)]">
          <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
            管理操作要求最近 15 分钟内完成 WebAuthn 验证。请在“我的账号”登记安全密钥后继续。
          </p>
          <Button
            variant="solid"
            semantic="primary"
            icon="ph:key"
            :disabled="reauthing"
            @click="verifyWebAuthn"
          >
            {{ reauthing ? '正在验证…' : '使用安全密钥验证' }}
          </Button>
          <Button variant="text" icon="ph:sign-out" :disabled="reauthing" @click="exitSession">
            退出登录
          </Button>
        </div>
      </Card>
    </div>
  </main>

  <div v-else class="flex h-dvh min-h-0 flex-col">
    <NavBar
      title="Adscope Portal"
      variant="solid"
      :items="navigationBarItems"
      @item-click="onNavigationClick"
    >
      <template #actions>
        <Button
          variant="text"
          square
          :icon="theme === 'dark' ? 'ph:sun' : 'ph:moon'"
          :aria-label="themeLabel"
          :title="themeLabel"
          @click="toggleTheme"
        />
        <DropdownMenu placement="bottom" align="right">
          <template #trigger>
            <span
              class="flex items-center gap-[var(--spacing-sm)] rounded-[var(--radius-md)] px-[var(--spacing-xs)] py-[var(--spacing-xs)] hover:bg-[var(--st-bg-surface)]"
            >
              <Avatar icon="ph:user-circle" size="small" shape="circle" />
                <span class="text-[var(--text-sm)]">{{ adminLabel }}</span>
              <Icon icon="ph:caret-down" class="h-4 w-4 text-[var(--st-text-secondary)]" />
            </span>
          </template>
          <template #default="{ close }">
            <MenuItem
              icon="ph:sign-out"
              danger
              label="退出管理"
              :disabled="shellBusy"
              @click="handleExitFromMenu(close)"
            />
          </template>
        </DropdownMenu>
      </template>
    </NavBar>

    <!-- 内容区四边内边距由布局统一给出：页面只往里放面板，不再自己加边距。 -->
    <main
      class="flex min-h-0 min-w-0 flex-1 flex-col gap-[var(--spacing-lg)] overflow-hidden px-[var(--spacing-2xl)] pt-[var(--spacing-lg)] pb-[var(--spacing-2xl)]"
    >
      <PageHeader v-if="showPageHeader" :title="title">
        <template #actions>
          <slot name="actions" />
        </template>
      </PageHeader>

      <slot />
    </main>
  </div>
</template>
