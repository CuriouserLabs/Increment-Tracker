// Shared Recharts styling, so every chart's chrome looks the same.

export const tooltipStyle = {
  contentStyle: {
    background: "var(--bg-raised)",
    border: "1px solid var(--border)",
    borderRadius: 8,
  },
  labelStyle: { color: "var(--text)" },
  itemStyle: { color: "var(--text-dim)" },
};

export const axisStyle = { stroke: "var(--text-faint)", fontSize: 11 };

export const chartMargin = { top: 8, right: 12, bottom: 0, left: -16 };

/** Legend text wears the text colour; the swatch carries the series colour. */
export const legendProps = {
  wrapperStyle: { fontSize: 12 },
  formatter: (value: string) => <span style={{ color: "var(--text-dim)" }}>{value}</span>,
};
