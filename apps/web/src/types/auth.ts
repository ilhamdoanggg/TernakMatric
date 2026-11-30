import type {
  AuthTokenResponse,
  LoginRequest,
  MemberDto,
  OrganizationDto,
  RefreshTokenRequest,
  RegisterRequest,
} from "@ternakmatric/api-contracts";

export type {
  AuthTokenResponse,
  LoginRequest,
  MemberDto,
  OrganizationDto,
  RefreshTokenRequest,
  RegisterRequest,
};

export interface UserSession {
  token: string | null;
  refreshToken: string | null;
  organizationId: string | null;
  userEmail: string | null;
  roles: string[];
  permissions: string[];
}
