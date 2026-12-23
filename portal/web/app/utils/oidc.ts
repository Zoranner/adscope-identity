const authorizationPath = '/oauth2/authorize'

export function resolveLoginContinue(value: unknown, origin: string): string | null {
  if (typeof value !== 'string' || value.length === 0) {
    return null
  }

  try {
    const url = new URL(value, `${origin}/`)
    const allowed =
      url.pathname === authorizationPath ||
      url.pathname === '/admin' ||
      url.pathname.startsWith('/admin/')
    if (url.origin !== origin || !allowed) {
      return null
    }
    return `${url.pathname}${url.search}`
  } catch {
    return null
  }
}
