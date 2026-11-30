import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  AttachmentDto,
  AttachmentQuery,
  CreateAttachmentRequest,
  DeleteAttachmentResponse,
  UploadAttachmentContentRequest,
} from "@/types/operations";

export class AttachmentsService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listAttachments(query?: AttachmentQuery): Promise<AttachmentDto[]> {
    return this.getClient().listAttachments(query);
  }

  createAttachment(payload: CreateAttachmentRequest): Promise<AttachmentDto> {
    return this.getClient().createAttachment(payload);
  }

  uploadContent(
    attachmentId: string,
    payload: UploadAttachmentContentRequest,
  ): Promise<AttachmentDto> {
    return this.getClient().uploadAttachmentContent(attachmentId, payload);
  }

  getContentUrl(attachmentId: string): string {
    return this.getClient().getAttachmentContentUrl(attachmentId);
  }

  getContentBlob(attachmentId: string): Promise<Blob> {
    return this.getClient().getAttachmentContentBlob(attachmentId);
  }

  deleteAttachment(attachmentId: string): Promise<DeleteAttachmentResponse> {
    return this.getClient().deleteAttachment(attachmentId);
  }
}

export const attachmentsService = new AttachmentsService();
