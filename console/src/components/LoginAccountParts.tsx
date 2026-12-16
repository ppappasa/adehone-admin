import type { ConsoleMessages } from "../lib/i18n";

/** An account that signed in with the right password but is not approved (ADR-0043 decision 5). */
export type LoginNotice =
  | { kind: "pending" }
  | { kind: "rejected"; reason: string }
  | { kind: "revoked" };

/** The state of such an account as sign-in reports it, or `null` for any other failure. */
export function loginNoticeOf(code: string, details: unknown): LoginNotice | null {
  if (code === "account_pending") return { kind: "pending" };
  if (code === "account_revoked") return { kind: "revoked" };
  if (code === "account_rejected") {
    const reason = (details as { reason?: unknown } | null | undefined)?.reason;
    return { kind: "rejected", reason: typeof reason === "string" ? reason : "" };
  }
  return null;
}

/** Said in words, not as an error: waiting is not a failure, and a rejection can be corrected. */
export function LoginNoticeCard({ notice, t }: { notice: LoginNotice; t: ConsoleMessages["login"] }) {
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
