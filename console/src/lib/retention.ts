export const MAX_RETENTION_DAYS = 365;

export function isValidRetentionDays(days: number): boolean {
  return Number.isInteger(days) && days >= 1 && days <= MAX_RETENTION_DAYS;
}

/** The period fields of the data retention settings, each a whole number of days. */
export const RETENTION_DAY_FIELDS = [
  "userApprovalRetentionDays",
  "skillApprovalRetentionDays",
  "readNotificationRetentionDays",
  "unreadNotificationRetentionDays",
] as const;

export type RetentionDayField = (typeof RETENTION_DAY_FIELDS)[number];

export interface RetentionPolicy extends Record<RetentionDayField, number> {
  autoDeleteEnabled: boolean;
}

/**
 * What a change makes eligible for deletion that was safe before. Each key is present only when
 * that part widens, with the period the deletion will use.
 */
export interface DeletionWidening {
  /** Automatic deletion is turned on: both approval periods start to apply. */
  enabled?: { userDays: number; skillDays: number };
  userDays?: number;
  skillDays?: number;
  readDays?: number;
  unreadDays?: number;
}

/**
 * Compares `next` with what is saved. Approval records only count while automatic deletion is on;
 * notifications are deleted whatever the switch says, so shortening their periods always counts.
 * Returns `null` when nothing becomes newly deletable.
 */
export function wideningOf(saved: RetentionPolicy, next: RetentionPolicy): DeletionWidening | null {
  const widening: DeletionWidening = {};
  if (next.autoDeleteEnabled) {
    if (!saved.autoDeleteEnabled) {
      widening.enabled = {
        userDays: next.userApprovalRetentionDays,
        skillDays: next.skillApprovalRetentionDays,
      };
    } else {
      if (next.userApprovalRetentionDays < saved.userApprovalRetentionDays) {
        widening.userDays = next.userApprovalRetentionDays;
      }
      if (next.skillApprovalRetentionDays < saved.skillApprovalRetentionDays) {
        widening.skillDays = next.skillApprovalRetentionDays;
      }
    }
  }
  if (next.readNotificationRetentionDays < saved.readNotificationRetentionDays) {
    widening.readDays = next.readNotificationRetentionDays;
  }
  if (next.unreadNotificationRetentionDays < saved.unreadNotificationRetentionDays) {
    widening.unreadDays = next.unreadNotificationRetentionDays;
  }
  return Object.keys(widening).length > 0 ? widening : null;
}

/** True when saving `next` makes data eligible for deletion that was safe under `saved`. */
export function widensDeletion(saved: RetentionPolicy, next: RetentionPolicy): boolean {
  return wideningOf(saved, next) !== null;
}
