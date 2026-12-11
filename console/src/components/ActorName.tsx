import { getMessages, type ConsoleLanguage } from "../lib/i18n";

interface ActorNameProps {
  actorLoginId?: string | null;
  actorName?: string | null;
  /** An automatic rejection has no actor; the system made it. */
  automatic?: boolean;
  lang?: ConsoleLanguage;
}

/**
 * Who made a decision: `name(loginId)`, the login ID alone when the account has no name,
 * `시스템` for automatic rejections and `삭제된 사용자` once the account is deleted. The name
 * reads as text and the login ID in the ID font. Plain text only.
 */
export function ActorName({ actorLoginId, actorName, automatic = false, lang = "ko" }: ActorNameProps) {
  const t = getMessages(lang);
  if (automatic) return <>{t.history.systemActor}</>;
  if (!actorLoginId) return <>{t.history.deletedAccount}</>;
  return (
    <>
      {actorName && <span>{actorName}</span>}
      <span className="font-mono">{actorName ? `(${actorLoginId})` : actorLoginId}</span>
    </>
  );
}
