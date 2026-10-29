import { Hint } from "./Hint";

interface Props {
  label: string;
  value: string;
  sub?: string;
  tone?: "good" | "warn" | "bad" | "neutral";
  /** How the number is computed — shown on hover. */
  hint?: string;
  onClick?: () => void;
}

export function KpiCard({ label, value, sub, tone = "neutral", hint, onClick }: Props) {
  return (
    <div
      className={`kpi ${tone !== "neutral" ? tone : ""} ${onClick ? "clickable" : ""}`}
      onClick={onClick}
      role={onClick ? "link" : undefined}
    >
      <div className="label">
        {label}
        {hint && <Hint text={hint} />}
      </div>
      <div className="value">{value}</div>
      {sub && <div className="sub">{sub}</div>}
    </div>
  );
}
