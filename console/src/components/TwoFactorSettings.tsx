import { useCallback, useEffect, useState } from "react";
import { ApiClientError, type AdminApiClient, type AdminTwoFactorSettingsDto } from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { ToggleSwitch } from "./ToggleSwitch";

export interface TwoFactorSettingsProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

/** What a switch changes: a verification method, or the device requirement of ADR-0050. */
type Target = "app" | "device";

/**
 * `설정 > 인증`: the `기기` section (`기기 등록 필수`, ADR-0050 decision 9) above the methods that
 * can confirm who someone is (ADR-0049 decision 11). One row per method; today only `app` exists,
 * and text message and email rows join that list with issue #93.
 *
 * Switching a method on is applied at once; the screen shows what the server confirmed. Switching
 * a method off asks for a reason and the password first, because it ends other people's waiting
 * requests. The device requirement asks for the password both ways and for a reason when it is
 * switched off, because it decides who can sign in at all.
 */
export function TwoFactorSettings({ api, lang = "ko", onError }: TwoFactorSettingsProps) {
  const t = getMessages(lang);
  const s = t.settings;
  const [settings, setSettings] = useState<AdminTwoFactorSettingsDto | null>(null);
  /** The choice waiting for a reason and a password, or for the password alone. */
  const [asking, setAsking] = useState<{ target: Target; enabled: boolean } | null>(null);
  const [saving, setSaving] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setSettings(await api.getTwoFactorSettings());
    } catch (e) {
      onError(describeFailure(e, s.twoFactorLoadFailed, lang));
    }
  }, [api, lang, onError, s.twoFactorLoadFailed]);

  useEffect(() => {
    void load();
  }, [load]);

  if (!settings) return null;

  /** Every method with its value once `method` is set to `enabled`. */
  function methodsWith(current: AdminTwoFactorSettingsDto, method: string, enabled: boolean) {
    return current.methods.map((m) => ({
      method: m.method,
      enabled: m.method === method ? enabled : m.enabled,
    }));
  }

  async function change(target: Target, enabled: boolean, reason?: string) {
    if (!settings) return;
    setSettings(
      target === "device"
        ? await api.updateTwoFactorSettings(
            settings.version,
            methodsWith(settings, "app", settings.methods.find((m) => m.method === "app")?.enabled ?? true),
            reason,
            enabled
          )
        : await api.updateTwoFactorSettings(
            settings.version,
            methodsWith(settings, "app", enabled),
            reason
          )
    );
  }

  async function toggle(target: Target, enabled: boolean) {
    if (saving) return;
    // The device requirement always asks first, and so does any switch-off.
    if (!enabled || target === "device") {
      setModalError(null);
      setAsking({ target, enabled });
      return;
    }
    setSaving(true);
    try {
      await change(target, enabled);
    } catch (e) {
      if (e instanceof ApiClientError && e.body.code === "reauth_required") {
        setModalError(null);
        setAsking({ target, enabled });
      } else {
        onError(describeFailure(e, s.twoFactorSaveFailed, lang));
        if (e instanceof ApiClientError && e.status === 409) await load();
      }
    } finally {
      setSaving(false);
    }
  }

  async function confirm(payload: { reason: string; reauthPassword: string }) {
    if (!asking || saving) return;
    setSaving(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      await change(asking.target, asking.enabled, asking.enabled ? undefined : payload.reason);
      setAsking(null);
    } catch (e) {
      if (e instanceof ApiClientError && e.status === 409) {
        setAsking(null);
        onError(describeFailure(e, s.twoFactorSaveFailed, lang));
        await load();
      } else {
        setModalError(errorMessage(e, t.common.requestFailed, lang));
      }
    } finally {
      setSaving(false);
    }
  }

  const device = settings.device;
  const modal = asking
    ? asking.target === "device"
      ? asking.enabled
        ? {
            title: s.deviceRequiredOnTitle,
            description: s.deviceRequiredOnDesc(device.unregisteredAccounts),
            confirm: s.deviceRequiredOnConfirm,
          }
        : {
            title: s.deviceRequiredOffTitle,
            description: s.deviceRequiredOffDesc,
            confirm: s.deviceRequiredOffConfirm,
          }
      : asking.enabled
        ? { title: s.twoFactorOnTitle, description: s.twoFactorOnDesc, confirm: s.twoFactorOnConfirm }
        : { title: s.twoFactorOffTitle, description: s.twoFactorOffDesc, confirm: s.twoFactorOffConfirm }
    : null;

  return (
    <div data-testid="two-factor-settings" className="space-y-5">
      {!device.required && (
        <p
          role="note"
          data-testid="device-required-off-note"
          className="rounded-[var(--radius-sm)] border border-[var(--status-warn)] bg-[var(--status-warn-soft)] px-3 py-2 text-[12.5px] text-[var(--text-primary)]"
        >
          {s.deviceRequiredOffNote}
        </p>
      )}

      <section aria-labelledby="two-factor-device-section" className="space-y-2">
        <h3
          id="two-factor-device-section"
          className="text-[12px] font-semibold text-[var(--text-muted)]"
        >
          {s.twoFactorDeviceSection}
        </h3>
        <div className="rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
          <div className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]">
            <div className="min-w-0">
              <p id="two-factor-device-required" className="font-semibold text-[var(--text-primary)]">
                {s.deviceRequiredLabel}
              </p>
              <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                {s.deviceRequiredHelp(device.registeredAccounts, device.unregisteredAccounts)}
              </p>
            </div>
            <ToggleSwitch
              checked={device.required}
              labelledBy="two-factor-device-required"
              disabled={saving}
              onChange={(next) => void toggle("device", next)}
            />
          </div>
        </div>
      </section>

      <section aria-labelledby="two-factor-method-section" className="space-y-2">
        <h3
          id="two-factor-method-section"
          className="text-[12px] font-semibold text-[var(--text-muted)]"
        >
          {s.twoFactorMethodSection}
        </h3>
        <div className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
          {settings.methods.map((method) => {
            // Only `app` exists today; a method this console does not know is not drawn.
            if (method.method !== "app") return null;
            const labelId = `two-factor-${method.method}`;
            return (
              <div
                key={method.method}
                className="flex items-center justify-between gap-4 px-4 py-3.5 text-[13px]"
              >
                <div className="min-w-0">
                  <p id={labelId} className="font-semibold text-[var(--text-primary)]">
                    {s.twoFactorAppLabel}
                  </p>
                  <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">
                    {method.available ? s.twoFactorAppHelp : s.twoFactorUnavailable}
                  </p>
                </div>
                <ToggleSwitch
                  checked={method.enabled}
                  labelledBy={labelId}
                  disabled={saving || !method.available}
                  onChange={(next) => void toggle("app", next)}
                />
              </div>
            );
          })}
        </div>
      </section>

      {asking && modal && (
        <ActionConfirmModal
          title={modal.title}
          description={modal.description}
          confirmLabel={modal.confirm}
          destructive={!asking.enabled}
          requireReason={!asking.enabled}
          requireReauth
          submitting={saving}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setAsking(null)}
          onConfirm={confirm}
        />
      )}
    </div>
  );
}
