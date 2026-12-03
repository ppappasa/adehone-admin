import { formatDateTime, formatDateTimeDetail } from "../lib/datetime";

export function Timestamp({
  value,
  fallback = "-",
}: {
  value: string | null | undefined;
  fallback?: string;
}) {
  if (!value) return <>{fallback}</>;
  return (
    <time dateTime={value} title={formatDateTimeDetail(value)} className="tabular-nums">
      {formatDateTime(value)}
    </time>
  );
}
