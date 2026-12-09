export type AuthMethod = 'jwt' | 'pat';

export interface LoginRequest {
  login: string;
  password: string;
  totp_code?: string;
  org_slug?: string;
}

export interface AuthUserSummary {
  id: number;
  org_id: number;
  login: string;
  firstname: string;
  lastname: string;
  email: string;
  is_admin: boolean;
  language: string;
}

export interface LoginResponse {
  access_token: string;
  token_type: string;
  expires_in: number;
  user: AuthUserSummary;
}

export interface MeOrgMembership {
  department: string | null;
  job_title: string | null;
  supervisor_user_id: number | null;
}

export interface MeResponse {
  id: number;
  org_id: number;
  login: string;
  firstname: string;
  lastname: string;
  email: string;
  is_admin: boolean;
  language: string;
  totp_enabled: boolean;
  auth_method: AuthMethod;
  org_membership: MeOrgMembership | null;
}

export interface PublicAuthProviderDto {
  id: number;
  provider_type: string;
  slug: string;
  display_name: string;
}

export interface TotpSetupResponse {
  secret_base32: string;
  otpauth_url: string;
  qr_base64_png: string;
}

export interface TotpVerifyResponse {
  totp_enabled: boolean;
}

export interface TotpDisableRequest {
  current_password?: string;
  code?: string;
}

export interface PatSummaryDto {
  id: number;
  name: string;
  token_prefix: string;
  scopes: string[];
  last_used_at: string | null;
  expires_at: string | null;
  revoked_at: string | null;
  created_at: string;
}

export interface CreatePatRequest {
  name: string;
  scopes?: string[];
  expires_at?: string | null;
}

export interface CreatePatResponse {
  token: PatSummaryDto;
  plaintext_token: string;
}

export interface OidcAuthorizeJsonResponse {
  authorization_url: string;
  state: string;
}

export interface LdapLoginRequest {
  login: string;
  password: string;
  provider_slug?: string;
  org_slug?: string;
}
