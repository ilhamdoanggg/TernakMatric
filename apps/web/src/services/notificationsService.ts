import { defaultApiClientFactory, type ApiClientFactory } from "./client";
import type {
  MarkAllNotificationsReadRequest,
  MarkAllNotificationsReadResponse,
  MarkNotificationReadResponse,
  NotificationListResponse,
  NotificationPreferenceDto,
  NotificationsQuery,
  UpsertNotificationPreferenceRequest,
} from "@/types/operations";

export class NotificationsService {
  constructor(
    private readonly getClient: ApiClientFactory = defaultApiClientFactory(),
  ) {}

  listNotifications(
    query?: NotificationsQuery,
  ): Promise<NotificationListResponse> {
    return this.getClient().listNotifications(query);
  }

  markRead(notificationId: string): Promise<MarkNotificationReadResponse> {
    return this.getClient().markNotificationRead(notificationId);
  }

  markAllRead(
    payload?: MarkAllNotificationsReadRequest,
  ): Promise<MarkAllNotificationsReadResponse> {
    return this.getClient().markAllNotificationsRead(payload);
  }

  listPreferences(): Promise<NotificationPreferenceDto[]> {
    return this.getClient().listNotificationPreferences();
  }

  upsertPreference(
    payload: UpsertNotificationPreferenceRequest,
  ): Promise<NotificationPreferenceDto> {
    return this.getClient().upsertNotificationPreference(payload);
  }
}

export const notificationsService = new NotificationsService();
