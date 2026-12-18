import { useEffect, useState } from "react";
import type { AdminApiClient, AdminSystemStatusResponse } from "../lib/api-client";
import { describeFailure, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";

export interface ServerInfoSettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

/**
 * The server's version, active master key and storage engine, read when the page opens. Nothing
 * here can be changed; the values come from the server as they are (issue #64).
 */
export function ServerInfoSettings({ api, lang = "ko", onError }: ServerInfoSettingsProps) {
  const t = getMessages(lang).settings;
  const [status, setStatus] = useState<AdminSystemStatusResponse | null>(null);

  useEffect(() => {
    let active = true;
    api.getSystemStatus().then(
      (res) => active && setStatus(res),
      (e) => active && onError(describeFailure(e, t.serverInfoLoadFailed, lang))
    );
    return () => {
      active = false;
    };
  }, [api, lang, onError, t.serverInfoLoadFailed]);

  if (status === null) return null;

  const rows = [
    { label: t.serverVersionLabel, help: t.serverVersionHelp, value: `v${status.serverVersion}` },
    { label: t.masterKeyLabel, help: t.masterKeyHelp, value: status.masterKeyKid },
    { label: t.storageLabel, help: t.storageHelp, value: status.dbEngine },
    {
      label: t.clientAddressLabel,
      help: t.clientAddressHelp,
      value:
        status.trustedProxies.length === 0
          ? t.clientAddressDirect
          : t.clientAddressProxies(status.trustedProxies.join(", ")),
    },
  ];

  return (
    <>
      <dl
        data-testid="server-info"
        className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]"
      >
        {rows.map((row) => (
          <div key={row.label} className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
            <dt className="min-w-0">
              <span className="block font-semibold text-[var(--text-primary)]">{row.label}</span>
              <span className="mt-0.5 block text-[12px] text-[var(--text-muted)]">{row.help}</span>
            </dt>
            <dd className="min-w-0 truncate font-mono text-[12.5px] tabular-nums text-[var(--text-secondary)]">
              {row.value}
            </dd>
          </div>
        ))}
      </dl>
      {status.forwardedHeaderIgnored && (
        <p role="note" className="mt-3 text-[12px] text-[var(--text-secondary)]">
          {t.clientAddressIgnored}
        </p>
      )}
    </>
  );
}
