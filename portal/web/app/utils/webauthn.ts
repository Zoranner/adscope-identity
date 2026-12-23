export function base64urlToBuffer(value: string): ArrayBuffer {
  const normalized = value.replace(/-/g, '+').replace(/_/g, '/')
  const padded = normalized.padEnd(Math.ceil(normalized.length / 4) * 4, '=')
  const binary = atob(padded)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index)
  }
  return bytes.buffer
}

export function bufferToBase64url(value: ArrayBuffer): string {
  const bytes = new Uint8Array(value)
  let binary = ''
  for (const byte of bytes) {
    binary += String.fromCharCode(byte)
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '')
}

interface ServerCredentialDescriptor {
  type: 'public-key'
  id: string
  transports?: string[]
}

interface ServerRequestOptions {
  challenge: string
  rpId?: string
  allowCredentials?: ServerCredentialDescriptor[]
  timeout?: number
  userVerification?: UserVerificationRequirement
}

interface ServerCreationOptions {
  challenge: string
  rp: { name: string; id?: string }
  user: { id: string; name: string; displayName: string }
  pubKeyCredParams: PublicKeyCredentialParameters[]
  timeout?: number
  attestation?: AttestationConveyancePreference
  excludeCredentials?: ServerCredentialDescriptor[]
  authenticatorSelection?: AuthenticatorSelectionCriteria
}

export function toRequestOptions(publicKey: ServerRequestOptions): PublicKeyCredentialRequestOptions {
  return {
    challenge: base64urlToBuffer(publicKey.challenge),
    rpId: publicKey.rpId,
    timeout: publicKey.timeout,
    userVerification: publicKey.userVerification ?? 'required',
    allowCredentials: publicKey.allowCredentials?.map((credential) => ({
      type: 'public-key',
      id: base64urlToBuffer(credential.id),
      transports: credential.transports as AuthenticatorTransport[] | undefined,
    })),
  }
}

export function toCreationOptions(
  publicKey: ServerCreationOptions,
): PublicKeyCredentialCreationOptions {
  return {
    challenge: base64urlToBuffer(publicKey.challenge),
    rp: publicKey.rp,
    user: {
      id: base64urlToBuffer(publicKey.user.id),
      name: publicKey.user.name,
      displayName: publicKey.user.displayName,
    },
    pubKeyCredParams: publicKey.pubKeyCredParams,
    timeout: publicKey.timeout,
    attestation: publicKey.attestation ?? 'none',
    excludeCredentials: publicKey.excludeCredentials?.map((credential) => ({
      type: 'public-key',
      id: base64urlToBuffer(credential.id),
      transports: credential.transports as AuthenticatorTransport[] | undefined,
    })),
    authenticatorSelection: publicKey.authenticatorSelection,
  }
}

export function assertionPayload(
  challengeId: string,
  credential: PublicKeyCredential,
): Record<string, string> {
  const response = credential.response as AuthenticatorAssertionResponse
  return {
    challenge_id: challengeId,
    credential_id: bufferToBase64url(credential.rawId),
    client_data_json: bufferToBase64url(response.clientDataJSON),
    authenticator_data: bufferToBase64url(response.authenticatorData),
    signature: bufferToBase64url(response.signature),
  }
}

export function registrationPayload(
  challengeId: string,
  credential: PublicKeyCredential,
  name: string,
): Record<string, string> {
  const response = credential.response as AuthenticatorAttestationResponse
  return {
    challenge_id: challengeId,
    credential_id: bufferToBase64url(credential.rawId),
    client_data_json: bufferToBase64url(response.clientDataJSON),
    attestation_object: bufferToBase64url(response.attestationObject),
    name,
  }
}
