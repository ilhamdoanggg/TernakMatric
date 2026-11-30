import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  AuthTokenResponse,
  CreateOrganizationRequest,
  InviteMemberRequest,
  LoginRequest,
  MemberDto,
  OrganizationDto,
  RefreshTokenRequest,
  RegisterRequest,
} from "@/types/auth";

export class AuthService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  login(payload: LoginRequest): Promise<AuthTokenResponse> {
    return this.getClient().login(payload);
  }

  register(payload: RegisterRequest): Promise<AuthTokenResponse> {
    return this.getClient().register(payload);
  }

  refreshToken(payload: RefreshTokenRequest): Promise<AuthTokenResponse> {
    return this.getClient().refreshToken(payload);
  }

  listOrganizations(): Promise<OrganizationDto[]> {
    return this.getClient().listOrganizations();
  }

  createOrganization(payload: CreateOrganizationRequest): Promise<OrganizationDto> {
    return this.getClient().createOrganization(payload);
  }

  listMembers(organizationId: string): Promise<MemberDto[]> {
    return this.getClient().listMembers(organizationId);
  }

  addMember(organizationId: string, payload: InviteMemberRequest): Promise<MemberDto> {
    return this.getClient().addMember(organizationId, payload);
  }
}

export const authService = new AuthService();
