import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  CreateFeedingGuidelineRequest,
  CreateGrowthStageRequest,
  CreateProfileRequest,
  CreateSpeciesRequest,
  FeedingGuidelineDto,
  FeedingGuidelineQuery,
  GrowthStageDto,
  SpeciesDto,
  SpeciesFilterQuery,
  SpeciesProfileDto,
  UpdateFeedingGuidelineRequest,
} from "@/types/operations";

export class SpeciesService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listSpecies(query?: SpeciesFilterQuery): Promise<SpeciesDto[]> {
    return this.getClient().listSpecies(query);
  }

  createCustomSpecies(payload: CreateSpeciesRequest): Promise<SpeciesDto> {
    return this.getClient().createCustomSpecies(payload);
  }

  listSpeciesProfiles(speciesId: string): Promise<SpeciesProfileDto[]> {
    return this.getClient().listSpeciesProfiles(speciesId);
  }

  createSpeciesProfile(
    speciesId: string,
    payload: CreateProfileRequest,
  ): Promise<SpeciesProfileDto> {
    return this.getClient().createSpeciesProfile(speciesId, payload);
  }

  listGrowthStages(profileId: string): Promise<GrowthStageDto[]> {
    return this.getClient().listGrowthStages(profileId);
  }

  createGrowthStage(
    profileId: string,
    payload: CreateGrowthStageRequest,
  ): Promise<GrowthStageDto> {
    return this.getClient().createGrowthStage(profileId, payload);
  }

  listFeedingGuidelines(
    query?: FeedingGuidelineQuery,
  ): Promise<FeedingGuidelineDto[]> {
    return this.getClient().listFeedingGuidelines(query);
  }

  createFeedingGuideline(
    payload: CreateFeedingGuidelineRequest,
  ): Promise<FeedingGuidelineDto> {
    return this.getClient().createFeedingGuideline(payload);
  }

  updateFeedingGuideline(
    guidelineId: string,
    payload: UpdateFeedingGuidelineRequest,
  ): Promise<FeedingGuidelineDto> {
    return this.getClient().updateFeedingGuideline(guidelineId, payload);
  }

  deleteFeedingGuideline(guidelineId: string): Promise<void> {
    return this.getClient().deleteFeedingGuideline(guidelineId);
  }
}

export const speciesService = new SpeciesService();
