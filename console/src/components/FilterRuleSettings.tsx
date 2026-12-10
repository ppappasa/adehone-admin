import { useCallback, useEffect, useState } from "react";
import { ChevronDown, ChevronRight, Trash2 } from "lucide-react";
import {
  ApiClientError,
  type AdminApiClient,
  type ApiSecretScanAction,
  type ApiSecretScanAllowKind,
  type ApiSecretScanMatchType,
  type SecretScanAllowEntryDto,
  type SecretScanRuleDto,
  type SecretScanRuleListResponse,
  type SecretScanRuleUpdateRequest,
  type SecretScanTestResponse,
} from "../lib/api-client";
import { describeFailure, errorMessage, type Failure } from "../lib/admin-errors";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { ActionConfirmModal } from "./ActionConfirmModal";
import { BusyButton } from "./BusyButton";
import { FilterMenu } from "./FilterMenu";
import { InfoTip } from "./InfoTip";
import { ToggleSwitch } from "./ToggleSwitch";
import { MUTED_CHIP } from "./chips";

export interface FilterRuleSettingsProps {
  api: AdminApiClient;
  /** System administrators change rules; skill administrators only read and test them. */
  canEdit: boolean;
  lang?: ConsoleLanguage;
  onError: (failure: Failure) => void;
}

/** What a rule that is on does; off is the switch beside them. */
const CHOICES: ApiSecretScanAction[] = ["REJECT", "WARN"];
const STRENGTH: Record<ApiSecretScanAction, number> = {
  REJECT: 2,
  WARN: 1,
  OFF: 0,
};

/** Catches a password assignment only when it carries a value (no `${…}`, `<…>` or blank). */
export const PASSWORD_REGEX_EXAMPLE = `(?i)password\\s*[:=]\\s*["']?[^\\s"'$<]{6,}`;

/** Shared look of inputs and selects. Each use sets its own width. */
const INPUT =
  "rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-2.5 py-1.5 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none disabled:opacity-60";
const BUTTON =
  "whitespace-nowrap rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] px-3 py-1.5 text-[12px] font-semibold text-[var(--text-primary)] hover:bg-[var(--surface-hover)] disabled:opacity-40";
const QUIET =
  "inline-flex items-center gap-1 whitespace-nowrap rounded-[var(--radius-sm)] px-1.5 py-1 text-[12px] font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)] disabled:opacity-40";

interface Draft {
  mode: "add" | "edit";
  /** The rule being edited. */
  rule?: SecretScanRuleDto;
  name: string;
  matchType: ApiSecretScanMatchType;
  caseInsensitive: boolean;
  pattern: string;
  description: string;
  action: ApiSecretScanAction;
}

type Pending =
  | { type: "action"; rule: SecretScanRuleDto; to: ApiSecretScanAction }
  | { type: "allow"; rule: SecretScanRuleDto; allow: SecretScanAllowEntryDto[] }
  | { type: "save"; draft: Draft }
  | { type: "delete"; rule: SecretScanRuleDto };

function emptyDraft(): Draft {
  return {
    mode: "add",
    name: "",
    matchType: "TEXT",
    caseInsensitive: true,
    pattern: "",
    description: "",
    action: "WARN",
  };
}

/** Settings > Filter rules: what the secret scan looks for at finalization and what a match does. */
export function FilterRuleSettings({
  api,
  canEdit,
  lang = "ko",
  onError,
}: FilterRuleSettingsProps) {
  const [list, setList] = useState<SecretScanRuleListResponse | null>(null);
  const [expanded, setExpanded] = useState<string | null>(null);
  const [allowDraft, setAllowDraft] = useState<SecretScanAllowEntryDto[]>([]);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [pending, setPending] = useState<Pending | null>(null);
  const [modalError, setModalError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const t = getMessages(lang).filterRules;
  const common = getMessages(lang).common;

  const load = useCallback(async () => {
    try {
      setList(await api.listSecretScanRules());
    } catch (e) {
      onError(describeFailure(e, t.loadFailed, lang));
    }
  }, [api, lang, onError, t.loadFailed]);

  useEffect(() => {
    void load();
  }, [load]);

  function toggle(rule: SecretScanRuleDto) {
    if (expanded === rule.id) {
      setExpanded(null);
    } else {
      setExpanded(rule.id);
      setAllowDraft(rule.allow.map((entry) => ({ ...entry })));
    }
  }

  function choose(next: Pending) {
    setModalError(null);
    setPending(next);
  }

  function openEditor(next: Draft) {
    setExpanded(null);
    setDraft(next);
  }

  function failureTitle(p: Pending): string {
    switch (p.type) {
      case "action":
      case "allow":
        return t.changeFailed(p.rule.name);
      case "delete":
        return t.deleteFailed(p.rule.name);
      case "save":
        return p.draft.rule ? t.changeFailed(p.draft.rule.name) : t.createFailed;
    }
  }

  async function apply(p: Pending, reason: string) {
    switch (p.type) {
      case "action":
        await api.updateSecretScanRule(p.rule.id, {
          version: p.rule.version,
          reason,
          action: p.to,
        });
        return;
      case "allow":
        await api.updateSecretScanRule(p.rule.id, {
          version: p.rule.version,
          reason,
          allow: p.allow,
        });
        return;
      case "delete":
        await api.deleteSecretScanRule(p.rule.id, p.rule.version, reason);
        return;
      case "save": {
        const d = p.draft;
        if (d.mode === "edit" && d.rule) {
          const body: SecretScanRuleUpdateRequest = {
            version: d.rule.version,
            reason,
          };
          if (d.name.trim() !== d.rule.name) body.name = d.name.trim();
          if (d.pattern !== d.rule.pattern) body.pattern = d.pattern;
          if (d.matchType !== d.rule.matchType) body.matchType = d.matchType;
          if (d.caseInsensitive !== d.rule.caseInsensitive)
            body.caseInsensitive = d.caseInsensitive;
          if (d.description.trim() !== d.rule.description) body.description = d.description.trim();
          await api.updateSecretScanRule(d.rule.id, body);
        } else {
          await api.createSecretScanRule({
            name: d.name.trim(),
            pattern: d.pattern,
            matchType: d.matchType,
            caseInsensitive: d.caseInsensitive,
            description: d.description.trim() || null,
            action: d.action,
            allow: [],
            reason,
          });
        }
      }
    }
  }

  async function confirm(payload: { reason: string; reauthPassword: string }) {
    if (!pending) return;
    setBusy(true);
    setModalError(null);
    try {
      await api.reauth(payload.reauthPassword);
      await apply(pending, payload.reason);
      if (pending.type === "save") setDraft(null);
      if (pending.type === "delete" && expanded === pending.rule.id) setExpanded(null);
      setPending(null);
      await load();
    } catch (e) {
      // The rule changed or went away meanwhile: show the current rules instead.
      if (e instanceof ApiClientError && (e.status === 409 || e.status === 404)) {
        const title = failureTitle(pending);
        setPending(null);
        onError(describeFailure(e, title, lang));
        await load();
      } else {
        setModalError(errorMessage(e, common.requestFailed, lang));
      }
    } finally {
      setBusy(false);
    }
  }

  const modal = pending ? describePending(pending) : null;

  function describePending(p: Pending) {
    switch (p.type) {
      case "action":
        return {
          title: t.actionTitle,
          description: t.actionDesc(
            p.rule.name,
            t.actions[p.rule.action].label,
            t.actions[p.to].label
          ),
          warning: STRENGTH[p.to] < STRENGTH[p.rule.action] ? t.lowerWarning : undefined,
          confirmLabel: t.confirm,
          destructive: false,
        };
      case "allow":
        return {
          title: t.allowConfirmTitle,
          description: t.allowConfirmDesc(p.rule.name, p.allow.length),
          warning: p.allow.length > p.rule.allow.length ? t.lowerWarning : undefined,
          confirmLabel: t.confirm,
          destructive: false,
        };
      case "delete":
        return {
          title: t.deleteTitle,
          description: t.deleteDesc(p.rule.name),
          warning: undefined,
          confirmLabel: t.deleteConfirm,
          destructive: true,
        };
      case "save":
        return {
          title: p.draft.rule ? t.updateTitle : t.createTitle,
          description: p.draft.rule
            ? t.updateDesc(p.draft.rule.name)
            : t.createDesc(p.draft.name.trim()),
          warning: undefined,
          confirmLabel: t.confirm,
          destructive: false,
        };
    }
  }

  const builtin = list?.items.filter((r) => r.kind === "BUILTIN") ?? [];
  const custom = list?.items.filter((r) => r.kind === "CUSTOM") ?? [];
  const full = list !== null && list.items.length >= list.maxRules;

  function renderRule(rule: SecretScanRuleDto) {
    const open = expanded === rule.id;
    return (
      <li key={rule.id} className="px-4 py-3.5" data-testid={`filter-rule-${rule.id}`}>
        <div className="flex items-start justify-between gap-4">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[13px] font-semibold text-[var(--text-primary)]">
                {rule.name}
              </span>
              {rule.kind === "CUSTOM" && (
                <span className={MUTED_CHIP}>
                  {t.matchTypes[rule.matchType]} ·{" "}
                  {rule.caseInsensitive ? t.caseInsensitive : t.caseSensitive}
                </span>
              )}
            </div>
            {rule.description && (
              <p className="mt-0.5 text-[12px] text-[var(--text-muted)]">{rule.description}</p>
            )}
            {rule.kind === "CUSTOM" && (
              <code className="mt-1 block whitespace-pre-wrap break-all font-mono text-[11.5px] text-[var(--text-secondary)]">
                {rule.pattern}
              </code>
            )}
          </div>
          <ActionSwitch
            rule={rule}
            disabled={!canEdit || busy}
            lang={lang}
            onChoose={(to) => choose({ type: "action", rule, to })}
          />
        </div>
        <div className="mt-2 flex flex-wrap items-center gap-1">
          <button type="button" aria-expanded={open} onClick={() => toggle(rule)} className={QUIET}>
            {open ? (
              <ChevronDown className="h-3.5 w-3.5" aria-hidden="true" />
            ) : (
              <ChevronRight className="h-3.5 w-3.5" aria-hidden="true" />
            )}
            <span>{open ? t.hideDetails : canEdit ? t.editExceptions : t.viewExceptions}</span>
            {rule.allow.length > 0 && (
              <span className="tabular-nums text-[var(--text-muted)]">({rule.allow.length})</span>
            )}
          </button>
          {canEdit && rule.kind === "CUSTOM" && (
            <>
              <button
                type="button"
                disabled={busy}
                onClick={() =>
                  openEditor({
                    mode: "edit",
                    rule,
                    name: rule.name,
                    matchType: rule.matchType,
                    caseInsensitive: rule.caseInsensitive,
                    pattern: rule.pattern,
                    description: rule.description,
                    action: rule.action,
                  })
                }
                className={QUIET}
              >
                {t.edit}
              </button>
              <button
                type="button"
                disabled={busy}
                onClick={() => choose({ type: "delete", rule })}
                className={`${QUIET} text-[var(--status-danger)]`}
              >
                {t.remove}
              </button>
            </>
          )}
        </div>
        {open && (
          <div className="mt-3 space-y-4 rounded-[var(--radius-md)] border border-[var(--border-soft)] bg-[var(--surface-subtle)] p-3">
            <AllowListEditor
              entries={allowDraft}
              disabled={!canEdit || busy}
              lang={lang}
              onChange={setAllowDraft}
              onSave={
                canEdit ? () => choose({ type: "allow", rule, allow: allowDraft }) : undefined
              }
              changed={JSON.stringify(allowDraft) !== JSON.stringify(rule.allow)}
            />
          </div>
        )}
      </li>
    );
  }

  return (
    <div>
      <section aria-label={t.builtinTitle}>
        <div className="mb-1.5 flex items-center justify-between gap-2">
          <h3 className="text-[12px] font-semibold text-[var(--text-muted)]">{t.builtinTitle}</h3>
          <ActionColumnHeading lang={lang} />
        </div>
        <ul className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
          {builtin.map(renderRule)}
        </ul>
      </section>

      <section aria-label={t.customTitle} className="mt-5">
        <div className="mb-1.5 flex items-center justify-between gap-2">
          <h3 className="text-[12px] font-semibold text-[var(--text-muted)]">{t.customTitle}</h3>
          {canEdit && (
            <button
              type="button"
              aria-label={t.addAria}
              disabled={busy || full || draft !== null}
              onClick={() => openEditor(emptyDraft())}
              className={BUTTON}
            >
              {t.add}
            </button>
          )}
        </div>
        {draft && (
          <RuleEditor
            api={api}
            draft={draft}
            busy={busy}
            lang={lang}
            onChange={setDraft}
            onCancel={() => setDraft(null)}
            onSave={() => choose({ type: "save", draft })}
            onError={onError}
          />
        )}
        {/* Without custom rules the section shows only its title and the add button. */}
        {custom.length > 0 && (
          <ul className="divide-y divide-[var(--border-soft)] rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)]">
            {custom.map(renderRule)}
          </ul>
        )}
      </section>

      {pending && modal && (
        <ActionConfirmModal
          title={modal.title}
          description={modal.description}
          warning={modal.warning}
          confirmLabel={modal.confirmLabel}
          destructive={modal.destructive}
          requireReason
          requireReauth
          submitting={busy}
          errorMessage={modalError}
          lang={lang}
          onCancel={() => setPending(null)}
          onConfirm={confirm}
        />
      )}
    </div>
  );
}

/**
 * "? 필터 동작" above the column of action controls. Pressing it opens a card that says once what
 * block, warn and the switch do, instead of repeating it on every rule.
 */
function ActionColumnHeading({ lang }: { lang: ConsoleLanguage }) {
  const t = getMessages(lang).filterRules;
  return (
    <InfoTip label={t.actionColumn} align="end">
      <ul className="space-y-1.5">
        {(["REJECT", "WARN", "OFF"] as const).map((action) => (
          <li key={action}>
            <span className="font-semibold text-[var(--text-primary)]">
              {t.legend[action].label}
            </span>
            {" · "}
            {t.legend[action].hint}
          </li>
        ))}
      </ul>
    </InfoTip>
  );
}

/** The action a rule gets when it is switched on: built-in rules block, custom rules warn. */
function onAction(rule: SecretScanRuleDto): ApiSecretScanAction {
  return rule.kind === "BUILTIN" ? "REJECT" : "WARN";
}

/**
 * Block or warn, and a switch that turns the rule on or off. While the rule is off the choice is
 * disabled and shows what switching it on will use.
 */
function ActionSwitch({
  rule,
  disabled,
  lang,
  onChoose,
}: {
  rule: SecretScanRuleDto;
  disabled: boolean;
  lang: ConsoleLanguage;
  onChoose: (action: ApiSecretScanAction) => void;
}) {
  const t = getMessages(lang).filterRules;
  const on = rule.action !== "OFF";
  const shown = on ? rule.action : onAction(rule);
  return (
    <div className="flex shrink-0 items-center gap-3">
      <div
        role="radiogroup"
        aria-label={t.actionGroupAria(rule.name)}
        aria-disabled={!on || disabled}
        className={`inline-flex items-center gap-0.5 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] p-0.5 ${
          on ? "" : "opacity-50"
        }`}
      >
        {CHOICES.map((action) => {
          const checked = shown === action;
          return (
            <button
              key={action}
              type="button"
              role="radio"
              aria-checked={checked}
              disabled={disabled || !on}
              onClick={() => {
                if (!checked) onChoose(action);
              }}
              className={`whitespace-nowrap rounded-[var(--radius-sm)] border px-3 py-0.5 text-[12px] leading-4 disabled:cursor-default ${
                checked
                  ? "border-[var(--border-default)] bg-[var(--surface-sheet)] font-semibold text-[var(--text-primary)]"
                  : "border-transparent text-[var(--text-secondary)] enabled:hover:text-[var(--text-primary)]"
              }`}
            >
              {t.actions[action].label}
            </button>
          );
        })}
      </div>
      <ToggleSwitch
        checked={on}
        disabled={disabled}
        ariaLabel={t.switchAria(rule.name)}
        onChange={(next) => onChoose(next ? onAction(rule) : "OFF")}
      />
    </div>
  );
}

function AllowListEditor({
  entries,
  disabled,
  changed,
  lang,
  onChange,
  onSave,
}: {
  entries: SecretScanAllowEntryDto[];
  disabled: boolean;
  changed: boolean;
  lang: ConsoleLanguage;
  onChange: (entries: SecretScanAllowEntryDto[]) => void;
  onSave?: () => void;
}) {
  const t = getMessages(lang).filterRules;
  const update = (index: number, patch: Partial<SecretScanAllowEntryDto>) =>
    onChange(entries.map((e, i) => (i === index ? { ...e, ...patch } : e)));
  const valid = entries.every((e) => e.value.length > 0 && e.value.length <= 500);
  return (
    <div>
      <div className="text-[12px] font-semibold text-[var(--text-primary)]">{t.allowTitle}</div>
      <div className="mt-1 space-y-1 text-[12px] text-[var(--text-secondary)]">
        <p>{t.allowHelpIntro}</p>
        <ul className="space-y-0.5 pl-1">
          {(["VALUE", "PATH"] as const).map((kind) => (
            <li key={kind}>
              <span className="font-semibold text-[var(--text-primary)]">{t.allowKinds[kind]}</span>
              {" · "}
              {t.allowHelpKinds[kind]}
            </li>
          ))}
        </ul>
      </div>
      {entries.length > 0 && (
        <ul className="mt-2 space-y-1.5">
          {entries.map((entry, index) => (
            <li key={index} className="flex items-center gap-2">
              <div className="shrink-0">
                <FilterMenu<ApiSecretScanAllowKind>
                  menuLabel={t.allowKindAria}
                  value={entry.kind}
                  options={[
                    { value: "VALUE", label: t.allowKinds.VALUE },
                    { value: "PATH", label: t.allowKinds.PATH },
                  ]}
                  onChange={(kind) => update(index, { kind })}
                  emphasizeChange={false}
                  disabled={disabled}
                />
              </div>
              <input
                value={entry.value}
                disabled={disabled}
                maxLength={500}
                placeholder={
                  entry.kind === "PATH" ? t.allowPathPlaceholder : t.allowValuePlaceholder
                }
                onChange={(e) => update(index, { value: e.target.value })}
                className={`${INPUT} min-w-0 flex-1 font-mono`}
              />
              <button
                type="button"
                disabled={disabled}
                aria-label={t.allowRemove}
                title={t.allowRemove}
                onClick={() => onChange(entries.filter((_, i) => i !== index))}
                className="inline-flex shrink-0 items-center justify-center rounded-[var(--radius-sm)] p-1.5 text-[var(--text-muted)] hover:bg-[var(--status-danger-soft)] hover:text-[var(--status-danger)] disabled:opacity-40"
              >
                <Trash2 className="h-3.5 w-3.5" strokeWidth={2} aria-hidden="true" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {onSave && (
        <div className="mt-2 flex gap-2">
          <button
            type="button"
            disabled={disabled || entries.length >= 50}
            onClick={() => onChange([...entries, { kind: "VALUE", value: "" }])}
            className={BUTTON}
          >
            {t.allowAdd}
          </button>
          <button
            type="button"
            disabled={disabled || !changed || !valid}
            onClick={onSave}
            className={BUTTON}
          >
            {t.allowSave}
          </button>
        </div>
      )}
    </div>
  );
}

/** Tries a pattern on a sample. Shows each match within its line, read from the local sample. */
function RuleTester({
  api,
  lang,
  pattern,
  matchType,
  caseInsensitive,
  allow,
  onError,
}: {
  api: AdminApiClient;
  lang: ConsoleLanguage;
  pattern: string;
  matchType: ApiSecretScanMatchType;
  caseInsensitive: boolean;
  allow: SecretScanAllowEntryDto[];
  onError: (failure: Failure) => void;
}) {
  const t = getMessages(lang).filterRules;
  const [sample, setSample] = useState("");
  const [path, setPath] = useState("");
  const [result, setResult] = useState<{
    sample: string;
    response: SecretScanTestResponse;
  } | null>(null);
  const [running, setRunning] = useState(false);

  async function run() {
    setRunning(true);
    try {
      const response = await api.testSecretScanPattern({
        pattern,
        matchType,
        caseInsensitive,
        allow: allow.filter((e) => e.value.length > 0),
        sample,
        path: path.trim() || null,
      });
      setResult({ sample, response });
    } catch (e) {
      setResult(null);
      onError(describeFailure(e, t.testFailed, lang));
    } finally {
      setRunning(false);
    }
  }

  const lines = result ? result.sample.split(/\r?\n/) : [];
  return (
    <div>
      <div className="text-[12px] font-semibold text-[var(--text-primary)]">{t.testTitle}</div>
      <p className="mt-0.5 text-[11.5px] text-[var(--text-muted)]">{t.testHelp}</p>
      <label className="mt-2 block text-[11.5px] text-[var(--text-muted)]">
        {t.testSampleLabel}
        <textarea
          rows={4}
          value={sample}
          onChange={(e) => setSample(e.target.value)}
          className={`${INPUT} mt-1 w-full font-mono`}
        />
      </label>
      <div className="mt-2 flex items-end gap-2">
        <label className="block flex-1 text-[11.5px] text-[var(--text-muted)]">
          {t.testPathLabel}
          <input
            value={path}
            onChange={(e) => setPath(e.target.value)}
            placeholder="skills/example/scripts/run.sh"
            className={`${INPUT} mt-1 w-full font-mono`}
          />
        </label>
        <BusyButton
          onClick={() => void run()}
          disabled={running || pattern.trim().length === 0 || sample.length === 0}
          busy={running}
          busyText={t.testRun}
          className={BUTTON}
        >
          {t.testRun}
        </BusyButton>
      </div>
      {result && (
        <div className="mt-2 text-[12px]" aria-live="polite">
          <p className="text-[var(--text-secondary)]">
            {result.response.matches.length === 0
              ? t.testNoMatch
              : t.testResult(result.response.matches.length, result.response.truncated)}
          </p>
          <ul className="mt-1 space-y-1">
            {result.response.matches.map((m, i) => {
              const line = lines[m.line - 1] ?? "";
              return (
                <li key={i} className="flex items-baseline gap-2">
                  <span className="w-[44px] shrink-0 tabular-nums text-[var(--text-muted)]">
                    {t.lineLabel(m.line)}
                  </span>
                  <code className="min-w-0 flex-1 whitespace-pre-wrap break-all font-mono text-[11.5px] text-[var(--text-secondary)]">
                    {line.slice(0, m.start)}
                    <mark className="rounded-[2px] bg-[var(--status-warn-soft)] text-[var(--text-primary)]">
                      {line.slice(m.start, m.end)}
                    </mark>
                    {line.slice(m.end)}
                  </code>
                  {m.allowed && <span className={MUTED_CHIP}>{t.testAllowed}</span>}
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </div>
  );
}

function RuleEditor({
  api,
  draft,
  busy,
  lang,
  onChange,
  onCancel,
  onSave,
  onError,
}: {
  api: AdminApiClient;
  draft: Draft;
  busy: boolean;
  lang: ConsoleLanguage;
  onChange: (draft: Draft) => void;
  onCancel: () => void;
  onSave: () => void;
  onError: (failure: Failure) => void;
}) {
  const t = getMessages(lang).filterRules;
  const set = (patch: Partial<Draft>) => onChange({ ...draft, ...patch });
  const ready =
    draft.name.trim().length > 0 &&
    draft.name.trim().length <= 100 &&
    draft.pattern.trim().length > 0 &&
    draft.pattern.length <= 500 &&
    draft.description.trim().length <= 500;
  const title = draft.mode === "edit" ? t.editorEditTitle : t.editorAddTitle;
  return (
    <section
      aria-label={title}
      className="mb-3 space-y-3 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] p-4"
    >
      <h4 className="text-[13px] font-semibold text-[var(--text-primary)]">{title}</h4>
      <label className="block text-[12px] text-[var(--text-muted)]">
        {t.nameLabel}
        <input
          value={draft.name}
          maxLength={100}
          onChange={(e) => set({ name: e.target.value })}
          className={`${INPUT} mt-1 w-full`}
        />
      </label>
      <div className="flex flex-wrap items-end gap-3">
        <div className="text-[12px] text-[var(--text-muted)]">
          <div className="mb-1">{t.matchTypeLabel}</div>
          <FilterMenu<ApiSecretScanMatchType>
            menuLabel={t.matchTypeLabel}
            value={draft.matchType}
            options={[
              { value: "TEXT", label: t.matchTypes.TEXT },
              { value: "REGEX", label: t.matchTypes.REGEX },
            ]}
            onChange={(matchType) => set({ matchType })}
            emphasizeChange={false}
          />
        </div>
        <label className="flex items-center gap-1.5 pb-1.5 text-[12px] text-[var(--text-secondary)]">
          <input
            type="checkbox"
            checked={draft.caseInsensitive}
            onChange={(e) => set({ caseInsensitive: e.target.checked })}
          />
          {t.caseInsensitive}
        </label>
        <button
          type="button"
          onClick={() =>
            set({
              matchType: "REGEX",
              caseInsensitive: false,
              pattern: PASSWORD_REGEX_EXAMPLE,
            })
          }
          className={`${QUIET} mb-0.5`}
        >
          {t.regexExample}
        </button>
      </div>
      <label className="block text-[12px] text-[var(--text-muted)]">
        {t.patternLabel}
        <input
          value={draft.pattern}
          maxLength={500}
          onChange={(e) => set({ pattern: e.target.value })}
          className={`${INPUT} mt-1 w-full font-mono`}
        />
      </label>
      <p className="text-[11.5px] text-[var(--text-muted)]">
        {draft.matchType === "REGEX" ? t.regexHint : t.commonWordHint}
      </p>
      <label className="block text-[12px] text-[var(--text-muted)]">
        {t.descriptionLabel}
        <input
          value={draft.description}
          maxLength={500}
          onChange={(e) => set({ description: e.target.value })}
          className={`${INPUT} mt-1 w-full`}
        />
      </label>
      {draft.mode !== "edit" && (
        <div className="text-[12px] text-[var(--text-muted)]">
          <div className="mb-1">{t.actionLabel}</div>
          <ActionSwitch
            rule={{
              ...placeholderRule,
              name: draft.name,
              action: draft.action,
            }}
            disabled={busy}
            lang={lang}
            onChoose={(action) => set({ action })}
          />
        </div>
      )}
      <RuleTester
        api={api}
        lang={lang}
        pattern={draft.pattern}
        matchType={draft.matchType}
        caseInsensitive={draft.caseInsensitive}
        allow={draft.rule?.allow ?? []}
        onError={onError}
      />
      <div className="flex justify-end gap-2 border-t border-[var(--border-soft)] pt-3">
        <button type="button" disabled={busy} onClick={onCancel} className={QUIET}>
          {t.cancel}
        </button>
        <button type="button" disabled={busy || !ready} onClick={onSave} className={BUTTON}>
          {t.save}
        </button>
      </div>
    </section>
  );
}

/** Stands in for a rule while the editor picks an action for one that does not exist yet. */
const placeholderRule: SecretScanRuleDto = {
  id: "",
  name: "",
  kind: "CUSTOM",
  pattern: "",
  matchType: "TEXT",
  caseInsensitive: true,
  description: "",
  action: "WARN",
  allow: [],
  createdAt: "",
  updatedAt: "",
  version: 0,
};
