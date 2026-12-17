import { useEffect, useId, useRef, useState } from "react";
import { Search, UserCheck, X } from "lucide-react";
import type { AdminApiClient, GroupCandidateDto } from "../lib/api-client";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";

const DEBOUNCE_MS = 180;

export interface CandidateSearchInputProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  /** When set, queries `/admin/api/groups/{groupId}/member-candidates` (admins & group leaders). Otherwise searches `ACTIVE` users directly (admins only). */
  groupId?: string;
  excludeMembers?: boolean;
  label: string;
  placeholder?: string;
  selected: GroupCandidateDto | null;
  unavailable?: (candidate: GroupCandidateDto) => string | null;
  onSelect: (candidate: GroupCandidateDto | null) => void;
}

type Results =
  | { state: "loading" }
  | { state: "failed" }
  | { state: "done"; items: GroupCandidateDto[] };

/** Picks one `ACTIVE` user for group leader or member assignment. */
export function CandidateSearchInput({
  api,
  lang = "ko",
  groupId,
  excludeMembers = false,
  label,
  placeholder,
  selected,
  unavailable,
  onSelect,
}: CandidateSearchInputProps) {
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(false);
  const [results, setResults] = useState<Results>({ state: "loading" });
  const [active, setActive] = useState(-1);
  const seq = useRef(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const refocus = useRef(false);
  const listId = useId();
  const t = getMessages(lang);

  const items = results.state === "done" ? results.items : [];
  const checkUnavailable = (c: GroupCandidateDto) => (unavailable ? unavailable(c) : null);
  const selectable = items.flatMap((c, index) => (checkUnavailable(c) ? [] : [index]));

  useEffect(() => {
    if (!open) return;
    const mine = ++seq.current;
    setResults({ state: "loading" });
    setActive(-1);
    const timer = window.setTimeout(() => {
      api
        .searchGroupCandidates(groupId, { q: query.trim() || undefined, excludeMembers })
        .then((res) => {
          if (mine !== seq.current) return;
          setResults({ state: "done", items: res.items });
        })
        .catch(() => {
          if (mine === seq.current) setResults({ state: "failed" });
        });
    }, DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [api, excludeMembers, groupId, open, query]);

  useEffect(() => {
    if (!selected && refocus.current) {
      refocus.current = false;
      inputRef.current?.focus();
    }
  }, [selected]);

  function choose(c: GroupCandidateDto) {
    if (checkUnavailable(c)) return;
    setOpen(false);
    setQuery("");
    onSelect(c);
  }

  function move(step: 1 | -1) {
    if (selectable.length === 0) return;
    const at = selectable.indexOf(active);
    const next = at < 0 ? (step === 1 ? 0 : selectable.length - 1) : at + step;
    setActive(selectable[(next + selectable.length) % selectable.length]!);
  }

  if (selected) {
    return (
      <span className="flex min-w-0 flex-1 items-center gap-2 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-2.5 py-1.5 text-[12.5px]">
        <UserCheck
          className="h-3.5 w-3.5 shrink-0 text-[var(--status-ok)]"
          strokeWidth={2.1}
          aria-hidden="true"
        />
        <span className="min-w-0 flex-1 truncate text-[var(--text-primary)]">
          {selected.name}{" "}
          <span className="font-mono text-[var(--text-muted)]">({selected.loginId})</span>
        </span>
        <button
          type="button"
          aria-label={t.userSearch.clearAria(label)}
          onClick={() => {
            refocus.current = true;
            onSelect(null);
          }}
          className="rounded-[var(--radius-sm)] p-0.5 text-[var(--text-muted)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
        >
          <X className="h-3.5 w-3.5" aria-hidden="true" />
        </button>
      </span>
    );
  }

  const activeId = active >= 0 ? `${listId}-${active}` : undefined;

  return (
    <div className="relative min-w-0 flex-1">
      <Search
        className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-[var(--text-muted)]"
        aria-hidden="true"
      />
      <input
        ref={inputRef}
        type="text"
        role="combobox"
        aria-label={label}
        aria-expanded={open}
        aria-controls={listId}
        aria-activedescendant={activeId}
        placeholder={placeholder ?? t.groups.candidateSearchPlaceholder}
        value={query}
        onFocus={() => setOpen(true)}
        onBlur={() => window.setTimeout(() => setOpen(false), 120)}
        onChange={(e) => {
          setQuery(e.target.value);
          setOpen(true);
        }}
        onKeyDown={(e) => {
          if (isImeComposing(e)) return;
          if (e.key === "ArrowDown") {
            e.preventDefault();
            if (!open) setOpen(true);
            else move(1);
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            if (open) move(-1);
          } else if (e.key === "Enter" && open && active >= 0 && items[active]) {
            e.preventDefault();
            choose(items[active]!);
          } else if (e.key === "Escape" && open) {
            e.preventDefault();
            setOpen(false);
          }
        }}
        className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-2.5 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
      />
      {open && (
        <div
          id={listId}
          role="listbox"
          aria-label={t.userSearch.listAria(label)}
          className="absolute left-0 right-0 z-30 mt-1 max-h-56 overflow-y-auto rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1 shadow-md"
        >
          {results.state === "loading" && (
            <div className="px-3 py-2 text-[12px] text-[var(--text-muted)]">
              {t.groups.candidateSearching}
            </div>
          )}
          {results.state === "failed" && (
            <div className="px-3 py-2 text-[12px] text-[var(--status-danger)]">
              {t.groups.candidateFailed}
            </div>
          )}
          {results.state === "done" && items.length === 0 && (
            <div className="px-3 py-2 text-[12px] text-[var(--text-muted)]">
              {t.groups.candidateEmpty}
            </div>
          )}
          {results.state === "done" &&
            items.map((c, index) => {
              const reason = checkUnavailable(c);
              const isHighlighted = index === active;
              return (
                <button
                  key={c.id}
                  id={`${listId}-${index}`}
                  type="button"
                  role="option"
                  aria-selected={isHighlighted}
                  aria-disabled={reason !== null}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    if (!reason) choose(c);
                  }}
                  className={`flex w-full items-center justify-between gap-2 px-3 py-1.5 text-left text-[12px] ${
                    reason
                      ? "cursor-not-allowed text-[var(--text-muted)] opacity-60"
                      : isHighlighted
                        ? "bg-[var(--surface-hover)] text-[var(--text-primary)]"
                        : "text-[var(--text-primary)] hover:bg-[var(--surface-hover)]"
                  }`}
                >
                  <span className="min-w-0 truncate">
                    {c.name}{" "}
                    <span className="font-mono text-[var(--text-muted)]">({c.loginId})</span>
                  </span>
                  {reason && <span className="shrink-0 text-[11px]">{reason}</span>}
                </button>
              );
            })}
        </div>
      )}
    </div>
  );
}
