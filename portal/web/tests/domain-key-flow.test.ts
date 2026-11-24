import { describe, expect, test } from 'bun:test'

const domainTable = await Bun.file(
  new URL('../app/components/domains/DomainTable.vue', import.meta.url),
).text()
const domainsPage = await Bun.file(
  new URL('../app/pages/admin/domains.vue', import.meta.url),
).text()
const adminApi = await Bun.file(
  new URL('../app/composables/useAdminApi.ts', import.meta.url),
).text()
const adminTypes = await Bun.file(
  new URL('../app/types/admin.ts', import.meta.url),
).text()

describe('domain Syncer access key flow', () => {
  test('keeps the reset action in the table action column', () => {
    expect(domainTable).toContain('resetKey: [domain: Domain]')
    expect(domainTable).toContain('title="重置 Syncer 访问密钥"')
    expect(domainTable).toContain("emit('resetKey', domainRow(row))")
  })

  test('shows the one-time key in a modal instead of the editor drawer', () => {
    expect(domainsPage).toContain('Modal')
    expect(domainsPage).toContain('useConfirm')
    expect(domainsPage).toContain('title="新的 Syncer 访问密钥"')
    expect(domainsPage).not.toContain('关闭后需要重新保存域配置')
    expect(domainsPage).not.toMatch(/Syncer key/i)
  })

  test('rotates through the dedicated endpoint', () => {
    expect(adminApi).toContain('/syncer-key')
    expect(adminTypes).toContain('DomainKeyResponse')
    expect(adminTypes).toContain('DomainUpdateResponse')
  })
})
