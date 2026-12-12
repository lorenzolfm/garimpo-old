export interface PasskeyCreateOptions {
  challenge: string;
  relyingPartyId: string;
  userHandle: string;
  userName: string;
  excludedCredentialIds: string[];
  algorithms: number[];
  timeoutMilliseconds: number;
  residentKeyRequired: boolean;
}

export interface PasskeyRegistrationPayload {
  challenge: string;
  clientDataJson: string;
  attestationObject: string;
}

export interface PasskeyAssertOptions {
  challenge: string;
  relyingPartyId: string;
  allowedCredentialIds?: string[];
  timeoutMilliseconds: number;
}

export interface PasskeyAssertionPayload {
  challenge: string;
  credentialId: string;
  clientDataJson: string;
  authenticatorData: string;
  signature: string;
  userHandle?: string;
}

export async function readJsonResponse<T>(response: Response, fallbackError: string): Promise<T> {
  const contentType = response.headers.get("content-type") ?? "";
  let parsed: unknown = null;
  if (contentType.includes("application/json")) {
    try {
      parsed = await response.json();
    } catch {
      parsed = null;
    }
  }
  if (!response.ok) {
    const serverError =
      parsed &&
      typeof parsed === "object" &&
      "error" in parsed &&
      typeof (parsed as { error?: unknown }).error === "string"
        ? (parsed as { error: string }).error
        : null;
    const serverMessage =
      parsed &&
      typeof parsed === "object" &&
      "message" in parsed &&
      typeof (parsed as { message?: unknown }).message === "string"
        ? (parsed as { message: string }).message
        : null;
    if (response.status === 401) {
      throw new Error(serverError || "Your session has expired. Please sign in again.");
    }
    throw new Error(serverError || serverMessage || fallbackError);
  }
  if (parsed === null || typeof parsed !== "object") {
    throw new Error(fallbackError);
  }
  return parsed as T;
}

export function isWebAuthnSupported(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.PublicKeyCredential !== "undefined" &&
    typeof navigator !== "undefined" &&
    typeof navigator.credentials !== "undefined"
  );
}

export function base64UrlToArrayBuffer(encoded: string): ArrayBuffer {
  const base64 = encoded.replace(/-/g, "+").replace(/_/g, "/");
  const padding = (4 - (base64.length % 4)) % 4;
  const binary = atob(base64 + "=".repeat(padding));
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes.buffer;
}

export function arrayBufferToBase64Url(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer);
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

export async function createPasskeyCredential(
  options: PasskeyCreateOptions,
): Promise<PasskeyRegistrationPayload> {
  const credential = await navigator.credentials.create({
    publicKey: {
      challenge: base64UrlToArrayBuffer(options.challenge),
      rp: {
        id: options.relyingPartyId,
        name: "garimpo",
      },
      user: {
        id: base64UrlToArrayBuffer(options.userHandle),
        name: options.userName,
        displayName: options.userName,
      },
      pubKeyCredParams: options.algorithms.map((alg) => ({ type: "public-key", alg })),
      excludeCredentials: options.excludedCredentialIds.map((id) => ({
        type: "public-key",
        id: base64UrlToArrayBuffer(id),
      })),
      timeout: options.timeoutMilliseconds,
      authenticatorSelection: {
        residentKey: options.residentKeyRequired ? "required" : "preferred",
        userVerification: "required",
      },
      attestation: "none",
    },
  });
  if (!(credential instanceof PublicKeyCredential)) {
    throw new Error("Passkey registration was cancelled.");
  }
  if (!(credential.response instanceof AuthenticatorAttestationResponse)) {
    throw new Error("Unexpected authenticator registration response.");
  }
  const response = credential.response;
  return {
    challenge: options.challenge,
    clientDataJson: arrayBufferToBase64Url(response.clientDataJSON),
    attestationObject: arrayBufferToBase64Url(response.attestationObject),
  };
}

export async function getPasskeyAssertion(
  options: PasskeyAssertOptions,
): Promise<PasskeyAssertionPayload> {
  const credential = await navigator.credentials.get({
    publicKey: {
      challenge: base64UrlToArrayBuffer(options.challenge),
      rpId: options.relyingPartyId,
      allowCredentials: options.allowedCredentialIds?.map((id) => ({
        type: "public-key",
        id: base64UrlToArrayBuffer(id),
      })),
      timeout: options.timeoutMilliseconds,
      userVerification: "required",
    },
  });
  if (!(credential instanceof PublicKeyCredential)) {
    throw new Error("Passkey verification was cancelled.");
  }
  if (!(credential.response instanceof AuthenticatorAssertionResponse)) {
    throw new Error("Unexpected authenticator assertion response.");
  }
  const response = credential.response;
  return {
    challenge: options.challenge,
    credentialId: arrayBufferToBase64Url(credential.rawId),
    clientDataJson: arrayBufferToBase64Url(response.clientDataJSON),
    authenticatorData: arrayBufferToBase64Url(response.authenticatorData),
    signature: arrayBufferToBase64Url(response.signature),
    userHandle:
      response.userHandle && response.userHandle.byteLength > 0
        ? arrayBufferToBase64Url(response.userHandle)
        : undefined,
  };
}
