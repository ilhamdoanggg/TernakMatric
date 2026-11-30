import type {
  AuthTokenResponse,
  CreateOrganizationRequest,
  InviteMemberRequest,
  LoginRequest,
  MemberDto,
  OrganizationDto,
  RefreshTokenRequest,
  RegisterRequest,
} from "@ternakmatric/api-contracts";

export type {
  AuthTokenResponse,
  CreateOrganizationRequest,
  InviteMemberRequest,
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
  userId: string | null;
  userEmail: string | null;
  roles: string[];
  permissions: string[];
}
