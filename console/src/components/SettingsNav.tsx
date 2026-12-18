import {
  Archive,
  ArrowLeft,
  FileText,
  Mail,
  Monitor,
  ScrollText,
  Server,
  Smartphone,
  ShieldCheck,
  Timer,
  UserCog,
  UserRound,
  UserX,
  type LucideIcon,
} from "lucide-react";
import { getMessages, type ConsoleLanguage } from "../lib/i18n";

export type SettingsSection =
  | "account"
  | "display"
  | "policy"
  | "session"
  | "terms"
  | "retention"
  | "delegates"
  | "filterRules"
  | "server"
  | "inactivity"
  | "twoFactor"
  | "integrations";

export const SETTINGS_SECTION_ICONS: Record<SettingsSection, LucideIcon> = {
  account: UserRound,
  display: Monitor,
  policy: ScrollText,
  terms: FileText,
  session: Timer,
  retention: Archive,
  delegates: UserCog,
  filterRules: ShieldCheck,
  server: Server,
  inactivity: UserX,
  twoFactor: Smartphone,
  integrations: Mail,
};

export interface SettingsNavProps {
  /** Sections this administrator may open, in menu order. */
  sections: readonly SettingsSection[];
  active: SettingsSection;
  collapsed: boolean;
  lang?: ConsoleLanguage;
  onSelect: (section: SettingsSection) => void;
  onBack: () => void;
}

/**
 * What the rail shows while the settings are open: a way back to the screen the administrator came
 * from, then one menu item per settings section. The chosen section fills the sheet.
 */
export function SettingsNav({
  sections,
  active,
  collapsed,
  lang = "ko",
  onSelect,
  onBack,
}: SettingsNavProps) {
  const t = getMessages(lang).settings;
  return (
    <div data-testid="settings-nav" className="settings-enter flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 px-2.5 py-2.5">
        <button
          type="button"
          onClick={onBack}
          title={t.backToConsole}
          className={`flex w-full min-w-0 items-center gap-2 rounded-[var(--radius-md)] py-2 text-[13.5px] font-medium text-[var(--text-primary)] hover:bg-[var(--surface-hover)] ${
            collapsed ? "justify-center px-2" : "px-2.5"
          }`}
        >
          <ArrowLeft className="h-4 w-4 shrink-0" strokeWidth={2} aria-hidden="true" />
          <span className={collapsed ? "sr-only" : "truncate"}>{t.backToConsole}</span>
        </button>
      </div>

      <nav aria-label={t.navAriaLabel} className="min-h-0 flex-1 overflow-y-auto px-2.5 py-4">
        {!collapsed && (
          <div className="mb-1.5 px-2.5 text-[11px] font-semibold text-[var(--text-muted)]">
            {t.title}
          </div>
        )}
        <div className="space-y-0.5">
          {sections.map((section) => {
            const Icon = SETTINGS_SECTION_ICONS[section];
            const label = t.sections[section].title;
            const current = section === active;
            return (
              <button
                key={section}
                type="button"
                onClick={() => onSelect(section)}
                title={label}
                aria-current={current ? "page" : undefined}
                className={`flex w-full items-center gap-2 rounded-[var(--radius-md)] py-2 text-[12.5px] ${
                  collapsed ? "justify-center px-2" : "px-2.5"
                } ${
                  current
                    ? "border border-[var(--nav-selected-border)] bg-[var(--nav-selected)] font-semibold text-[var(--text-primary)]"
                    : "border border-transparent font-medium text-[var(--text-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--text-primary)]"
                }`}
              >
                <Icon
                  className={`h-4 w-4 shrink-0 ${
                    current ? "text-[var(--text-primary)]" : "text-[var(--text-muted)]"
                  }`}
                  strokeWidth={2}
                  aria-hidden="true"
                />
                <span className={collapsed ? "sr-only" : "truncate"}>{label}</span>
              </button>
            );
          })}
        </div>
      </nav>
    </div>
  );
}
