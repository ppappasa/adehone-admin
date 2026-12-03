export const MAX_RETENTION_DAYS = 3650;

export function isValidRetentionDays(days: number): boolean {
  return Number.isInteger(days) && days >= 1 && days <= MAX_RETENTION_DAYS;
}

export interface RetentionPolicy {
  autoDeleteEnabled: boolean;
  retentionDays: number;
}

/** True when saving `next` makes data eligible for deletion that was safe under `saved`. */
export function widensDeletion(saved: RetentionPolicy, next: RetentionPolicy): boolean {
  if (!next.autoDeleteEnabled) return false;
  return !saved.autoDeleteEnabled || next.retentionDays < saved.retentionDays;
}
