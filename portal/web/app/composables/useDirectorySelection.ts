import type {
  GroupForm,
  GroupRecord,
  OrganizationalUnit,
  OuForm,
  UserForm,
  UserRecord,
} from '~/types/admin'
import { buildOuTree, flattenOus, sortOus } from '~/utils/directory'
import { blankGroupForm, blankOuForm, blankUserForm } from '~/utils/forms'
import { useAdminApi } from './useAdminApi'

export type EditorKey = 'ou' | 'user' | 'group'

export function useDirectorySelection() {
  const { pending, organizationalUnits, users, groups } = useAdminApi()
const selectedOuId = ref<string | null>(null)
const activeTab = ref('users')

const sectionOptions = [
  { value: 'users', label: '用户', icon: 'ph:users' },
  { value: 'groups', label: '安全组', icon: 'ph:shield' },
]
const editor = ref<EditorKey | null>(null)
const saving = ref(false)
const editingOuId = ref<string | null>(null)
const editingPersonId = ref<string | null>(null)
const editingGroupId = ref<string | null>(null)
const ouForm = reactive<OuForm>(blankOuForm())
const userForm = reactive<UserForm>(blankUserForm())
const groupForm = reactive<GroupForm>(blankGroupForm())
const resetPasswordTarget = ref<UserRecord | null>(null)
const resetPasswordValue = ref('')

const busy = computed(() => saving.value || pending.value > 0)
const treeItems = computed(() => flattenOus(organizationalUnits.value))
const treeData = computed(() => buildOuTree(organizationalUnits.value))
const selectedOu = computed(
  () => organizationalUnits.value.find((ou) => ou.id === selectedOuId.value) ?? null,
)
const selectedUsers = computed(() =>
  selectedOuId.value
    ? users.value.filter((user) => user.organizational_unit_id === selectedOuId.value)
    : [],
)
const selectedGroups = computed(() =>
  selectedOuId.value
    ? groups.value.filter((group) => group.organizational_unit_id === selectedOuId.value)
    : [],
)
const selectedKeys = computed<(string | number)[]>({
  get: () => (selectedOuId.value ? [selectedOuId.value] : []),
  set: (keys) => {
    const last = keys[keys.length - 1]
    selectedOuId.value = last === undefined ? null : String(last)
  },
})

const ouEditorOpen = computed({
  get: () => editor.value === 'ou',
  set: (value: boolean) => {
    if (!value && !saving.value) {
      editor.value = null
    }
  },
})
const userEditorOpen = computed({
  get: () => editor.value === 'user',
  set: (value: boolean) => {
    if (!value && !saving.value) {
      editor.value = null
    }
  },
})
const groupEditorOpen = computed({
  get: () => editor.value === 'group',
  set: (value: boolean) => {
    if (!value && !saving.value) {
      editor.value = null
    }
  },
})
const resetPasswordOpen = computed({
  get: () => resetPasswordTarget.value !== null,
  set: (value: boolean) => {
    if (!value && !saving.value) {
      resetPasswordTarget.value = null
      resetPasswordValue.value = ''
    }
  },
})

watch(
  organizationalUnits,
  () => {
    if (organizationalUnits.value.length === 0) {
      selectedOuId.value = null
      return
    }
    const current = organizationalUnits.value.find((ou) => ou.id === selectedOuId.value)
    if (!current) {
      selectedOuId.value = sortOus(organizationalUnits.value)[0]!.id
    }
  },
  { immediate: true },
)

function assignForm<T extends object>(target: T, source: T) {
  Object.assign(target, source)
}

function openOuEditor(ou?: OrganizationalUnit, parentId: string | null = selectedOuId.value) {
  editingOuId.value = ou?.id ?? null
  editingPersonId.value = null
  editingGroupId.value = null
  assignForm(ouForm, {
    ...blankOuForm(),
    id: ou?.id ?? '',
    name: ou?.name ?? '',
    parent_id: ou?.parent_id ?? parentId ?? '',
  })
  editor.value = 'ou'
}

function ouForNode(node: { key?: string | number }): OrganizationalUnit | undefined {
  return organizationalUnits.value.find((ou) => ou.id === String(node.key))
}

function editOuNode(node: { key?: string | number }) {
  const ou = ouForNode(node)
  if (ou) {
    openOuEditor(ou)
  }
}
function openUserEditor(user?: UserRecord) {
  if (!user && !selectedOuId.value) {
    return
  }
  editingPersonId.value = user?.person_id ?? null
  editingOuId.value = null
  editingGroupId.value = null
  assignForm(userForm, {
    ...blankUserForm(),
    username: user?.username ?? '',
    display_name: user?.display_name ?? '',
    surname: user?.surname ?? '',
    given_name: user?.given_name ?? '',
    email: user?.email ?? '',
    mobile: user?.mobile ?? '',
    organizational_unit_id: user?.organizational_unit_id ?? selectedOuId.value ?? '',
    status: user?.status ?? 'active',
  })
  editor.value = 'user'
}

function openGroupEditor(group?: GroupRecord) {
  if (!group && !selectedOuId.value) {
    return
  }
  editingGroupId.value = group?.id ?? null
  editingOuId.value = null
  editingPersonId.value = null
  assignForm(groupForm, {
    ...blankGroupForm(),
    id: group?.id ?? '',
    name: group?.name ?? '',
    organizational_unit_id: group?.organizational_unit_id ?? selectedOuId.value ?? '',
    member_person_ids: group?.member_person_ids.join(', ') ?? '',
  })
  editor.value = 'group'
}

function openResetPassword(user: UserRecord) {
  resetPasswordTarget.value = user
  resetPasswordValue.value = ''
}
  return {
    selectedOuId,
    activeTab,
    sectionOptions,
    editor,
    saving,
    editingOuId,
    editingPersonId,
    editingGroupId,
    busy,
    ouForm,
    userForm,
    groupForm,
    resetPasswordTarget,
    resetPasswordValue,
    treeItems,
    treeData,
    selectedOu,
    selectedUsers,
    selectedGroups,
    selectedKeys,
    ouEditorOpen,
    userEditorOpen,
    groupEditorOpen,
    resetPasswordOpen,
    openOuEditor,
    editOuNode,
    openUserEditor,
    openGroupEditor,
    openResetPassword,
  }
}
