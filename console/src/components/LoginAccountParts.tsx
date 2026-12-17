import { useState } from "react";
import type { ConsoleMessages } from "../lib/i18n";
import { BusyButton } from "./BusyButton";

/** An account that signed in with the right password but is not approved (ADR-0044 decision 5). */
export type LoginNotice =
  | { kind: "pending" }
  | { kind: "rejected"; reason: string }
  | { kind: "revoked" }
  /** Made inactive from disuse; the holder may ask to be activated (ADR-0047). */
  | { kind: "dormant"; requestPending: boolean; rejectionReason: string };

/** The state of such an account as sign-in reports it, or `null` for any other failure. */
export function loginNoticeOf(code: string, details: unknown): LoginNotice | null {
  if (code === "account_pending") return { kind: "pending" };
  if (code === "account_revoked") return { kind: "revoked" };
  if (code === "account_dormant") {
    const d = details as { requestPending?: unknown; rejectionReason?: unknown } | null | undefined;
    return {
      kind: "dormant",
      requestPending: d?.requestPending === true,
      rejectionReason: typeof d?.rejectionReason === "string" ? d.rejectionReason : "",
    };
  }
  if (code === "account_rejected") {
    const reason = (details as { reason?: unknown } | null | undefined)?.reason;
    return { kind: "rejected", reason: typeof reason === "string" ? reason : "" };
  }
  return null;
}

/**
 * What an account made inactive from disuse sees: that it happened, and either a form asking for
 * activation or that the request is waiting. `onRequest` sends it with the password just typed.
 */
export function DormantNoticeCard({
  notice,
  t,
  submitting,
  error,
  onRequest,
}: {
  notice: Extract<LoginNotice, { kind: "dormant" }>;
  t: ConsoleMessages["login"];
  submitting: boolean;
  error: string | null;
  onRequest: (reason: string) => void;
}) {
  const n = t.notice;
  const [reason, setReason] = useState("");
  return (
    <div
      role="status"
      className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2.5"
    >
      <h2 className="text-[13px] font-bold text-[var(--text-primary)]">{n.dormantTitle}</h2>
      {notice.requestPending ? (
        <p className="mt-1 text-[12px] text-[var(--text-secondary)]">{n.dormantPending}</p>
      ) : (
        <>
          {/* The reason is plain text an administrator wrote; it is never read as markup. */}
          {notice.rejectionReason && (
            <p className="mt-1 whitespace-pre-wrap break-words text-[12px] text-[var(--text-primary)]">
              {n.dormantRejected(notice.rejectionReason)}
            </p>
          )}
          <p className="mt-1 text-[12px] text-[var(--text-secondary)]">{n.dormantBody}</p>
          <label className="mt-2.5 block text-[12px] font-semibold text-[var(--text-primary)]">
            {n.dormantReasonLabel}
            <textarea
              value={reason}
              maxLength={500}
              rows={3}
              onChange={(e) => setReason(e.target.value)}
              className="mt-1 w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-2 text-[13px] font-normal text-[var(--text-primary)] focus:border-[var(--accent-primary)] focus:outline-none"
            />
          </label>
          {error && (
            <p role="alert" className="mt-1 text-[12px] text-[var(--status-danger)]">
              {error}
            </p>
          )}
          <div className="mt-2 flex justify-end">
            <BusyButton
              busy={submitting}
              busyText={t.submitting}
              disabled={submitting || !reason.trim()}
              onClick={() => onRequest(reason.trim())}
              className="btn-outline rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold disabled:opacity-40"
            >
              {n.dormantSubmit}
            </BusyButton>
          </div>
        </>
      )}
    </div>
  );
}

/** Said in words, not as an error: waiting is not a failure, and a rejection can be corrected. */
export function LoginNoticeCard({
  notice,
  t,
}: {
  notice: Exclude<LoginNotice, { kind: "dormant" }>;
  t: ConsoleMessages["login"];
}) {
  const n = t.notice;
  const tone =
    notice.kind === "pending"
      ? "border-[var(--status-info)] bg-[var(--status-info-soft)]"
      : "border-[var(--status-warn)] bg-[var(--status-warn-soft)]";
  const title =
    notice.kind === "pending" ? n.pendingTitle : notice.kind === "rejected" ? n.rejectedTitle : n.revokedTitle;
  const body =
    notice.kind === "pending" ? n.pendingBody : notice.kind === "rejected" ? null : n.revokedBody;
  return (
    <div role="status" className={`rounded-[var(--radius-sm)] border px-3 py-2.5 ${tone}`}>
      <h2 className="text-[13px] font-bold text-[var(--text-primary)]">{title}</h2>
      {/* The reason is plain text an administrator wrote; it is never read as markup. */}
      {notice.kind === "rejected" && notice.reason && (
        <p className="mt-1 whitespace-pre-wrap break-words text-[12px] text-[var(--text-primary)]">
          {n.rejectedReason(notice.reason)}
        </p>
      )}
      {body && <p className="mt-1 text-[12px] text-[var(--text-secondary)]">{body}</p>}
      {notice.kind === "rejected" && (
        <div className="mt-2.5 flex justify-end">
          <a
            href="/signup/resubmit"
            className="btn-outline inline-block rounded-[var(--radius-md)] px-3 py-1.5 text-[12px] font-semibold"
          >
            {n.resubmit}
          </a>
        </div>
      )}
    </div>
  );
}

/**
 * Links to the open account pages. They are the server's own, so they need no configured
 * address. Three equal columns: the first link at the left edge, the second centred, the third
 * at the right edge.
 */
export function LoginLinks({ t }: { t: ConsoleMessages["login"] }) {
  const link = "text-[var(--text-muted)] underline-offset-2 hover:text-[var(--text-primary)] hover:underline";
  return (
    <nav
      aria-label={t.links.label}
      className="mt-4 grid grid-cols-3 items-center border-t border-[var(--border-default)] pt-3.5 text-[12px]"
    >
      <a href="/recovery/login-id" className={`${link} justify-self-start`}>
        {t.links.forgotLoginId}
      </a>
      <a href="/recovery/password" className={`${link} justify-self-center`}>
        {t.links.forgotPassword}
      </a>
      <a href="/signup" className={`${link} justify-self-end`}>
        {t.links.signup}
      </a>
    </nav>
  );
}
