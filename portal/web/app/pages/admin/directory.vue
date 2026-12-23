<script setup lang="ts">
import {
  Button,
  Drawer,
  EmptyState,
  Icon,
  Input,
  Modal,
  RadioGroup,
  Tree,
} from '@stellar/ui'
import GroupEditor from '~/components/directory/GroupEditor.vue'
import GroupTable from '~/components/directory/GroupTable.vue'
import OuEditor from '~/components/directory/OuEditor.vue'
import UserEditor from '~/components/directory/UserEditor.vue'
import UserTable from '~/components/directory/UserTable.vue'
import EditorForm from '~/components/shell/EditorForm.vue'
import { useDirectoryActions } from '~/composables/useDirectoryActions'
import { useDirectorySelection } from '~/composables/useDirectorySelection'

const { refreshDirectory, directoryLoading, organizationalUnits } = useAdminApi()
const {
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
} = useDirectorySelection()
const {
  saveOu,
  removeOuNode,
  saveUser,
  saveGroup,
  removeUser,
  resetUserPassword,
  revokeUserSessions,
} = useDirectoryActions({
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
})
</script>

<template>
  <AdminShell title="目录">
    <template #actions>
      <Button icon="ph:arrows-clockwise" @click="refreshDirectory">
        刷新
      </Button>
    </template>

    <div
      class="grid min-h-0 flex-1 items-stretch gap-[var(--spacing-lg)] grid-cols-[minmax(15rem,17rem)_minmax(0,1fr)] max-[960px]:grid-cols-1"
    >
      <div class="min-h-0 max-[960px]:max-h-[45dvh]">
        <Card title="组织单元" :hoverable="false" full-height padded="header">
        <template #actions>
          <Button
            size="small"
            square
            icon="ph:plus"
            aria-label="新建组织单元"
            title="新建组织单元"
            :disabled="busy"
            @click="openOuEditor()"
          />
        </template>

        <div
          v-if="treeData.length > 0"
          class="flex min-h-0 flex-1 flex-col overflow-auto"
        >
          <Tree
            v-model:selected-keys="selectedKeys"
            :data="treeData"
            selectable
            default-expand-all
          >
            <template #icon="{ expanded }">
              <Icon :icon="expanded ? 'ph:folder-open' : 'ph:folder'" class="h-4 w-4" />
            </template>
            <template #extra="{ node }">
              <span
                class="pointer-events-none flex items-center gap-[var(--spacing-xs)] opacity-0 transition-opacity group-hover:pointer-events-auto group-hover:opacity-100 group-focus-within:pointer-events-auto group-focus-within:opacity-100"
              >
                <Button
                  size="small"
                  square
                  icon="ph:pencil-simple"
                  title="编辑组织单元"
                  aria-label="编辑组织单元"
                  :disabled="busy"
                  @click.stop="editOuNode(node)"
                />
                <Button
                  size="small"
                  square
                  variant="solid"
                  semantic="error"
                  icon="ph:trash"
                  title="删除组织单元"
                  aria-label="删除组织单元"
                  :disabled="busy"
                  @click.stop="removeOuNode(node)"
                />
              </span>
            </template>
          </Tree>
        </div>
        <div
          v-else
          class="grid min-h-0 flex-1 place-items-center gap-[var(--spacing-xs)] overflow-auto"
        >
          <EmptyState
            title="还没有组织单元"
            description="先创建 OU，再维护用户和安全组。"
          />
        </div>
        </Card>
      </div>

      <div v-if="selectedOu" class="flex min-h-0 min-w-0 flex-col gap-[var(--spacing-md)]">
        <div
          class="grid flex-none grid-cols-[minmax(0,1fr)_auto] items-center gap-[var(--spacing-md)]"
        >
          <RadioGroup
            v-model="activeTab"
            :options="sectionOptions"
            variant="button"
            aria-label="用户与安全组"
          />
          <Button
            v-if="activeTab === 'groups'"
            variant="solid"
            semantic="primary"
            icon="ph:shield-plus"
            :disabled="busy"
            @click="openGroupEditor()"
          >
            新建
          </Button>
          <Button
            v-else
            variant="solid"
            semantic="primary"
            icon="ph:user-plus"
            :disabled="busy"
            @click="openUserEditor()"
          >
            新建
          </Button>
        </div>

        <UserTable
          v-if="activeTab === 'users'"
          :users="selectedUsers"
          :loading="directoryLoading"
          :busy="busy"
          @edit="openUserEditor"
          @reset-password="openResetPassword"
          @revoke-sessions="revokeUserSessions"
          @remove="removeUser"
        />
        <GroupTable
          v-else
          :groups="selectedGroups"
          :loading="directoryLoading"
          :busy="busy"
          @edit="openGroupEditor"
        />
      </div>

      <section
        v-else
        class="grid min-h-0 flex-1 place-items-center rounded-[var(--radius-lg)] border border-[var(--st-border-divider)]"
      >
        <EmptyState
          title="还没有选择组织单元"
          :description="
            organizationalUnits.length > 0
              ? '在左侧 OU 树中选择一个 OU，查看它的用户和安全组。'
              : '先创建第一个 OU。'
          "
        />
      </section>
    </div>

    <Drawer
      v-model:visible="ouEditorOpen"
      :title="editingOuId ? '编辑 OU' : '新建 OU'"
      :blocked="saving"
      :disabled="saving"
    >
      <OuEditor
        v-model="ouForm"
        :items="treeItems"
        :editing-id="editingOuId"
        :saving="saving"
        @save="saveOu"
      />
      <template #footer>
        <Button :disabled="saving" @click="ouEditorOpen = false">取消</Button>
        <Button
          form="ou-form"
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

    <Drawer
      v-model:visible="userEditorOpen"
      :title="editingPersonId ? '编辑用户' : '新建用户'"
      :blocked="saving"
      :disabled="saving"
    >
      <UserEditor
        v-model="userForm"
        :items="treeItems"
        :editing-id="editingPersonId"
        @save="saveUser"
      />
      <template #footer>
        <Button :disabled="saving" @click="userEditorOpen = false">取消</Button>
        <Button
          form="user-form"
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
      v-model:visible="resetPasswordOpen"
      title="重置密码"
      :blocked="saving"
      :close-on-overlay="!saving"
      :close-on-esc="!saving"
    >
      <EditorForm form-id="password-reset-form" @submit="resetUserPassword">
        <p class="m-0 text-[var(--text-sm)] text-[var(--st-text-muted)]">
          为 {{ resetPasswordTarget?.display_name }}（{{ resetPasswordTarget?.username }}）设置新密码。
        </p>
        <Input
          v-model="resetPasswordValue"
          label="新密码"
          type="password"
          autocomplete="new-password"
          required
        />
      </EditorForm>
      <template #footer>
        <Button :disabled="saving" @click="resetPasswordOpen = false">取消</Button>
        <Button
          form="password-reset-form"
          type="submit"
          variant="solid"
          semantic="error"
          icon="ph:key"
          :disabled="saving"
        >
          重置
        </Button>
      </template>
    </Modal>

    <Drawer
      v-model:visible="groupEditorOpen"
      :title="editingGroupId ? '编辑安全组' : '新建安全组'"
      :blocked="saving"
      :disabled="saving"
    >
      <GroupEditor
        v-model="groupForm"
        :items="treeItems"
        :editing-id="editingGroupId"
        :saving="saving"
        @save="saveGroup"
      />
      <template #footer>
        <Button :disabled="saving" @click="groupEditorOpen = false">取消</Button>
        <Button
          form="group-form"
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
  </AdminShell>
</template>
