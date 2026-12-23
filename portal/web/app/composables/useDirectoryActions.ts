import { useConfirm, useNotification } from '@stellar/ui'
import type { Ref } from 'vue'
import type { GroupForm, OuForm, OrganizationalUnit, UserForm, UserRecord } from '~/types/admin'
import { nullable, splitMembers } from '~/utils/forms'
import { useAdminApi } from './useAdminApi'
import type { EditorKey } from './useDirectorySelection'

interface DirectoryActionState {
  selectedOuId: Ref<string | null>
  editor: Ref<EditorKey | null>
  saving: Ref<boolean>
  editingOuId: Ref<string | null>
  editingPersonId: Ref<string | null>
  editingGroupId: Ref<string | null>
  ouForm: OuForm
  userForm: UserForm
  groupForm: GroupForm
  resetPasswordTarget: Ref<UserRecord | null>
  resetPasswordValue: Ref<string>
}

export function useDirectoryActions(state: DirectoryActionState) {
  const {
    selectedOuId,
    editor,
    saving,
    editingOuId,
    editingPersonId,
    editingGroupId,
    ouForm,
    userForm,
    groupForm,
    resetPasswordTarget,
    resetPasswordValue,
  } = state
  const {
    organizationalUnits,
    users,
    groups,
    adminFetch,
    runAction,
    loadOus,
    loadUsers,
    loadGroups,
    loadSyncDomains,
  } = useAdminApi()
  const { confirm } = useConfirm()
  const notifications = useNotification()

async function saveOu() {
  saving.value = true
  try {
    await runAction(
      async () => {
        const payload = {
          name: ouForm.name,
          parent_id: nullable(ouForm.parent_id),
        }
        if (editingOuId.value) {
          await adminFetch(`/api/admin/ous/${encodeURIComponent(editingOuId.value)}`, {
            method: 'PATCH',
            body: JSON.stringify(payload),
          })
        } else {
          await adminFetch('/api/admin/ous', {
            method: 'POST',
            body: JSON.stringify({ id: ouForm.id, ...payload }),
          })
          selectedOuId.value = ouForm.id
        }
        await Promise.all([loadOus(), loadSyncDomains()])
        editor.value = null
      },
      { successMessage: editingOuId.value ? 'OU 已更新' : 'OU 已创建' },
    )
  } finally {
    saving.value = false
  }
}

async function removeOu(ou: OrganizationalUnit) {
  const hasChildren = organizationalUnits.value.some((item) => item.parent_id === ou.id)
  const hasUsers = users.value.some((user) => user.organizational_unit_id === ou.id)
  const hasGroups = groups.value.some((group) => group.organizational_unit_id === ou.id)
  if (hasChildren || hasUsers || hasGroups) {
    notifications.warning('该 OU 还有子 OU、用户或安全组，不能删除')
    return
  }

  const confirmed = await confirm({
    title: '删除组织单元',
    message: `删除 ${ou.name}？`,
    description: '仅空 OU 可以删除；AD 中的 OU 对象不会物理删除。',
    confirmText: '删除',
    danger: true,
  })
  if (!confirmed) {
    return
  }

  saving.value = true
  try {
    await runAction(
      async () => {
        await adminFetch(`/api/admin/ous/${encodeURIComponent(ou.id)}`, {
          method: 'DELETE',
        })
        if (selectedOuId.value === ou.id) {
          selectedOuId.value = null
        }
        if (editingOuId.value === ou.id) {
          editor.value = null
          editingOuId.value = null
        }
        await Promise.all([loadOus(), loadUsers(), loadGroups(), loadSyncDomains()])
      },
      { successMessage: '组织单元已删除' },
    )
  } finally {
    saving.value = false
  }
}

async function saveUser() {
  saving.value = true
  try {
    await runAction(
      async () => {
        const payload = {
          username: userForm.username,
          display_name: userForm.display_name,
          surname: userForm.surname,
          given_name: userForm.given_name,
          email: nullable(userForm.email),
          mobile: nullable(userForm.mobile),
          organizational_unit_id: userForm.organizational_unit_id,
          status: userForm.status,
        }
        if (editingPersonId.value) {
          await adminFetch(`/api/admin/users/${encodeURIComponent(editingPersonId.value)}`, {
            method: 'PATCH',
            body: JSON.stringify(payload),
          })
        } else {
          await adminFetch('/api/admin/users', {
            method: 'POST',
            body: JSON.stringify({
              initial_password: userForm.initial_password,
              ...payload,
            }),
          })
        }
        selectedOuId.value = userForm.organizational_unit_id
        await Promise.all([loadUsers(), loadSyncDomains()])
        editor.value = null
      },
      { successMessage: editingPersonId.value ? '用户已更新' : '用户已创建' },
    )
  } finally {
    saving.value = false
  }
}

async function saveGroup() {
  saving.value = true
  try {
    await runAction(
      async () => {
        const payload = {
          name: groupForm.name,
          organizational_unit_id: groupForm.organizational_unit_id,
        }
        const members = splitMembers(groupForm.member_person_ids)
        if (editingGroupId.value) {
          await adminFetch(`/api/admin/groups/${encodeURIComponent(editingGroupId.value)}`, {
            method: 'PATCH',
            body: JSON.stringify(payload),
          })
          await adminFetch(`/api/admin/groups/${encodeURIComponent(editingGroupId.value)}/members`, {
            method: 'PUT',
            body: JSON.stringify({ member_person_ids: members }),
          })
        } else {
          await adminFetch('/api/admin/groups', {
            method: 'POST',
            body: JSON.stringify({ id: groupForm.id, ...payload }),
          })
          if (members.length > 0) {
            await adminFetch(`/api/admin/groups/${encodeURIComponent(groupForm.id)}/members`, {
              method: 'PUT',
              body: JSON.stringify({ member_person_ids: members }),
            })
          }
        }
        selectedOuId.value = groupForm.organizational_unit_id
        await Promise.all([loadGroups(), loadSyncDomains()])
        editor.value = null
      },
      { successMessage: editingGroupId.value ? '组已更新' : '组已创建' },
    )
  } finally {
    saving.value = false
  }
}

async function removeUser(user: UserRecord) {
  const confirmed = await confirm({
    title: '删除账号',
    message: `删除 ${user.display_name}（${user.person_id}）？`,
    description: '中心记录会删除，所属域会禁用该账号并移到隔离 OU。',
    confirmText: '删除',
    danger: true,
  })
  if (!confirmed) {
    return
  }

  saving.value = true
  try {
    await runAction(
      async () => {
        await adminFetch(`/api/admin/users/${encodeURIComponent(user.person_id)}`, {
          method: 'DELETE',
        })
        if (editingPersonId.value === user.person_id) {
          editor.value = null
          editingPersonId.value = null
        }
        if (resetPasswordTarget.value?.person_id === user.person_id) {
          resetPasswordTarget.value = null
          resetPasswordValue.value = ''
        }
        await Promise.all([loadUsers(), loadGroups(), loadSyncDomains()])
      },
      { successMessage: '账号已删除，域将禁用并隔离该账号' },
    )
  } finally {
    saving.value = false
  }
}

async function resetUserPassword() {
  const target = resetPasswordTarget.value
  if (!target) {
    return
  }
  saving.value = true
  try {
    await runAction(
      async () => {
        await adminFetch(
          `/api/admin/users/${encodeURIComponent(target.person_id)}/password-reset`,
          {
            method: 'POST',
            body: JSON.stringify({ new_password: resetPasswordValue.value }),
          },
        )
        await loadSyncDomains()
        resetPasswordTarget.value = null
        resetPasswordValue.value = ''
      },
      { successMessage: '密码已重置，正在同步到所属域' },
    )
  } finally {
    saving.value = false
  }
}

async function revokeUserSessions(user: UserRecord) {
  const confirmed = await confirm({
    title: '撤销全部会话',
    message: `撤销 ${user.display_name} 的全部登录会话？`,
    description: '该人员在所有 issuer 的会话、授权和 refresh token 会立即失效，之后需要重新登录。',
    confirmText: '撤销',
    danger: true,
  })
  if (!confirmed) {
    return
  }

  saving.value = true
  try {
    await runAction(
      async () => {
        await adminFetch(
          `/api/admin/users/${encodeURIComponent(user.person_id)}/revoke-sessions`,
          { method: 'POST' },
        )
      },
      { successMessage: '该人员的全部会话已撤销' },
    )
  } finally {
    saving.value = false
  }
}

function removeOuNode(node: { key?: string | number }) {
  const ou = organizationalUnits.value.find((item) => item.id === String(node.key))
  if (ou) {
    void removeOu(ou)
  }
}

  return {
    saveOu,
    removeOu,
    removeOuNode,
    saveUser,
    saveGroup,
    removeUser,
    resetUserPassword,
    revokeUserSessions,
  }
}
