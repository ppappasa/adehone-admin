import { useEffect, useId, useRef, useState } from "react";
import { Search, UserCheck, X } from "lucide-react";
import type { AdminApiClient, AdminUserListItemDto } from "../lib/api-client";
import { getMessages, roleLabel, type ConsoleLanguage } from "../lib/i18n";
import { isImeComposing } from "../lib/ime";

/** Rows offered at once; typing more narrows the list. */
const SHOWN = 8;
const DEBOUNCE_MS = 200;

export interface UserSearchInputProps {
  api: AdminApiClient;
  lang?: ConsoleLanguage;
  label: string;
  selected: AdminUserListItemDto | null;
  /** Why a listed user cannot be chosen, or `null` when they can. */
  unavailable: (user: AdminUserListItemDto) => string | null;
  onSelect: (user: AdminUserListItemDto | null) => void;
}

type Results =
  | { state: "loading" }
  | { state: "failed" }
  | { state: "done"; items: AdminUserListItemDto[]; more: boolean };

/** Picks one `ACTIVE` user by name or login ID (a keyboard-operable combo box). */
export function UserSearchInput({
  api,
  lang = "ko",
  label,
  selected,
  unavailable,
  onSelect,
}: UserSearchInputProps) {
  const [query, setQuery] = useState("");
  const [open, setOpen] = useState(false);
  const [results, setResults] = useState<Results>({ state: "loading" });
  const [active, setActive] = useState(-1);
  // A late response for earlier text must not replace the current list.
  const sequence = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const refocus = useRef(false);
  const listId = useId();
  const t = getMessages(lang).userSearch;

  const items = results.state === "done" ? results.items : [];
  const selectable = items.flatMap((user, index) => (unavailable(user) ? [] : [index]));

  useEffect(() => {
    if (!open) return;
    const mine = ++sequence.current;
    setResults({ state: "loading" });
    setActive(-1);
    const timer = window.setTimeout(() => {
      api
        .listUsers({ status: "ACTIVE", q: query.trim() || undefined })
        .then((res) => {
          if (mine !== sequence.current) return;
          setResults({
            state: "done",
            items: res.items.slice(0, SHOWN),
            more: res.items.length > SHOWN || Boolean(res.nextCursor),
          });
        })
        .catch(() => {
          if (mine === sequence.current) setResults({ state: "failed" });
        });
    }, DEBOUNCE_MS);
    return () => window.clearTimeout(timer);
  }, [api, open, query]);

  // The list can open below the visible part of the sheet.
  useEffect(() => {
    if (open && results.state === "done") list.current?.scrollIntoView?.({ block: "nearest" });
  }, [open, results.state]);

  useEffect(() => {
    if (!selected && refocus.current) {
      refocus.current = false;
      input.current?.focus();
    }
  }, [selected]);

  function choose(user: AdminUserListItemDto) {
    if (unavailable(user)) return;
    setOpen(false);
    setQuery("");
    onSelect(user);
  }

  function move(step: 1 | -1) {
    if (selectable.length === 0) return;
    const at = selectable.indexOf(active);
    const next = at < 0 ? (step === 1 ? 0 : selectable.length - 1) : at + step;
    setActive(selectable[(next + selectable.length) % selectable.length]!);
  }

  if (selected) {
    return (
      <span className="flex min-w-[220px] flex-1 items-center gap-2 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-subtle)] px-2.5 py-1.5 text-[12.5px]">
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
          aria-label={t.clearAria(label)}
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
    <div className="relative min-w-[220px] flex-1">
      <Search
        className="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-[var(--text-muted)]"
        aria-hidden="true"
      />
      <input
        ref={input}
        type="text"
        role="combobox"
        aria-label={label}
        aria-expanded={open}
        aria-controls={listId}
        aria-activedescendant={activeId}
        aria-autocomplete="list"
        autoComplete="off"
        placeholder={t.placeholder}
        value={query}
        onFocus={() => setOpen(true)}
        onClick={() => setOpen(true)}
        onBlur={() => setOpen(false)}
        onChange={(e) => {
          setQuery(e.target.value);
          setOpen(true);
        }}
        onKeyDown={(e) => {
          if (isImeComposing(e)) return;
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            if (!open) setOpen(true);
            else move(e.key === "ArrowDown" ? 1 : -1);
          } else if (e.key === "Enter" && open) {
            e.preventDefault();
            // Without a highlighted row, a single possible match is the one meant.
            const index = active >= 0 ? active : selectable.length === 1 ? selectable[0]! : -1;
            const user = items[index];
            if (user) choose(user);
          } else if (e.key === "Escape") {
            setOpen(false);
          }
        }}
        className="w-full rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-sheet)] py-1.5 pl-8 pr-2.5 text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:border-[var(--accent-primary)] focus:outline-none"
      />
      {open && (
        <div
          ref={list}
          // Pressing inside the list must not take focus from the input, which would close it.
          onMouseDown={(e) => e.preventDefault()}
          className="absolute left-0 right-0 top-full z-20 mt-1 max-h-72 overflow-auto rounded-[var(--radius-md)] border border-[var(--border-strong)] bg-[var(--surface-sheet)] py-1 text-[12.5px]"
        >
          <ul id={listId} role="listbox" aria-label={t.listAria(label)}>
            {items.map((user, index) => {
              const reason = unavailable(user);
              const detail = [
                // The department text the user wrote helps tell people apart (ADR-0015).
                user.department,
                ...user.roles.map((role) => roleLabel(role, lang)),
              ].filter(Boolean);
              return (
                <li
                  key={user.id}
                  id={`${listId}-${index}`}
                  role="option"
                  aria-selected={index === active}
                  aria-disabled={reason !== null}
                  onMouseEnter={() => reason === null && setActive(index)}
                  onClick={() => choose(user)}
                  className={`flex items-center gap-2 px-3 py-1.5 ${
                    reason ? "cursor-default" : "cursor-pointer"
                  } ${index === active ? "bg-[var(--surface-hover)]" : ""}`}
                >
                  <span
                    className={`min-w-0 flex-1 truncate ${
                      reason ? "text-[var(--text-muted)]" : "text-[var(--text-primary)]"
                    }`}
                  >
                    {user.name}{" "}
                    <span className="font-mono text-[var(--text-muted)]">({user.loginId})</span>
                  </span>
                  <span className="whitespace-nowrap text-[11.5px] text-[var(--text-muted)]">
                    {reason ?? detail.join(", ")}
                  </span>
                </li>
              );
            })}
          </ul>
          <p aria-live="polite" className="px-3 text-[11.5px] text-[var(--text-muted)]">
            {results.state === "loading"
              ? t.searching
              : results.state === "failed"
                ? t.failed
                : results.items.length === 0
                  ? t.empty
                  : results.more
                    ? t.more
                    : ""}
          </p>
        </div>
      )}
    </div>
  );
}
