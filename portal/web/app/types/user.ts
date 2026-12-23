import type { UserStatus } from '~/types/admin'

export interface UserProfile {
  person_id: string
  username: string
  display_name: string
  surname: string
  given_name: string
  email: string | null
  mobile: string | null
  telephone: string | null
  organizational_unit_id: string
  status: UserStatus
  security_version: number
}

export interface SessionState {
  authenticated: boolean
  person_id?: string
  issuer?: string
  csrf_token?: string
  auth_time?: number
  acr?: string
  amr?: string[]
}

export interface UserContactUpdateResponse {
  profile: UserProfile
  directory_revision: number
}

export interface PasswordChangeResponse {
  person_id: string
  credential_revision: number
}

export interface WebAuthnCredentialSummary {
  credential_id: string
  name: string
  sign_count: number
  created_at: number
  last_used_at: number | null
}
