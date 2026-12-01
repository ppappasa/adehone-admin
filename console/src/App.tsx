import { ShieldCheck } from "lucide-react";

export interface AppProps {
  untrustedPreviewText?: string;
}

export function App({ untrustedPreviewText }: AppProps) {
  return (
    <main className="mx-auto max-w-[720px] px-6 py-10">
      <header className="flex items-center gap-3 border-b border-[var(--border-default)] pb-4">
        <ShieldCheck className="h-5 w-5 text-[var(--text-primary)]" aria-hidden="true" />
        <h1 className="text-lg font-semibold tracking-tight">adehone-admin 관리 콘솔</h1>
      </header>
      <section className="mt-6 rounded-[var(--radius-md)] border border-[var(--border-default)] bg-[var(--surface-card)] p-5">
        <p className="text-sm text-[var(--text-muted)]">
          0단계 콘솔 골격입니다. 1단계에서 로그인·가입 승인·사용자 관리·감사 로그 화면이 연결됩니다.
        </p>
        {untrustedPreviewText !== undefined && (
          <pre
            data-testid="plain-text-preview"
            className="mt-4 overflow-x-auto rounded bg-[var(--surface-subtle)] p-3 text-xs"
          >
            {untrustedPreviewText}
          </pre>
        )}
      </section>
    </main>
  );
}
